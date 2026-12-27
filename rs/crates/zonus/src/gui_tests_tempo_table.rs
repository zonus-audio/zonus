//! The Tempo Map panel driven as the app is: View > Tempo Map Editor... shows it with a row per
//! tempo point; a row's click selects that point in the tempo lane too, its double click opens the
//! point's editor; Add appends a change a bar past the last, Delete Selected removes the selection.

use super::*;

#[test]
fn the_tempo_map_panel_lists_selects_adds_and_deletes() {
    let mut f = Fixture::new();
    f.app.session.project.add_tempo_point(8.0, 140.0, false);
    f.with(|a, h| a.after_tempo_edit(h.ui()));
    f.command(commands::SHOW_TEMPO_MAP);
    f.with(|a, h| a.show_arrangement(h.ui()));
    f.deliver();
    assert!(f.app.views[0].1.tempo_table.is_some(), "the panel is built");
    // The points' rows: the header is a row too, without a label.
    let rows = |f: &mut Fixture| {
        f.h.access()
            .all(Role::Row)
            .into_iter()
            .filter(|r| r.node.label().is_some())
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(&mut f).len(), 2, "a row per tempo point");

    // The second row: the lane's selection follows.
    let second = rows(&mut f)[1].bounds.expect("on screen");
    let mid = zonus_ui::Point::new(second.x + 60.0, second.y + second.h / 2.0);
    f.h.click(mid);
    f.deliver();
    assert_eq!(f.app.view.selected_tempo_points(), [1]);

    // Its double click: the point's editor.
    f.h.double_click(mid);
    f.deliver();
    assert!(
        f.h.access()
            .find(Role::Dialog, Some("Tempo point"))
            .is_some()
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();

    // A selection made in the lane shows in the table.
    f.app.view.select_tempo_points(vec![0]);
    f.with(|a, h| a.show_arrangement(h.ui()));
    let table = f.app.views[0].1.tempo_table.as_ref().unwrap().table;
    let shown =
        f.h.ui
            .with_widget::<zonus_ui::Table, _>(table, |t, _| t.selected())
            .unwrap();
    assert_eq!(shown, [0], "the lane's selection in the table");
    assert_eq!(
        f.app.view.selected_tempo_points(),
        [0],
        "and nothing reported back"
    );

    f.h.click_on(Role::Button, Some("+ Add tempo change"));
    f.deliver();
    assert_eq!(f.app.session.project.tempo_map().points().len(), 3);
    assert_eq!(rows(&mut f).len(), 3, "the table follows");

    f.app.view.select_tempo_points(vec![1, 2]);
    f.with(|a, h| a.show_arrangement(h.ui()));
    f.h.click_on(Role::Button, Some("Delete Selected"));
    f.deliver();
    assert_eq!(
        f.app.session.project.tempo_map().points().len(),
        1,
        "the anchor stays"
    );
}

/// C++ `TempoMapTable::cellClicked`: a click on a row's Type flips its point between ramp and
/// jump, a click on its × removes the point -- the start anchor has none and stays -- each one undo
/// step, the table following.
#[test]
fn a_click_on_type_flips_the_point_and_on_its_x_removes_it() {
    use zonus_app_core::tempo_table::{COLUMNS, DELETE_COLUMN, TYPE_COLUMN};
    let mut f = Fixture::new();
    f.app.session.project.add_tempo_point(8.0, 140.0, false);
    f.app.session.project.add_tempo_point(16.0, 100.0, true);
    f.with(|a, h| a.after_tempo_edit(h.ui()));
    f.command(commands::SHOW_TEMPO_MAP);
    f.with(|a, h| a.show_arrangement(h.ui()));
    f.deliver();
    let rows = |f: &mut Fixture| {
        f.h.access()
            .all(Role::Row)
            .into_iter()
            .filter(|r| r.node.label().is_some())
            .map(|r| r.bounds.expect("on screen"))
            .collect::<Vec<_>>()
    };
    // The middle of row `r`'s cell in column `c`, the columns at their widths from the left.
    let cell = |f: &mut Fixture, r: usize, c: usize| {
        let row = rows(f)[r];
        let left: f32 = COLUMNS[..c].iter().map(|(_, w)| w).sum();
        zonus_ui::Point::new(row.x + left + COLUMNS[c].1 / 2.0, row.y + row.h / 2.0)
    };
    let ramp = |f: &Fixture, i: usize| f.app.session.project.tempo_map().points()[i].ramp;
    let depth = |f: &Fixture| f.app.session.project.graph().history_mark().depth;
    assert_eq!(rows(&mut f).len(), 3);

    let (before, d) = (ramp(&f, 1), depth(&f));
    let at = cell(&mut f, 1, TYPE_COLUMN);
    f.h.click(at);
    f.deliver();
    assert_eq!(ramp(&f, 1), !before, "Type flipped the second point");
    assert_eq!(depth(&f), d + 1, "one undo step");

    let at = cell(&mut f, 0, DELETE_COLUMN);
    f.h.click(at);
    f.deliver();
    assert_eq!(
        f.app.session.project.tempo_map().points().len(),
        3,
        "the anchor has no ×"
    );

    let at = cell(&mut f, 1, DELETE_COLUMN);
    f.h.click(at);
    f.deliver();
    let points = f.app.session.project.tempo_map().points().to_vec();
    assert_eq!(points.len(), 2, "the second point removed");
    assert_eq!(points[1].bpm, 100.0, "the third is the second now");
    assert_eq!(rows(&mut f).len(), 2, "the table follows");
    assert!(
        f.app.view.selected_tempo_points().is_empty(),
        "the selection let go"
    );
}
