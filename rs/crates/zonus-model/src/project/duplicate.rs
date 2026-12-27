//! Duplicating a track (`ProjectTrackEdits.cpp`): a new track box with the original's properties,
//! and its OWN copies of everything hanging off it -- clips, MIDI clips, FX trees with their devices,
//! envelopes -- because copying a box shares its children two ways: the child-id lists, and the ids
//! inside the FX layout.

use std::collections::BTreeMap;

use zonus_box::{Object, Uuid, Value, uuid_to_string};

use super::Project;
use crate::schema::{self, key, types};

/// Every key that lists child boxes: never copied, each rebuilt.
const CHILD_LISTS: [&str; 5] = [
    key::CLIPS,
    key::MIDI_CLIPS,
    key::COMP_GROUPS,
    key::FX_TREES,
    key::AUTOMATION,
];

/// The layout with every leaf naming the CLONE of the device it named; an id with no clone is left
/// as it was. Anything not an object becomes an empty one, as in C++.
fn remap_fx_layout(v: &Value, ids: &BTreeMap<String, String>) -> Value {
    let mut o = Object::new();
    for (k, val) in v.as_object().into_iter().flat_map(Object::iter) {
        let val = match k {
            "d" => {
                let old = val.to_text();
                Value::from(ids.get(&old).cloned().unwrap_or(old).as_str())
            }
            "c" => val
                .as_array()
                .unwrap_or(&[])
                .iter()
                .map(|c| remap_fx_layout(c, ids))
                .collect(),
            _ => val.clone(),
        };
        o = o.with(k, val);
    }
    o.into()
}

impl Project {
    /// `dst`'s own copies of `src`'s automation lanes (a lane's properties are plain values).
    fn clone_automation_lanes(&mut self, src: Uuid, dst: Uuid) {
        self.graph
            .set(dst, key::AUTOMATION, Value::from(Vec::<Value>::new()));
        let lanes = self
            .graph
            .get_box(src)
            .map(|b| schema::child_ids(b, key::AUTOMATION))
            .unwrap_or_default();
        for lane in lanes {
            let Some(props) = self.box_props(lane) else {
                continue;
            };
            let copy = self.graph.create_box(types::AUTOMATION);
            for (k, v) in props {
                self.graph.set(copy, &k, v);
            }
            schema::append_child(&mut self.graph, dst, key::AUTOMATION, copy);
        }
    }

    fn box_props(&self, id: Uuid) -> Option<Vec<(String, Value)>> {
        self.graph.get_box(id).map(|b| {
            b.properties()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect()
        })
    }

    /// A deep copy of a tree or device and everything under its `fx`, recording old id -> new id so
    /// the layout can be rewritten once the children exist.
    fn clone_fx_subtree(&mut self, src: Uuid, ids: &mut BTreeMap<String, String>) -> Uuid {
        let Some(b) = self.graph.get_box(src) else {
            return Uuid::nil();
        };
        let ty = b.box_type().to_string();
        let (has_fx, children, layout) = (
            b.has(key::FX),
            schema::child_ids(b, key::FX),
            b.get_ref(key::FX_TREE).cloned(),
        );
        let props = self.box_props(src).unwrap_or_default();
        let copy = self.graph.create_box(&ty);
        for (k, v) in props {
            if k != key::FX && k != key::FX_TREE && k != key::AUTOMATION {
                self.graph.set(copy, &k, v);
            }
        }
        ids.insert(uuid_to_string(src), uuid_to_string(copy));
        self.clone_automation_lanes(src, copy);
        if has_fx {
            self.graph
                .set(copy, key::FX, Value::from(Vec::<Value>::new()));
            for child in children {
                if self.graph.contains(child) {
                    let c = self.clone_fx_subtree(child, ids);
                    schema::append_child(&mut self.graph, copy, key::FX, c);
                }
            }
        }
        if let Some(layout) = layout {
            self.graph
                .set(copy, key::FX_TREE, remap_fx_layout(&layout, ids));
        }
        copy
    }

    /// A copy right after the original, named "<name> copy" (made unique), one undo step; nil for
    /// the master or no such track. Comp groups are not duplicated (v1). A clip box from before
    /// `media` existed is copied without one: naming its audio needs the runtime clip (P2).
    pub fn duplicate_track(&mut self, track: Uuid) -> Uuid {
        let Some(caps) = self.caps(track) else {
            return Uuid::nil();
        };
        if caps.is_master() {
            return Uuid::nil();
        }
        // A plug-in's settings live in the plug-in; the clone copies boxes, so write them down first.
        self.snapshot_plugin_states_for(track);
        let src = self.graph.get_box(track).unwrap();
        let clips: Vec<Vec<(String, Value)>> = schema::child_ids(src, key::CLIPS)
            .into_iter()
            .filter_map(|c| self.box_props(c))
            .collect();
        let midi: Vec<Uuid> = schema::child_ids(src, key::MIDI_CLIPS);
        let trees: Vec<Uuid> = schema::child_ids(src, key::FX_TREES);
        let name = src.get(key::NAME).to_text();
        let props = self.box_props(track).unwrap_or_default();
        let mut ids = self
            .root_box()
            .map(|r| schema::child_ids(r, key::TRACKS))
            .unwrap_or_default();
        let at = ids.iter().position(|u| *u == track).map_or(0, |i| i + 1);

        self.graph.begin_transaction();
        let nt = self.graph.create_box(types::TRACK);
        for (k, v) in props {
            if !CHILD_LISTS.contains(&k.as_str()) {
                self.graph.set(nt, &k, v);
            }
        }
        let unique = self.unique_track_name(&format!("{name} copy"));
        self.graph.set(nt, key::NAME, unique.as_str());
        for k in [key::CLIPS, key::MIDI_CLIPS, key::FX_TREES, key::COMP_GROUPS] {
            self.graph.set(nt, k, Value::from(Vec::<Value>::new()));
        }
        self.clone_automation_lanes(track, nt);
        ids.insert(at, nt);
        let root = self.root;
        self.graph.set(
            root,
            key::TRACKS,
            ids.iter()
                .map(|u| Value::from(uuid_to_string(*u).as_str()))
                .collect::<Value>(),
        );

        for props in clips {
            let c = self.graph.create_box(types::AUDIO_CLIP);
            for (k, v) in props {
                self.graph.set(c, &k, v);
            }
            schema::append_child(&mut self.graph, nt, key::CLIPS, c);
        }
        for m in midi {
            let Some(props) = self.box_props(m) else {
                continue;
            };
            let c = self.graph.create_box(types::MIDI_CLIP);
            for (k, v) in props {
                self.graph.set(c, &k, v);
            }
            schema::append_child(&mut self.graph, nt, key::MIDI_CLIPS, c);
        }
        for t in trees {
            if self.graph.contains(t) {
                let mut map = BTreeMap::new();
                let c = self.clone_fx_subtree(t, &mut map);
                schema::append_child(&mut self.graph, nt, key::FX_TREES, c);
            }
        }
        self.normalize_track_order();
        self.graph.commit_transaction();
        nt
    }
}
