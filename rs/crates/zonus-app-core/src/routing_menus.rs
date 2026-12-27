//! The IN, OUT and VCA pads' menus, as data (the C++ `trackio::showInputMenu`, `showOutputMenu` and
//! `showVcaMenu`): one menu per pad, shared by the header and the mixer, so a refused VCA keeps its
//! reason in one place.
//!
//! - IN: audio in (None, the default first channels, the input busses) and MIDI in (any, none, the
//!   sources). `"(none)"` is "explicitly nothing"; empty is the default.
//! - OUT: the master or folder feed, the hardware busses -- which TICK, a track may feed several --
//!   and the MIDI port, which SELECTS (one or none), with its channel.
//! - VCA: join or leave each group, a refused one greyed with its reason; a new group for the
//!   track; leave them all.
//!
//! OUT's "Channels" submenu picks the parent feed's channels when a side is wider than two, or a
//! range typed into a prompt ("Range…", `wants_parent_range`).

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::track_io::NONE_SENTINEL;

use crate::audio_settings::AudioBus;
use crate::menu_rows::{MenuRow, item_if, ticked};

const IN_BASE: u32 = 0xF400_0000;
pub const AUDIO_NONE: u32 = IN_BASE + 1;
pub const AUDIO_DEFAULT: u32 = IN_BASE + 2;
pub const MIDI_ANY: u32 = IN_BASE + 3;
pub const MIDI_NONE: u32 = IN_BASE + 4;
/// + the input bus's index.
pub const IN_BUS: u32 = IN_BASE + 100;
/// + the MIDI source's index.
pub const MIDI_SOURCE: u32 = IN_BASE + 1000;

const OUT_BASE: u32 = 0xF410_0000;
pub const FEED_PARENT: u32 = OUT_BASE + 1;
pub const MIDI_OUT_NONE: u32 = OUT_BASE + 2;
/// + the output bus's index.
pub const OUT_BUS: u32 = OUT_BASE + 100;
/// + the MIDI port's index.
pub const MIDI_PORT: u32 = OUT_BASE + 1000;
/// + 0 ("as played") or the channel 1..16.
pub const MIDI_CHANNEL: u32 = OUT_BASE + 2000;
/// The parent feed's channels: a `route_menu` block.
pub const PARENT_ROUTE: u32 = OUT_BASE + 3000;

const VCA_BASE: u32 = 0xF420_0000;
/// + the group's index in `vca_groups`.
pub const VCA_GROUP: u32 = VCA_BASE + 1;
pub const NEW_VCA: u32 = VCA_BASE + 9001;
pub const LEAVE_ALL_VCAS: u32 = VCA_BASE + 9002;

/// Whether `id` is one of these menus' items.
pub fn owns(id: u32) -> bool {
    (IN_BASE..VCA_BASE + 0x10_0000).contains(&id)
}

/// The input menu of `track`; `busses` the machine's input busses, `sources` the MIDI sources.
pub fn input_menu(
    p: &Project,
    track: Uuid,
    busses: &[AudioBus],
    sources: &[String],
) -> Vec<MenuRow> {
    let bus = p.track_input_bus(track);
    let midi = p.track_midi_source(track);
    let mut rows = vec![
        MenuRow::Header("Audio in".into()),
        ticked(AUDIO_NONE, "None", bus == NONE_SENTINEL),
        ticked(AUDIO_DEFAULT, "Default (first channels)", bus.is_empty()),
    ];
    rows.extend(
        busses
            .iter()
            .enumerate()
            .map(|(i, b)| ticked(IN_BUS + i as u32, &b.menu_label(), bus == b.name)),
    );
    rows.push(MenuRow::Header("MIDI in".into()));
    rows.push(ticked(MIDI_ANY, "Any input", midi.is_empty()));
    rows.push(ticked(MIDI_NONE, "None", midi == NONE_SENTINEL));
    rows.extend(
        sources
            .iter()
            .enumerate()
            .map(|(i, s)| ticked(MIDI_SOURCE + i as u32, s, midi == *s)),
    );
    rows
}

/// The output menu of `track`; `busses` the machine's output bus names, `ports` the MIDI outputs.
pub fn output_menu(p: &Project, track: Uuid, busses: &[String], ports: &[String]) -> Vec<MenuRow> {
    let on = p.hw_send_buses(track);
    let in_folder = !p.parent_of(track).is_nil();
    let feed = if in_folder {
        "Feed parent folder"
    } else {
        "Feed master"
    };
    let mut rows = vec![ticked(FEED_PARENT, feed, p.master_send(track))];
    // Which of the track's channels reach the parent, and where they land: the menu a send's
    // channel cell opens.
    if crate::channel_routes::offers_parent_channels(p, track) {
        let route = crate::channel_routes::parent_route(p, track, "this track");
        rows.push(MenuRow::Submenu {
            title: format!(
                "Channels {}",
                crate::channel_routes::parent_route_label(p, track)
            ),
            rows: crate::route_menu::rows(&route, PARENT_ROUTE),
        });
    }
    rows.push(MenuRow::Header("Hardware out".into()));
    rows.extend(
        busses
            .iter()
            .enumerate()
            .map(|(i, b)| ticked(OUT_BUS + i as u32, b, on.contains(b))),
    );
    if busses.is_empty() {
        rows.push(item_if(0, "No output busses configured", false));
    }
    // A track's MIDI leaves on one port or none: it selects, where the busses above tick.
    let chosen = p.track_midi_output(track);
    rows.push(MenuRow::Header("MIDI out".into()));
    rows.push(ticked(MIDI_OUT_NONE, "None", chosen.is_empty()));
    rows.extend(
        ports
            .iter()
            .enumerate()
            .map(|(i, n)| ticked(MIDI_PORT + i as u32, n, chosen == *n)),
    );
    if ports.is_empty() {
        rows.push(item_if(0, "No MIDI outputs available", false));
    }
    if !chosen.is_empty() {
        let channel = p.track_midi_output_channel(track);
        let mut ch = vec![ticked(MIDI_CHANNEL, "As played", channel == 0)];
        ch.extend((1..=16).map(|c| {
            ticked(
                MIDI_CHANNEL + c as u32,
                &format!("Channel {c}"),
                channel == c,
            )
        }));
        rows.push(MenuRow::Submenu {
            title: "MIDI channel".into(),
            rows: ch,
        });
    }
    rows
}

/// The project's VCA groups, in track order: what the VCA menu's items index.
pub fn vca_groups(p: &Project) -> Vec<Uuid> {
    p.tracks()
        .into_iter()
        .filter(|t| {
            p.track_box(*t)
                .is_some_and(|b| zonus_model::project::TrackCaps::of(b).is_vca())
        })
        .collect()
}

/// The VCA menu of `track`. A refused group is greyed with the reason in its label: "why can I not
/// put this in that group" is answered where it is asked. Leaving is always allowed.
pub fn vca_menu(p: &Project, track: Uuid) -> Vec<MenuRow> {
    let mine = p.vca_masters_of(track);
    let mut rows = vec![MenuRow::Header("VCA groups".into())];
    for (i, v) in vca_groups(p).into_iter().enumerate() {
        let member = mine.contains(&v);
        let name = p.track_name(v);
        let (ok, label) = match p.can_assign_to_vca(track, v) {
            _ if member => (true, name),
            Ok(()) => (true, name),
            Err(why) => (false, format!("{name}  ({why})")),
        };
        rows.push(MenuRow::Item {
            id: VCA_GROUP + i as u32,
            label,
            enabled: ok,
            checked: Some(member),
            decor: None,
        });
    }
    rows.push(MenuRow::Separator);
    rows.push(item_if(NEW_VCA, "New VCA for this track", true));
    rows.push(item_if(
        LEAVE_ALL_VCAS,
        "Remove from all groups",
        !mine.is_empty(),
    ));
    rows
}

/// A choice from any of the three on `track`. True when the document changed (the engine then
/// takes the routing again). The lists are the ones the menu was built from.
pub fn perform(
    p: &mut Project,
    track: Uuid,
    id: u32,
    in_busses: &[AudioBus],
    sources: &[String],
    out_busses: &[String],
    ports: &[String],
) -> bool {
    let at = |base: u32, len: usize| {
        id.checked_sub(base)
            .map(|i| i as usize)
            .filter(|&i| i < len)
    };
    match id {
        AUDIO_NONE => p.set_track_input_bus(track, NONE_SENTINEL),
        AUDIO_DEFAULT => p.set_track_input_bus(track, ""),
        MIDI_ANY => p.set_track_midi_source(track, ""),
        MIDI_NONE => p.set_track_midi_source(track, NONE_SENTINEL),
        FEED_PARENT => {
            let on = p.master_send(track);
            p.set_master_send(track, !on);
        }
        MIDI_OUT_NONE => p.set_track_midi_output(track, ""),
        NEW_VCA => {
            // One step: an undone group leaves no member pointing at it.
            p.graph_mut().begin_transaction();
            let v = p.add_vca_track("");
            p.assign_to_vca(track, v);
            p.graph_mut().commit_transaction();
        }
        LEAVE_ALL_VCAS => p.remove_from_all_vcas(track),
        _ => {
            if let Some(i) = at(IN_BUS, in_busses.len()) {
                p.set_track_input_bus(track, &in_busses[i].name);
            } else if let Some(i) = at(MIDI_SOURCE, sources.len()) {
                p.set_track_midi_source(track, &sources[i]);
            } else if let Some(i) = at(OUT_BUS, out_busses.len()) {
                // The busses tick: one already there is removed. Found now, not remembered from the
                // menu, as the list may have changed while it was open.
                match p
                    .hw_send_buses(track)
                    .iter()
                    .position(|b| *b == out_busses[i])
                {
                    Some(at) => p.remove_hw_send(track, at as i32),
                    None => {
                        p.add_hw_send(track, &out_busses[i], 1.0, false, 0.0, Default::default());
                    }
                }
            } else if let Some(i) = at(MIDI_PORT, ports.len()) {
                p.set_track_midi_output(track, &ports[i]);
            } else if let Some(c) = at(MIDI_CHANNEL, 17) {
                p.set_track_midi_output_channel(track, c as i32);
            } else if let Some(crate::route_menu::RouteChoice::Apply(pick, dst)) =
                crate::route_menu::choice(
                    id,
                    &crate::channel_routes::parent_route(p, track, "this track"),
                    PARENT_ROUTE,
                )
            {
                p.set_track_parent_mapping(track, pick.first, pick.count, dst, false);
            } else if let Some(i) = at(VCA_GROUP, usize::MAX) {
                let Some(&v) = vca_groups(p).get(i) else {
                    return false;
                };
                // The membership as it is now, not the tick the menu was built with.
                if p.vca_masters_of(track).contains(&v) {
                    p.remove_from_vca(track, v);
                } else {
                    p.assign_to_vca(track, v);
                }
            } else {
                return false;
            }
        }
    }
    true
}

/// Whether `id` is OUT's "Range…": the app asks for a typed range first, then
/// `typed_parent_range` applies it.
pub fn wants_parent_range(p: &Project, track: Uuid, id: u32) -> bool {
    matches!(
        crate::route_menu::choice(
            id,
            &crate::channel_routes::parent_route(p, track, "this track"),
            PARENT_ROUTE
        ),
        Some(crate::route_menu::RouteChoice::TypeRange)
    )
}

/// A range typed for the parent feed of `track`: applied as the menu's picks are, one undo step.
/// False, and nothing changed, when it is no range of the track's channels.
pub fn typed_parent_range(p: &mut Project, track: Uuid, text: &str) -> bool {
    let route = crate::channel_routes::parent_route(p, track, "this track");
    let Some(pick) = crate::channel_picks::channel_range_from_text(text, route.src_width) else {
        return false;
    };
    let (pick, dst) = crate::route_menu::typed(pick, &route);
    p.set_track_parent_mapping(track, pick.first, pick.count, dst, false);
    true
}
