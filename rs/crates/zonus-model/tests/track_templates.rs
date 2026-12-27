//! Track templates (`Tests_TrackTemplates`, model half): what a template holds, and inserting it
//! into another project, and what the inserting machine lacks of its busses.

use zonus_box::{Uuid, Value};
use zonus_model::plugin::PluginRef;
use zonus_model::project::{PathPoint, Project, SendChannels};
use zonus_model::schema::{self, key};
use zonus_model::track_template;

struct Source {
    p: Project,
    drums: Uuid,
}

/// Drums (a folder: Kick, Snare), Reverb and a Drums VCA beside it. Kick sends to Snare and to
/// Reverb, sits under the VCA, and its compressor listens to Snare.
fn source() -> Source {
    let mut p = Project::new();
    p.ensure_master_track();
    let drums = p.add_track("Drums", Uuid::nil());
    let kick = p.add_track("Kick", drums);
    let snare = p.add_track("Snare", drums);
    let reverb = p.add_track("Reverb", Uuid::nil());
    let vca = p.add_vca_track("Drums VCA");
    p.set_track_gain(kick, 0.5);
    p.set_track_pan(kick, -0.25);
    p.graph_mut().set(kick, key::COLOUR, 0xff33_6699_u32 as i32);
    p.graph_mut().set(snare, key::SOLOED, true);
    p.graph_mut().set(snare, key::SOLO_SAFE, true);
    p.graph_mut().set(snare, key::ARMED, true);
    p.graph_mut().set(snare, key::HEIGHT_PX, 120);
    p.add_send(kick, snare, 0.7, false, 0.0, SendChannels::default());
    p.add_send(kick, reverb, 0.3, false, 0.0, SendChannels::default());
    p.assign_to_vca(kick, vca);
    let comp = p.add_plugin_effect(kick, &PluginRef::new("vst3", "comp", "Comp"));
    p.set_device_sidechain_source(comp, 0, snare, 1);
    p.add_fx_tree(drums, PathPoint::PostPan, PathPoint::PostFader, 0.5);
    Source { p, drums }
}

fn names(p: &Project) -> Vec<String> {
    p.tracks().into_iter().map(|t| p.track_name(t)).collect()
}

fn named(p: &Project, name: &str) -> Uuid {
    p.tracks()
        .into_iter()
        .find(|t| p.track_name(*t) == name)
        .unwrap()
}

#[test]
fn what_a_template_holds() {
    let mut s = source();
    let set = s.p.template_tracks(&[s.drums]);
    assert_eq!(
        set.iter().map(|t| s.p.track_name(*t)).collect::<Vec<_>>(),
        ["Drums", "Kick", "Snare"]
    );
    let master = s.p.master_track().unwrap();
    assert!(
        s.p.track_template_to_value(&[master], "Master", &[])
            .is_void()
    );
    let tpl =
        s.p.track_template_to_value(&[s.drums], "Drum bus", &["drums".into()]);
    assert!(track_template::is_template(&tpl));
    let tracks = tpl.get("tracks").as_array().unwrap().to_vec();
    assert_eq!(
        tracks
            .iter()
            .map(|t| t.get("parent").to_int())
            .collect::<Vec<_>>(),
        [-1, 0, 0]
    );
    let kick = &tracks[1];
    let sends = kick.get("sends").as_array().unwrap().to_vec();
    assert!(
        sends[0].get("to").get("track").to_int() == 2
            && sends[1].get("to").get("name").to_text() == "Reverb"
    );
    assert_eq!(
        kick.get("vca").as_array().unwrap()[0].get("name").to_text(),
        "Drums VCA"
    );
    let sc = kick.get("fx").get("trees").as_array().unwrap()[0]
        .get("devices")
        .as_array()
        .unwrap()[0]
        .get("sidechains")
        .as_array()
        .unwrap()[0]
        .clone();
    assert!(sc.get("from").get("track").to_int() == 2 && sc.get("tap").to_int() == 1);
    let snare = tracks[2].get("props");
    assert!(
        !snare.has_property(key::SOLOED)
            && snare.get(key::SOLO_SAFE).to_bool()
            && snare.get(key::ARMED).to_bool()
            && snare.get(key::HEIGHT_PX).to_int() == 120
    );
}

#[test]
fn inserting_it_into_another_project() {
    let mut s = source();
    let tpl = s.p.track_template_to_value(&[s.drums], "Drum bus", &[]);
    let mut dst = Project::new();
    dst.ensure_master_track();
    let lead = dst.add_track("Lead", Uuid::nil());
    dst.add_track("Reverb", Uuid::nil());
    dst.add_track("Bass", Uuid::nil());
    let before = dst.graph().num_boxes();
    let (at, parent) = dst.insertion_point_after(lead).unwrap();
    let r = dst.insert_track_template(&tpl, at, parent);
    assert_eq!(
        &names(&dst)[1..],
        ["Lead", "Drums", "Kick", "Snare", "Reverb", "Bass"]
    );
    assert_eq!(r.roots.len(), 1);
    let (drums, kick, snare) = (
        named(&dst, "Drums"),
        named(&dst, "Kick"),
        named(&dst, "Snare"),
    );
    assert!(dst.parent_of(kick) == drums && dst.parent_of(snare) == drums);
    let kb = dst.graph().get_box(kick).unwrap();
    assert!(
        kb.get(key::GAIN).to_double() == f64::from(0.5_f32)
            && zonus_model::schema::colour_argb(&kb.get(key::COLOUR)) == 0xff33_6699
    );
    let sends = dst.sends(kick);
    assert!(
        sends[0].target == snare
            && sends[1].target == named(&dst, "Reverb")
            && r.reconnected.len() == 1,
        "{r:?}"
    );
    let comp = dst.effect_ids(kick)[0];
    assert_eq!(dst.device_sidechain_source(comp, 0), snare);
    assert!(
        !kb.has(key::VCA_MASTERS)
            && r.notes
                .iter()
                .any(|n| n.contains("VCA \"Drums VCA\" - no track of that name")),
        "{r:?}"
    );
    assert_eq!(
        dst.fx_tree_ids(drums).len(),
        2,
        "the folder's second tree came"
    );
    dst.undo();
    assert!(
        names(&dst)[1..] == ["Lead", "Reverb", "Bass"] && dst.graph().num_boxes() == before,
        "one step"
    );
}

#[test]
fn an_ambiguous_name_is_not_guessed_and_a_vca_stays_on_top() {
    let mut s = source();
    let vca = named(&s.p, "Drums VCA");
    let tpl = s.p.track_template_to_value(&[s.drums, vca], "Both", &[]);
    let mut dst = Project::new();
    let band = dst.add_track("Band", Uuid::nil());
    dst.add_track("Reverb", Uuid::nil());
    dst.add_track("Reverb", Uuid::nil());
    let r = dst.insert_track_template(&tpl, 1, band);
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("send to \"Reverb\" - 2 tracks of that name")),
        "{r:?}"
    );
    let drums = named(&dst, "Drums");
    assert_eq!(
        dst.parent_of(drums),
        band,
        "under the folder it was inserted into"
    );
    let v = named(&dst, "Drums VCA");
    assert!(
        dst.parent_of(v).is_nil() && dst.graph().get_box(v).unwrap().get(key::IS_VCA).to_bool(),
        "a VCA is never a child"
    );
    let kick = named(&dst, "Kick");
    assert_eq!(
        schema::child_ids(dst.graph().get_box(kick).unwrap(), key::VCA_MASTERS),
        [v],
        "the VCA inside the template"
    );
    assert!(
        !track_template::is_template(&Value::from("nope"))
            && dst
                .insert_track_template(&Value::Void, 0, Uuid::nil())
                .tracks
                .is_empty()
    );
}

/// What the inserting machine lacks (C++ `insertTrackTemplate`'s notes): an input bus or a
/// hardware output it has no binding for, said once a track -- and nothing when the app has not
/// told the project its busses.
#[test]
fn a_bus_this_machine_lacks_is_said() {
    use zonus_model::bus_bindings::BusBindings;
    let mut src = Project::new();
    src.ensure_master_track();
    let vox = src.add_track("Vox", Uuid::nil());
    src.set_track_input_bus(vox, "Mic 3");
    src.add_hw_send(vox, "Cue", 1.0, false, 0.0, SendChannels::default());
    src.add_hw_send(vox, "Phones", 1.0, false, 0.0, SendChannels::default());
    let tpl = src.track_template_to_value(&[vox], "Vox", &[]);

    let mut unknown = Project::new();
    unknown.ensure_master_track();
    let r = unknown.insert_track_template(&tpl, 1, Uuid::nil());
    assert!(r.notes.is_empty(), "no busses told, nothing to say: {r:?}");

    let mut dst = Project::new();
    dst.ensure_master_track();
    dst.set_bus_bindings(BusBindings {
        inputs: vec![],
        outputs: vec![("Cue".into(), vec![2, 3])],
    });
    let r = dst.insert_track_template(&tpl, 1, Uuid::nil());
    assert_eq!(
        r.notes,
        [
            "Vox: input \"Mic 3\" - not on this computer, the default input is used",
            "Vox: hardware output \"Phones\" - not on this computer",
        ],
        "{r:?}"
    );
}
