//! The agent endpoint as the main window shows it, and an open colour picker beside agent edits.

use zonus_agent_protocol::{AgentError, Probe};
use zonus_app_core::colour_pick::ColourTarget;
use zonus_app_core::general_settings::RowValue;
use zonus_app_core::status_bar::AgentStatus;
use zonus_app_ui::settings_rows_view::RowAction;
use zonus_app_ui::status_bar_view::StatusBarView;

use super::*;
use crate::gui::Host;

/// The agent indicator the main window's status bar was last given.
fn agent_shown(f: &mut Fixture) -> Option<AgentStatus> {
    f.with(|app, host| app.show_status(host.ui()));
    let bar = f.app.views[0]
        .1
        .status_bar()
        .expect("the main window's bar");
    (f.h.ui)
        .with_widget::<StatusBarView, _>(bar, |b, _| b.scene().agent)
        .expect("a status bar widget")
}

fn status(active: bool, autonomous: bool) -> Option<AgentStatus> {
    Some(AgentStatus { active, autonomous })
}

fn rename(secret: &str, track_id: Uuid) -> Call {
    call(
        Some(secret),
        Request::Edit(EditRequest::RenameTrack {
            track_id,
            name: "Agent".into(),
        }),
    )
}

#[test]
fn status_bar_shows_the_endpoint_an_active_agent_and_autonomous_mode() {
    let settings = TestDirectory::new();
    let dir = settings.0.join(ENDPOINT_DIR);
    let mut f = Fixture::with_model(ShellModel::load(Some(&settings.0)));
    let woken = install_waker(&mut f);
    let win = f.app.main_window().unwrap();
    assert_eq!(agent_shown(&mut f), None);

    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();
    assert_eq!(agent_shown(&mut f), status(false, false));

    // A call without the token is no agent at work.
    let refused = send(&dir, &call(Some("wrong"), Request::Probe(Probe::Probe)));
    assert!(matches!(receive(refused), Reply::Error { .. }));
    f.with(|app, host| app.pump_agent(host));
    assert_eq!(agent_shown(&mut f), status(false, false));

    // The MCP handshake's probe never reaches the app's queue, yet it shows an agent at work.
    let probe = send(
        &dir,
        &call(Some(&token(&dir)), Request::Probe(Probe::Probe)),
    );
    assert!(matches!(receive(probe), Reply::Ok { .. }));
    pump(&mut f, &woken);
    assert_eq!(agent_shown(&mut f), status(true, false));

    f.with(|app, host| app.agent_settings_action(host, win, RowAction(1, RowValue::Choice(1))));
    assert_eq!(agent_shown(&mut f), status(true, true));

    f.with(|app, host| app.set_agent_enabled(host, false))
        .unwrap();
    assert_eq!(agent_shown(&mut f), None);

    // Back on, the earlier agent no longer counts as active.
    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();
    assert_eq!(agent_shown(&mut f), status(false, false));
}

#[test]
fn an_open_colour_picker_refuses_agent_edits_and_keeps_the_session_checkpoint() {
    let settings = TestDirectory::new();
    let dir = settings.0.join(ENDPOINT_DIR);
    let mut f = Fixture::with_model(ShellModel::load(Some(&settings.0)));
    let woken = install_waker(&mut f);
    f.command(commands::ADD_TRACK);
    let track = f.app.view.selected_track().unwrap();
    let win = f.app.main_window().unwrap();
    f.with(|app, host| app.set_agent_enabled(host, true))
        .unwrap();
    let secret = token(&dir);
    f.with(|app, host| app.agent_settings_action(host, win, RowAction(1, RowValue::Choice(1))));

    let owner = f.app.views[0].1.status_bar().unwrap();
    f.app.menu_anchor = Some((owner, zonus_ui::Rect::new(10.0, 10.0, 1.0, 1.0)));
    f.with(|app, host| app.open_colour(host.ui(), ColourTarget::Track(track)));
    let first = f.app.colour_pick.expect("the picker is open").shown;
    let before_pick = f.app.session.project.graph().write_to_string();

    // Returning to its first colour, the picker undoes its own step and would take an agent's
    // edit made meanwhile with it.
    let pending = send(&dir, &rename(&secret, track));
    pump(&mut f, &woken);
    assert_eq!(
        receive(pending),
        Reply::Error {
            error: Failure::Refused {
                error: AgentError::EditInProgress
            }
        }
    );
    let pick = |f: &mut Fixture, argb: u32| {
        let c = zonus_app_ui::colours::from_argb(argb);
        f.with(|app, host| app.colour_event(host.ui(), zonus_ui::ColourAction::Changed(c)));
    };
    pick(&mut f, first ^ 0x00ff_ffff);
    pick(&mut f, first);
    assert_eq!(
        f.app.session.project.graph().write_to_string(),
        before_pick,
        "the picker's undo restores the document byte for byte"
    );

    // Escape closes the picker without a commit; the app lets go of the pick.
    f.with(|app, host| {
        let popup = app.colour_popup.expect("the picker's popup");
        host.ui().close_popup(popup);
        app.pump_agent(host);
    });
    assert!(f.app.colour_pick.is_none());

    let pending = send(&dir, &rename(&secret, track));
    pump(&mut f, &woken);
    assert!(matches!(receive(pending), Reply::Ok { .. }));
    assert_ne!(f.app.session.project.graph().write_to_string(), before_pick);

    // The picker's own undo left the checkpoint in place.
    let alerts = f.s.alerts.len();
    f.s.answers.push_back(Some(1));
    f.with(|app, host| app.agent_settings_action(host, win, RowAction(2, RowValue::Pressed)));
    assert_eq!(f.s.alerts[alerts].title, "Undo Agent Session?");
    assert_eq!(f.app.session.project.graph().write_to_string(), before_pick);
}
