//! The chain's roles in chain order, where an instrument goes, and the tracks without one
//! (`FxChainRoles.h`'s project half, `Tests_FxRole`'s chain-order case).

use zonus_box::{BoxData, Uuid};
use zonus_model::fx_role::Role;
use zonus_model::plugin::PluginRef;
use zonus_model::project::{DeviceRuntime, FxPlacement, ProcessorFacts, Project, RunningState};

/// Hosted plug-ins by id: "synth" (MIDI in, no audio in), "arp" (MIDI in and out, audio in),
/// "verb" (no MIDI), "ghost" (a stand-in).
#[derive(Debug)]
struct Fake;

impl DeviceRuntime for Fake {
    fn running_state(&self, _: &BoxData) -> Option<RunningState> {
        None
    }
    fn whole_state(&self, _: &BoxData) -> Option<RunningState> {
        None
    }
    fn running(&self, d: &BoxData) -> Option<bool> {
        Some(PluginRef::of(d).unwrap_or_default().id == "ghost")
    }
    fn processor(&self, d: &BoxData) -> Option<ProcessorFacts> {
        let (accepts_midi, produces_midi, audio_inputs) =
            match PluginRef::of(d).unwrap_or_default().id.as_str() {
                "synth" => (true, false, 0),
                "arp" => (true, true, 2),
                _ => (false, false, 2),
            };
        Some(ProcessorFacts {
            name: String::new(),
            accepts_midi,
            produces_midi,
            audio_inputs,
            outputs: Vec::new(),
            sidechain_inputs: Vec::new(),
        })
    }
}

fn project() -> Project {
    let mut p = Project::new();
    p.set_device_runtime(Some(Box::new(Fake)));
    p
}

#[test]
fn roles_follow_the_chain_not_the_insertion_order() {
    let mut p = project();
    let t = p.add_track("T", Uuid::nil());
    let synth = p.add_plugin_effect(t, &PluginRef::new("clap", "synth", "Synth"));
    // A reverb dropped in AHEAD of the instrument: device 1, chain position 0.
    let tree = p.fx_tree_ids(t)[0];
    let verb = p.add_plugin_effect_at(
        t,
        &PluginRef::new("clap", "verb", "Verb"),
        synth,
        FxPlacement::StageBefore,
        tree,
    );
    p.add_plugin_effect(t, &PluginRef::new("clap", "ghost", "Missing"));
    let roles = p.fx_roles_of(t);
    assert_eq!(roles.devices, [verb, synth], "a stand-in plays no role");
    assert_eq!(roles.roles, [Role::AudioFx, Role::Instrument]);
    assert_eq!(roles.position_of(synth), Some(1));
    assert!(zonus_model::fx_role::receives_nothing(0, &roles.roles));
    assert_eq!(p.fx_roles_in_tree(t, 3), Default::default());
}

#[test]
fn an_instrument_goes_after_the_midi_effects_and_before_the_audio() {
    let mut p = project();
    let t = p.add_track("T", Uuid::nil());
    assert_eq!(
        p.insert_placement_for(t, Role::Instrument),
        (Uuid::nil(), FxPlacement::SerialAfter),
        "an empty chain appends"
    );
    let arp = p.add_plugin_effect(t, &PluginRef::new("clap", "arp", "Arp"));
    let verb = p.add_plugin_effect(t, &PluginRef::new("clap", "verb", "Verb"));
    assert_eq!(
        p.insert_placement_for(t, Role::Instrument),
        (verb, FxPlacement::StageBefore)
    );
    assert_eq!(
        p.insert_placement_for(t, Role::MidiFx),
        (verb, FxPlacement::StageBefore)
    );
    assert_eq!(
        p.insert_placement_for(t, Role::AudioFx),
        (Uuid::nil(), FxPlacement::SerialAfter)
    );
    assert_eq!(p.fx_roles_of(t).devices, [arp, verb]);

    // The format's own answer wins over the guess when it can be asked.
    p.set_plugin_instrument_query(Some(Box::new(|p: &PluginRef| p.id == "verb")));
    assert_eq!(p.fx_roles_of(t).roles, [Role::MidiFx, Role::Instrument]);
}

#[test]
fn tracks_without_an_instrument_are_listed_once_and_only_if_they_can_take_one() {
    let mut p = project();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    let c = p.add_track("C", Uuid::nil());
    p.add_plugin_effect(b, &PluginRef::new("clap", "synth", "Synth"));
    let clip = |p: &mut Project, t| {
        let mut m = zonus_model::midi_clip::MidiClip::default();
        m.window_length_ticks = 960;
        p.add_midi_clip_box(t, &m)
    };
    let ca1 = clip(&mut p, a);
    let ca2 = clip(&mut p, a);
    let cb = clip(&mut p, b);
    let cc = clip(&mut p, c);
    p.set_track_frozen(c, true);
    p.note_frozen_audio(c, true);
    assert_eq!(
        p.tracks_without_instrument(&[ca1, cb, ca2, cc, Uuid::new_v4()]),
        [a]
    );
}
