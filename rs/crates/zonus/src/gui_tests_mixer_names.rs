//! A strip's name driven as the app is (lane J, C++ `MixerViewMouse`'s reorder and
//! `beginRenameStrip`): dragged onto another strip it moves the track, one undo step; a click on the
//! selected track's name types over it, and Tab names the next strip.

use super::*;

use super::mixer::tall;

fn names(f: &Fixture) -> Vec<String> {
    let p = &f.app.session.project;
    f.app
        .mixer
        .strips
        .iter()
        .map(|s| p.track_name(s.id))
        .collect()
}

#[test]
fn a_strips_name_dragged_moves_it_and_a_second_click_names_it() {
    let Some((dir, copy)) = corpus_copy("routing.zproj", "mixer-names") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let Some(mixer_id) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        return;
    };
    let o = f.h.ui.rect(mixer_id).unwrap();
    let before = names(&f);
    println!("strips: {before:?}");
    let name_at = |f: &Fixture, n: &str| {
        let p = &f.app.session.project;
        let (_, r) = f
            .app
            .mixer
            .placed()
            .into_iter()
            .find(|(s, _)| !s.master && p.track_name(s.id) == n)
            .unwrap();
        zonus_ui::Point::new(
            o.x + (r.name.x + r.name.w / 2) as f32,
            o.y + (r.name.y + r.name.h / 2) as f32,
        )
    };
    let strip_x = |f: &Fixture, n: &str| {
        let p = &f.app.session.project;
        let (_, r) = f
            .app
            .mixer
            .placed()
            .into_iter()
            .find(|(s, _)| !s.master && p.track_name(s.id) == n)
            .unwrap();
        o.x + r.strip.x as f32 + 4.0
    };

    // The Reverb bus's name dragged onto the first strip's left half: it moves there.
    let first = before[0].clone();
    let from = name_at(&f, "Reverb bus");
    let to = zonus_ui::Point::new(strip_x(&f, &first), from.y);
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    assert!(
        f.app.mixer.reorder.and_then(|r| r.to).is_some(),
        "a drag under way"
    );
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let after = names(&f);
    assert_eq!(after[0], "Reverb bus", "moved to the front: {after:?}");
    f.command(commands::UNDO);
    assert_eq!(names(&f), before, "one undo step");

    // A click selects Kid 2; a second click on its name types over it.
    let kid2 = name_at(&f, "Kid 2");
    f.h.click(kid2);
    f.deliver();
    assert!(f.app.mixer_typing.is_none(), "the first click only selects");
    f.h.click(kid2);
    f.deliver();
    assert!(
        matches!(
            f.app.mixer_typing,
            Some((_, zonus_app_core::mixer::MixerSlot::Name))
        ),
        "the second click opens the name's field"
    );
    f.h.type_text("Lead");
    f.h.key(zonus_ui::NamedKey::Tab);
    f.deliver();
    let now = names(&f);
    assert!(now.contains(&"Lead".to_string()), "renamed: {now:?}");
    let lead = now.iter().position(|n| n == "Lead").unwrap();
    assert!(
        matches!(f.app.mixer_typing, Some((t, _)) if Some(&t) == f.app.mixer.strips.get(lead + 1).map(|s| &s.id)),
        "Tab names the next strip"
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    let _ = std::fs::remove_dir_all(dir);
}

/// The Layout submenu as the app takes it: "Add separator" in the default layout types a new
/// layout's name in the header, then puts a separator before the selected strip; a click on the
/// layout's name types over it.
#[test]
fn a_layout_is_named_in_the_header_and_holds_a_separator() {
    use zonus_app_core::mixer_layouts as ml;
    let Some((dir, copy)) = corpus_copy("routing.zproj", "mixer-layouts") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let kid2 = {
        let p = &f.app.session.project;
        p.tracks()
            .into_iter()
            .find(|t| p.track_name(*t) == "Kid 2")
            .unwrap()
    };
    f.app.view.select_track(Some(kid2));
    f.app.mixer_menu_track = Some(None);
    f.with(|a, h| a.mixer_menu_choice(h.ui(), ml::ADD_SEPARATOR));
    f.deliver();
    assert!(
        f.app.mixer.layout_typing.is_some(),
        "the name is asked for in the header"
    );
    f.h.type_text("Live");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    assert_eq!(
        ml::label(&f.app.session.project),
        ("Live".to_string(), true)
    );
    assert_eq!(f.app.mixer.separators.len(), 1, "a separator");
    let names: Vec<String> = {
        let p = &f.app.session.project;
        f.app
            .mixer
            .strips
            .iter()
            .map(|s| p.track_name(s.id))
            .collect()
    };
    let at = names.iter().position(|n| n == "Kid 2").unwrap();
    assert_eq!(
        f.app.mixer.separators[0].before, at,
        "before Kid 2: {names:?}"
    );
    super::mixer::snapshot_if_asked(&mut f, "-layout");

    // A click on the layout's name types over it.
    let Some(mixer_id) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        return;
    };
    let o = f.h.ui.rect(mixer_id).unwrap();
    let header = zonus_app_core::geometry::Rect::new(
        0,
        0,
        f.app.mixer.width,
        f.app.mixer.skin.metrics.header_h,
    );
    let slot = ml::name_slot(header);
    f.h.click(zonus_ui::Point::new(
        o.x + (slot.x + 10) as f32,
        o.y + (slot.y + slot.h / 2) as f32,
    ));
    f.deliver();
    assert!(f.app.mixer.layout_typing.is_some(), "the rename's field");
    f.h.type_text("Stage");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    assert_eq!(ml::label(&f.app.session.project).0, "Stage");
    let _ = std::fs::remove_dir_all(dir);
}

/// A track template dragged from the browser onto a strip (C++ `MixerViewCable`'s preset drop):
/// the strip is outlined while it is over it, and the drop inserts the template after its track.
#[test]
fn a_preset_dropped_on_a_strip_goes_to_its_track() {
    use zonus_app_core::preset_catalog::{PresetEntry, PresetKind};
    use zonus_app_core::preset_drag::PresetDrag;
    let Some((dir, copy)) = corpus_copy("routing.zproj", "mixer-preset-drop") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let Some(mixer_id) = f.app.views[0].1.mixer.as_ref().map(|m| m.view) else {
        return;
    };
    let o = f.h.ui.rect(mixer_id).unwrap();
    let (kid, r) = {
        let p = &f.app.session.project;
        f.app
            .mixer
            .placed()
            .into_iter()
            .find(|(s, _)| p.track_name(s.id) == "Kid 1")
            .map(|(s, r)| (s.id, r.strip))
            .unwrap()
    };
    // A template of one track named "Solo".
    let file = dir.join("Solo.tracktemplate");
    {
        let p = &mut f.app.session.project;
        let t = p.add_track("Solo", zonus_box::Uuid::nil());
        let tpl = p.track_template_to_value(&[t], "Solo", &[]);
        zonus_model::track_template::write_file(&file, &tpl).unwrap();
        p.undo();
    }
    let entry = PresetEntry {
        kind: PresetKind::Track,
        name: "Solo".into(),
        user: true,
        file: Some(file),
        ..PresetEntry::default()
    };
    let at = zonus_ui::Point::new(o.x + (r.x + r.w / 2) as f32, o.y + (r.y + r.h / 2) as f32);
    f.h.move_to(at);
    f.h.ui
        .with_widget::<zonus_app_ui::mixer::MixerView, _>(mixer_id, |_, ctx| {
            ctx.start_drag(zonus_ui::DragData::new(PresetDrag::new(&entry)), None)
        });
    let over = zonus_ui::Point::new(at.x + 2.0, at.y);
    f.h.move_to(over);
    f.deliver();
    assert_eq!(
        f.app.mixer.preset_hover,
        Some(kid),
        "the strip it would land on"
    );
    f.h.release(zonus_ui::PointerButton::Primary, over);
    f.deliver();
    assert_eq!(f.app.mixer.preset_hover, None);
    let names: Vec<String> = {
        let p = &f.app.session.project;
        p.tracks().iter().map(|t| p.track_name(*t)).collect()
    };
    let k = names.iter().position(|n| n == "Kid 1").unwrap();
    assert_eq!(
        names.get(k + 1).map(String::as_str),
        Some("Solo"),
        "after Kid 1: {names:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}
