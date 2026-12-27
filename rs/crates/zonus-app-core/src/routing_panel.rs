//! The Routing panel (the C++ `RoutingPanel`): the selected track's input, its master or parent
//! feed, and its three send lists -- what it sends, what it receives, its hardware outputs. Model
//! driven: the app hands it the project and the selection on every change, nothing polls. The
//! master has no input, no feed and no sends of a track's kind, so it shows its title alone.
//!
//! The input is picked from the IN pad's own menu (`routing_menus::input_menu`) rather than C++'s
//! combo of "(default)" and the busses: one question, one menu, wherever it is asked.

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::track_io::NONE_SENTINEL;

use crate::audio_settings::AudioBus;
use crate::send_list::{ListKind, SendList};

/// The panel's three lists, in the order they stand.
pub const LISTS: [ListKind; 3] = [ListKind::Sends, ListKind::Receives, ListKind::Hardware];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoutingPanel {
    pub track: Option<Uuid>,
    /// "Routing  -  Vocals", or "No track selected".
    pub title: String,
    /// The input, the feed and the lists show: a track is selected and it is not the master.
    pub routing: bool,
    /// What the input button says: the bus, "Default (first channels)" or "None".
    pub input: String,
    /// "Master / parent send", and whether it is on.
    pub feed_on: bool,
    pub lists: Vec<SendList>,
}

/// The track's input as the button says it.
pub fn input_label(p: &Project, track: Uuid, busses: &[AudioBus]) -> String {
    let bus = p.track_input_bus(track);
    if bus.is_empty() {
        return "Default (first channels)".into();
    }
    if bus == NONE_SENTINEL {
        return "None".into();
    }
    busses
        .iter()
        .find(|b| b.name == bus)
        .map_or(bus.clone(), |b| b.menu_label())
}

impl RoutingPanel {
    /// The panel for the `selected` track, its lists `width` wide.
    pub fn of(p: &Project, selected: Option<Uuid>, busses: &[AudioBus], width: i32) -> Self {
        let Some(t) = selected.filter(|t| p.track_box(*t).is_some()) else {
            return Self {
                title: "No track selected".into(),
                ..Self::default()
            };
        };
        let master = p.caps(t).is_some_and(|c| c.is_master());
        Self {
            track: Some(t),
            title: format!("Routing  -  {}", p.track_name(t)),
            routing: !master,
            input: input_label(p, t, busses),
            feed_on: p.master_send(t),
            lists: if master {
                Vec::new()
            } else {
                LISTS
                    .iter()
                    .map(|k| SendList::of_width(p, t, *k, width))
                    .collect()
            },
        }
    }
}
