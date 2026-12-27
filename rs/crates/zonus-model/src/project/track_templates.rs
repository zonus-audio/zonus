//! Track templates (`ProjectTrackTemplates.cpp`): a track, or a folder with everything in it,
//! written as a setup and inserted into any project. A reference inside the template is by index;
//! one outside it is by the track's NAME, reconnected on insert when exactly one track has it.
//! What the inserting machine lacks of its busses is said here, against the app's bus bindings;
//! its MIDI ports and devices are the runtime's to report.

use std::collections::{BTreeMap, BTreeSet};

use zonus_box::{BoxData, Object, Uuid, Value, uuid_from_str, uuid_to_string};

use super::sends::{has_same, make_send, send_allowed};
use super::{Project, SendChannels};
use crate::fx_preset;
use crate::schema::{self, key, types};
use crate::track_template;

/// What a template carries of every track; anything else stays behind (view and session state).
const CARRIED_KEYS: [&str; 20] = [
    key::NAME,
    key::COLOUR,
    key::GAIN,
    key::PAN,
    key::WIDTH,
    key::MUTED,
    key::PHASE_INVERT,
    key::SOLO_SAFE,
    key::MASTER_SEND,
    key::ARMED,
    key::MONITORING,
    key::CHANNELS,
    key::MIDI_OUTPUT_CHANNEL,
    key::INPUT_BUS,
    key::MIDI_INPUT,
    key::MIDI_OUTPUT,
    key::IS_VCA,
    key::HEIGHT_PX,
    key::MIXER_WIDTH,
    key::FOLDER_COLLAPSE,
];

/// Where a track lands in its parent's channels: carried only when its parent comes too.
const PARENT_MAPPING_KEYS: [&str; 3] = [
    key::PARENT_CHANNEL,
    key::PARENT_COUNT,
    key::PARENT_SRC_CHANNEL,
];

/// What an insert made, and what it has to say about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateInsert {
    pub tracks: Vec<Uuid>,
    /// The inserted tracks not inside another inserted one.
    pub roots: Vec<Uuid>,
    pub reconnected: Vec<String>,
    pub notes: Vec<String>,
}

fn is_track(b: Option<&BoxData>) -> bool {
    b.is_some_and(|b| b.box_type() == types::TRACK)
}

fn track_ref(index: usize) -> Value {
    Object::new().with("track", index as i32).into()
}

fn name_ref(name: &str) -> Value {
    Object::new().with("name", name).into()
}

/// A device's sidechain inputs as its box holds them: input -> (source id, tap when written).
fn sidechains_of(db: &BoxData) -> BTreeMap<i32, (String, Option<Value>)> {
    let mut out = BTreeMap::new();
    for (k, v) in db.properties() {
        let Some(suffix) = k.strip_prefix(key::SIDECHAIN_SRC) else {
            continue;
        };
        let src = v.to_text();
        if src.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let input: i32 = suffix.parse().unwrap_or(0);
        let tap_key = key::sidechain_tap_for(input);
        out.insert(input, (src, db.get_ref(&tap_key).cloned()));
    }
    out
}

impl Project {
    /// The chosen tracks and everything inside them, in the project's order; never the master.
    pub fn template_tracks(&self, chosen: &[Uuid]) -> Vec<Uuid> {
        let chosen: BTreeSet<String> = chosen
            .iter()
            .filter(|t| {
                self.track_box(**t)
                    .is_some_and(|b| !b.get(key::IS_MASTER).to_bool())
            })
            .map(|t| uuid_to_string(*t))
            .collect();
        let Some(root) = self.root_box() else {
            return Vec::new();
        };
        if chosen.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for id in schema::child_ids(root, key::TRACKS) {
            let b = self.graph.get_box(id);
            if !is_track(b) || b.unwrap().get(key::IS_MASTER).to_bool() {
                continue;
            }
            let mut at = uuid_to_string(id);
            for _ in 0..256 {
                if at.is_empty() {
                    break;
                }
                if chosen.contains(&at) {
                    out.push(id);
                    break;
                }
                at = self
                    .graph
                    .get_box(uuid_from_str(&at))
                    .map(|b| b.get(key::PARENT).to_text())
                    .unwrap_or_default();
            }
        }
        out
    }

    /// The tracks as a template value; void when nothing was chosen.
    pub fn track_template_to_value(
        &mut self,
        chosen: &[Uuid],
        name: &str,
        tags: &[String],
    ) -> Value {
        let set = self.template_tracks(chosen);
        if set.is_empty() {
            return Value::Void;
        }
        for t in &set {
            self.snapshot_plugin_states_for(*t);
        }
        let index_of: BTreeMap<String, usize> = set
            .iter()
            .enumerate()
            .map(|(i, t)| (uuid_to_string(*t), i))
            .collect();
        let ref_to = |p: &Self, id: &str| -> Option<Value> {
            if let Some(i) = index_of.get(id) {
                return Some(track_ref(*i));
            }
            let b = p.graph.get_box(uuid_from_str(id));
            (!id.is_empty() && is_track(b)).then(|| name_ref(&b.unwrap().get(key::NAME).to_text()))
        };
        let extra = |d: Object, db: &BoxData| -> Object {
            let sidechains: Vec<Value> = sidechains_of(db)
                .into_iter()
                .filter_map(|(input, (src, tap))| {
                    let from = ref_to(self, &src)?;
                    let mut sc = Object::new().with("input", input).with("from", from);
                    if let Some(t) = tap.filter(|t| !t.is_void()) {
                        sc = sc.with("tap", t);
                    }
                    Some(sc.into())
                })
                .collect();
            let mut d = d;
            if !sidechains.is_empty() {
                d = d.with("sidechains", Value::from(sidechains));
            }
            if db.has(key::ALL_OUTPUTS) && db.get(key::ALL_OUTPUTS).to_bool() {
                d = d.with("allOutputs", true);
            }
            d
        };
        let mut tracks_out = Vec::new();
        for t in &set {
            let tb = self.graph.get_box(*t).unwrap();
            let parent_idx = index_of
                .get(&tb.get(key::PARENT).to_text())
                .map_or(-1, |i| *i as i32);
            let mut props = Object::new();
            for k in CARRIED_KEYS {
                if let Some(v) = tb.get_ref(k) {
                    props = props.with(k, v.clone());
                }
            }
            if parent_idx >= 0 {
                for k in PARENT_MAPPING_KEYS {
                    if let Some(v) = tb.get_ref(k) {
                        props = props.with(k, v.clone());
                    }
                }
            }
            let sends: Vec<Value> = tb
                .get(key::SENDS)
                .as_array()
                .unwrap_or(&[])
                .iter()
                .filter_map(|sv| {
                    let to = ref_to(self, &sv.get("target").to_text())?;
                    let mut o = Object::new().with("to", to);
                    for (k, v) in sv.as_object().into_iter().flat_map(Object::iter) {
                        if k != "target" {
                            o = o.with(k, v.clone());
                        }
                    }
                    Some(o.into())
                })
                .collect();
            let hw = tb.get(key::HW_SENDS);
            let vca: Vec<Value> = tb
                .get(key::VCA_MASTERS)
                .as_array()
                .unwrap_or(&[])
                .iter()
                .filter_map(|v| ref_to(self, &v.to_text()))
                .collect();
            let fx = Object::new()
                .with("chainBypass", tb.get(key::FX_CHAIN_BYPASS).to_bool())
                .with("trees", self.fx_trees_to_value_with(*t, Some(&extra)));
            tracks_out.push(
                Object::new()
                    .with("parent", parent_idx)
                    .with("props", props)
                    .with("sends", Value::from(sends))
                    .with(
                        "hwSends",
                        if hw.is_array() {
                            hw
                        } else {
                            Value::from(Vec::<Value>::new())
                        },
                    )
                    .with("vca", Value::from(vca))
                    .with("fx", fx)
                    .into(),
            );
        }
        Object::new()
            .with("format", track_template::FORMAT)
            .with("version", track_template::VERSION)
            .with("name", name)
            .with(
                "tags",
                tags.iter()
                    .map(|t| Value::from(t.as_str()))
                    .collect::<Value>(),
            )
            .with("tracks", Value::from(tracks_out))
            .into()
    }

    /// Inserts a template at `index` in the track order, under `parent` when that is a folder;
    /// every track, its FX, its references and its place are ONE undo step.
    pub fn insert_track_template(
        &mut self,
        tpl: &Value,
        index: i64,
        parent: Uuid,
    ) -> TemplateInsert {
        let mut out = TemplateInsert::default();
        let list: Vec<Value> = tpl
            .get("tracks")
            .as_array()
            .map(<[Value]>::to_vec)
            .unwrap_or_default();
        if self.root_box().is_none() || !track_template::is_template(tpl) || list.is_empty() {
            return out;
        }
        let parent = match self.graph.get_box(parent) {
            Some(pb)
                if pb.box_type() == types::TRACK
                    && !pb.get(key::IS_MASTER).to_bool()
                    && !pb.get(key::IS_VCA).to_bool() =>
            {
                parent
            }
            _ => Uuid::nil(),
        };
        let existing = self
            .root_box()
            .map(|r| schema::child_ids(r, key::TRACKS))
            .unwrap_or_default();
        // C++ named an unnamed track from its RUNNING tracks, which do not see the ones this insert
        // makes until it commits: every unnamed track of one template gets the same default.
        let default_name = self.next_default_name("Track");
        struct Made {
            id: Uuid,
            trees: Vec<fx_preset::ChainTree>,
            orders: Vec<Vec<Uuid>>,
        }
        let mut made: Vec<Made> = Vec::new();
        let root = self.root;
        self.graph.begin_transaction();
        for (i, tv) in list.iter().enumerate() {
            let props = tv.get("props").as_object().cloned();
            let vca = props
                .as_ref()
                .and_then(|p| p.get(key::IS_VCA))
                .is_some_and(Value::to_bool);
            let p = tv
                .as_object()
                .and_then(|o| o.get("parent"))
                .map_or(-1, Value::to_int);
            let child = p >= 0 && (p as usize) < i && !vca;
            let mut track_parent = if child {
                made[p as usize].id
            } else if vca {
                Uuid::nil()
            } else {
                parent
            };
            if child
                && self
                    .graph
                    .get_box(made[p as usize].id)
                    .is_some_and(|b| b.get(key::IS_VCA).to_bool())
            {
                track_parent = parent;
            }
            let name = props
                .as_ref()
                .and_then(|p| p.get(key::NAME))
                .map(Value::to_text)
                .unwrap_or_default();
            let name = if name.is_empty() {
                default_name.clone()
            } else {
                name
            };
            let tb = schema::add_track_raw(&mut self.graph, root, &name, track_parent, !vca);
            if let Some(props) = &props {
                for k in CARRIED_KEYS.into_iter().filter(|k| *k != key::NAME) {
                    if let Some(v) = props.get(k) {
                        self.graph.set(tb, k, v.clone());
                    }
                }
                if child {
                    for k in PARENT_MAPPING_KEYS {
                        if let Some(v) = props.get(k) {
                            self.graph.set(tb, k, v.clone());
                        }
                    }
                }
            }
            let hw = tv.get("hwSends");
            if hw.is_array() {
                self.graph.set(tb, key::HW_SENDS, hw.clone());
            }
            let mut m = Made {
                id: tb,
                trees: Vec::new(),
                orders: Vec::new(),
            };
            if !vca {
                let fx = tv.get("fx");
                let bypass = fx
                    .as_object()
                    .and_then(|o| o.get("chainBypass"))
                    .is_some_and(Value::to_bool);
                self.graph.set(tb, key::FX_CHAIN_BYPASS, bypass);
                let trees = fx
                    .as_object()
                    .and_then(|o| o.get("trees"))
                    .cloned()
                    .unwrap_or_default();
                let chain: Value = Object::new()
                    .with("format", fx_preset::FORMAT)
                    .with("trees", trees)
                    .into();
                m.trees = fx_preset::trees_of(&chain);
                for (k, ct) in m.trees.iter().enumerate() {
                    let order = self.materialize_chain_tree(tb, k, ct, false);
                    m.orders.push(order);
                }
            }
            out.tracks.push(tb);
            if !child {
                out.roots.push(tb);
            }
            made.push(m);
        }

        // Every reference, once every track exists: inside to its copy, outside by its name.
        let resolve = |p: &Self,
                       out: &mut TemplateInsert,
                       r: &Value,
                       from: &str,
                       what: &str,
                       fits: &dyn Fn(&BoxData) -> bool|
         -> Option<Uuid> {
            if r.has_property("track") {
                let idx = r.get("track").to_int();
                return usize::try_from(idx)
                    .ok()
                    .and_then(|i| made.get(i))
                    .map(|m| m.id);
            }
            let wanted = r.get("name").to_text();
            if wanted.is_empty() {
                return None;
            }
            let found: Vec<Uuid> = existing
                .iter()
                .filter(|id| {
                    let b = p.graph.get_box(**id);
                    is_track(b) && b.unwrap().get(key::NAME).to_text() == wanted && fits(b.unwrap())
                })
                .copied()
                .collect();
            if found.len() == 1 {
                out.reconnected
                    .push(format!("{from}: {what} \"{wanted}\" reconnected by name"));
                return Some(found[0]);
            }
            let why = if found.is_empty() {
                "no track of that name".to_string()
            } else {
                format!("{} tracks of that name", found.len())
            };
            out.notes
                .push(format!("{from}: {what} \"{wanted}\" - {why}"));
            None
        };
        for (i, tv) in list.iter().enumerate() {
            let src = made[i].id;
            let from = self
                .graph
                .get_box(src)
                .map(|b| b.get(key::NAME).to_text())
                .unwrap_or_default();
            let src_box = self.graph.get_box(src).unwrap().clone();
            let mut sends: Vec<Value> = Vec::new();
            for sv in tv.get("sends").as_array().unwrap_or(&[]) {
                let fits = |b: &BoxData| send_allowed(&src_box, b);
                let Some(target) = resolve(self, &mut out, sv.get("to"), &from, "send to", &fits)
                else {
                    continue;
                };
                if !self
                    .graph
                    .get_box(target)
                    .is_some_and(|t| send_allowed(&src_box, t))
                {
                    continue;
                }
                let tap = if sv.has_property("tap") {
                    sv.get("tap").to_int()
                } else {
                    i32::from(sv.get("pre").to_bool())
                };
                let target_id = uuid_to_string(target);
                let ch = SendChannels {
                    src_first: sv.get("srcChannel").to_int(),
                    src_count: sv.get("srcCount").to_int(),
                    dst_first: sv.get("dstChannel").to_int(),
                };
                if has_same(&sends, "target", &target_id, ch) {
                    continue;
                }
                let value_or = |k: &str, d: f64| {
                    sv.as_object()
                        .and_then(|o| o.get(k))
                        .map_or(d, Value::to_double)
                };
                sends.push(make_send(
                    "target",
                    &target_id,
                    value_or("gain", 1.0).into(),
                    value_or("pan", 0.0).into(),
                    tap,
                    (sv.get("mute").to_bool(), sv.get("phase").to_bool()),
                    ch,
                ));
            }
            self.graph.set(src, key::SENDS, Value::from(sends));

            let mut masters: Vec<String> = Vec::new();
            for r in tv.get("vca").as_array().unwrap_or(&[]) {
                let fits = |b: &BoxData| b.get(key::IS_VCA).to_bool();
                if let Some(v) = resolve(self, &mut out, r, &from, "VCA", &fits) {
                    let id = uuid_to_string(v);
                    if v != src && !masters.contains(&id) {
                        masters.push(id);
                    }
                }
            }
            if !masters.is_empty() {
                self.graph.set(
                    src,
                    key::VCA_MASTERS,
                    masters
                        .iter()
                        .map(|m| Value::from(m.as_str()))
                        .collect::<Value>(),
                );
            }

            let audio_source =
                |b: &BoxData| !b.get(key::IS_MASTER).to_bool() && !b.get(key::IS_VCA).to_bool();
            for (k, ct) in made[i].trees.clone().iter().enumerate() {
                let order = made[i].orders[k].clone();
                for (d, dv) in ct
                    .devices
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .enumerate()
                    .take(order.len())
                {
                    let db = order[d];
                    if !self.graph.contains(db) {
                        continue;
                    }
                    if dv
                        .as_object()
                        .and_then(|o| o.get("allOutputs"))
                        .is_some_and(Value::to_bool)
                    {
                        self.graph.set(db, key::ALL_OUTPUTS, true);
                    }
                    for sc in dv.get("sidechains").as_array().unwrap_or(&[]) {
                        let Some(source) = resolve(
                            self,
                            &mut out,
                            sc.get("from"),
                            &from,
                            "sidechain from",
                            &audio_source,
                        ) else {
                            continue;
                        };
                        if source == src {
                            continue;
                        }
                        let input = sc.get("input").to_int().max(0);
                        self.graph.set(
                            db,
                            &key::sidechain_src_for(input),
                            uuid_to_string(source).as_str(),
                        );
                        if sc.has_property("tap") {
                            self.graph.set(
                                db,
                                &key::sidechain_tap_for(input),
                                sc.get("tap").to_int().clamp(0, 2),
                            );
                        }
                    }
                }
            }
        }
        self.place_tracks_at(&out.tracks, index);
        self.graph.commit_transaction();
        self.note_missing_busses(&mut out);
        out
    }

    /// What this machine lacks of the inserted tracks' busses (C++ `insertTrackTemplate`'s notes):
    /// an input bus and a hardware output with no binding here. Silent until the app has told the
    /// project its busses. (The MIDI ports and the devices are the runtime's to report.)
    fn note_missing_busses(&self, out: &mut TemplateInsert) {
        if !self.has_bus_bindings() {
            return;
        }
        let bound = self.bus_bindings();
        for id in &out.tracks {
            let Some(tb) = self.graph.get_box(*id) else {
                continue;
            };
            let from = tb.get(key::NAME).to_text();
            let input = tb.get(key::INPUT_BUS).to_text();
            if !input.is_empty()
                && input != crate::timeline::NONE_SENTINEL
                && bound.input(&input).is_none()
            {
                out.notes.push(format!(
                    "{from}: input \"{input}\" - not on this computer, the default input is used"
                ));
            }
            for h in tb.get(key::HW_SENDS).as_array().unwrap_or(&[]) {
                let bus = h.get("bus").to_text();
                if bound.output(&bus).is_none() {
                    out.notes.push(format!(
                        "{from}: hardware output \"{bus}\" - not on this computer"
                    ));
                }
            }
        }
    }

    /// Where a template inserted "after" a track goes: past it and everything inside it, at its level.
    pub fn insertion_point_after(&self, track: Uuid) -> Option<(i64, Uuid)> {
        let b = self
            .track_box(track)
            .filter(|b| !b.get(key::IS_MASTER).to_bool())?;
        let order = self.root_box().map(|r| schema::child_ids(r, key::TRACKS))?;
        let me = uuid_to_string(track);
        let inside = |id: Uuid| {
            let mut at = self.graph.get_box(id);
            for _ in 0..256 {
                let Some(a) = at else {
                    return false;
                };
                let parent = a.get(key::PARENT).to_text();
                if parent.is_empty() {
                    return false;
                }
                if parent == me {
                    return true;
                }
                at = self.graph.get_box(uuid_from_str(&parent));
            }
            false
        };
        let mut at = order.iter().position(|u| *u == track).map_or(0, |i| i + 1);
        while at < order.len() && inside(order[at]) {
            at += 1;
        }
        let parent = b.get(key::PARENT).to_text();
        Some((
            at as i64,
            if parent.is_empty() {
                Uuid::nil()
            } else {
                uuid_from_str(&parent)
            },
        ))
    }
}
