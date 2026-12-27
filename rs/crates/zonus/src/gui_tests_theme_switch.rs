//! A theme switched while the app runs (lane I's Settings > Appearance, `Ui::set_theme`): the
//! text the arrangement laid out in the old theme's colours is laid out again in the new one's --
//! a track's name in the header column, the bar numbers on the ruler.

use super::*;
use zonus_app_ui::theme::tokens as t;
use zonus_ui::{Colour, Primitive};

/// The colours of the text a widget drew in the last frame.
fn text_colours(f: &Fixture, id: zonus_ui::WidgetId) -> Vec<Colour> {
    f.h.ui
        .display_list(id)
        .map(|l| {
            l.items()
                .iter()
                .filter_map(|p| match p {
                    Primitive::Text { runs, .. } => Some(runs.iter().map(|r| r.colour).collect()),
                    _ => None,
                })
                .flat_map(|v: Vec<Colour>| v)
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_theme_switched_live_recolours_the_headers_and_the_ruler() {
    let mut f = Fixture::new();
    f.app
        .session
        .project
        .add_track("Chain", zonus_box::Uuid::nil());
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let panel = f.app.views[0].1.arrangement.as_ref().unwrap();
    let (headers, ruler) = (panel.headers, panel.ruler);
    let (text, ruler_text) = (Colour::rgb(0x12_34_56), Colour::rgb(0x65_43_21));
    assert!(!text_colours(&f, headers).contains(&text));

    let theme = zonus_app_ui::theme::zonus_theme()
        .with_colour(t::TEXT, text)
        .with_colour(t::RULER_TEXT, ruler_text);
    f.h.ui.set_theme(theme);
    f.h.frame();
    assert!(
        text_colours(&f, headers).contains(&text),
        "the track's name in the new theme's text colour: {:?}",
        text_colours(&f, headers)
    );
    assert!(
        text_colours(&f, ruler).contains(&ruler_text),
        "the bar numbers too: {:?}",
        text_colours(&f, ruler)
    );
}

/// The Routing panel's send list too (lane I asked lane J for it): a send's name, laid out in the
/// accent colour, follows a theme switched live.
#[test]
fn a_theme_switched_live_recolours_a_send_list() {
    let Some((dir, copy)) = corpus_copy("routing.zproj", "theme-send-list") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    super::mixer::tall(&mut f);
    let kid = {
        let p = &f.app.session.project;
        (p.tracks().into_iter())
            .find(|t| p.track_name(*t) == "Kid 1")
            .unwrap()
    };
    f.app.view.select_track(Some(kid));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    f.deliver();
    let list = f.app.views[0].1.routing.as_ref().unwrap().list(0).unwrap();
    let accent = Colour::rgb(0x23_45_67);
    assert!(!text_colours(&f, list).contains(&accent));
    let theme = zonus_app_ui::theme::zonus_theme().with_colour(t::ACCENT, accent);
    f.h.ui.set_theme(theme);
    f.h.frame();
    assert!(
        text_colours(&f, list).contains(&accent),
        "the send's name in the new accent: {:?}",
        text_colours(&f, list)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
