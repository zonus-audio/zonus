//! The insert column's mini graphs driven as the app is (lane J): a Zonus device that draws a
//! miniature (the engine tests' `fake.mini`) gets a mini graph under its position once it is asked
//! for, the column grows for it on every strip, its bottom edge drags it taller as view state (no
//! undo step), and a handle the device drew drags its parameter, written once on the release.

use super::*;
use zonus_model::plugin::PluginRef;
use zonus_plugin_api::devices::{DeviceFactory, DeviceRequest};
use zonus_plugin_api::{PluginError, PluginInstance, PluginResult};

use super::mixer::{snapshot_if_asked, tall};

#[path = "../../zonus-engine/tests/devices_fixture/mini.rs"]
mod mini;

/// Makes `fake.mini`, the fixture with a miniature; nothing else.
struct MiniFactory;
impl DeviceFactory for MiniFactory {
    fn create(&mut self, request: &DeviceRequest<'_>) -> PluginResult<Box<dyn PluginInstance>> {
        match request {
            DeviceRequest::Hosted { plugin } if plugin.id == "fake.mini" => {
                Ok(Box::new(mini::MiniGain::new(false)))
            }
            DeviceRequest::Hosted { plugin } => Err(PluginError::NotFound(plugin.id.clone())),
            DeviceRequest::Native { device_id } => {
                Err(PluginError::NotFound(device_id.to_string()))
            }
        }
    }
}

#[test]
fn a_devices_mini_graph_is_drawn_its_edge_resizes_it_and_its_handle_sets_a_parameter() {
    let mut f = Fixture::new();
    f.app
        .audio
        .handle
        .set_device_factory(Some(Box::new(MiniFactory)));
    tall(&mut f);
    let (track, device) = {
        let p = &mut f.app.session.project;
        let t = p.add_track("Mini", zonus_box::Uuid::nil());
        let d = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.mini", "Mini"));
        (t, d)
    };
    f.with(|a, h| a.after_send_edit(h.ui()));
    f.deliver();
    assert!(
        f.app.audio.handle.running_devices().has_mini_view(device),
        "the engine runs it and says it draws"
    );
    let minis = |f: &Fixture| {
        f.app
            .mixer
            .placed()
            .into_iter()
            .find(|(s, _)| s.id == track)
            .map(|(_, r)| r.previews.clone())
            .unwrap()
    };
    assert!(minis(&f).is_empty(), "off until asked for");

    // Its menu: Mini graph, enabled because the device draws one.
    let mixer = f.app.views[0].1.mixer.as_ref().map(|m| m.view).unwrap();
    let o = f.h.ui.rect(mixer).unwrap().origin();
    let slot = f
        .app
        .mixer
        .placed()
        .into_iter()
        .find(|(s, _)| s.id == track)
        .map(|(_, r)| r.inserts[0])
        .unwrap();
    let mid = |r: zonus_app_core::geometry::Rect| {
        zonus_ui::Point::new(o.x + (r.x + r.w / 2) as f32, o.y + (r.y + r.h / 2) as f32)
    };
    f.h.right_click(mid(slot));
    f.deliver();
    f.h.click_on(Role::MenuItemCheckBox, Some("Mini graph"));
    f.deliver();
    let shown = minis(&f);
    println!("previews: {shown:?}");
    assert_eq!(shown.len(), 1, "a mini graph under the position");
    let p0 = shown[0];
    assert_eq!(
        p0.mini.h,
        40 - 2,
        "the default height, inset a pixel each side"
    );
    assert!(
        f.app.views[0]
            .1
            .mixer
            .as_ref()
            .unwrap()
            .mini_devices()
            .contains(&device),
        "and a picture the device drew for it"
    );
    snapshot_if_asked(&mut f, "-minis");

    // Its bottom edge, dragged 20 px down: 60 tall, as view state.
    let undo_before = f.app.session.project.graph().can_undo();
    let edge = zonus_ui::Point::new(mid(p0.mini).x, o.y + p0.edge_y as f32);
    let to = zonus_ui::Point::new(edge.x, edge.y + 20.0);
    f.h.press(zonus_ui::PointerButton::Primary, edge);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let (stored, h, on) = f.app.session.project.effect_mixer_preview(device);
    println!("after the drag: stored {stored}, {h} px, graph {on}");
    assert_eq!((stored, h, on), (true, 60, true));
    assert_eq!(minis(&f)[0].mini.h, 60 - 2);
    assert_eq!(
        f.app.session.project.graph().can_undo(),
        undo_before,
        "no undo step: looking is not editing"
    );

    // The fixture's handle 0 is its left half; dragging it sets `gain` to the height fraction.
    let m = minis(&f)[0].mini;
    let gain = |f: &Fixture| {
        f.app
            .session
            .project
            .graph()
            .get_box(device)
            .unwrap()
            .get(&zonus_model::schema::param_key("gain"))
            .to_double()
    };
    let before = gain(&f);
    let at = zonus_ui::Point::new(o.x + (m.x + m.w / 4) as f32, o.y + (m.y + 5) as f32);
    let half = zonus_ui::Point::new(at.x, o.y + (m.y + m.h / 2) as f32);
    f.h.press(zonus_ui::PointerButton::Primary, at);
    f.deliver();
    f.h.move_to(half);
    f.deliver();
    assert_eq!(gain(&f), before, "heard while held, not written");
    f.h.release(zonus_ui::PointerButton::Primary, half);
    f.deliver();
    let written = gain(&f);
    println!("gain written {written}");
    assert!(
        (written - 0.5).abs() < 1e-6,
        "half way down the picture: {written}"
    );
    f.command(commands::UNDO);
    assert_eq!(gain(&f), before, "one undo step");
}
