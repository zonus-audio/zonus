//! The rows of the Browser's Files and Project Media tabs (C++ their `ListBox`es with a row overlay):
//! a folder's mark or a file's dot, the name, a badge on the right, dimmed when the app says so.
//! A press selects (⌘ and ⇧ as the roles say, read by the app), a double click activates, a right
//! click asks for the row's menu, and a press that moves drags the files the app handed over
//! (`set_drag`) as the OS's file drags are, so whatever takes a file from Finder takes these.

use std::path::PathBuf;

use zonus_ui::{
    DRAG_DISTANCE, DragData, DropEffect, DroppedFiles, EventCtx, LayoutCtx, Modifiers, PaintCtx,
    Point, PointerButton, PointerEvent, PointerKind, Rect, ScrollDelta, Size, TextLayout, Widget,
    WidgetCtx, WidgetState, tokens,
};

use crate::fx_theme::tokens as t;
use zonus_app_core::menu_rows::MenuRow;

/// What a row starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowMark {
    None,
    Folder,
    File,
    /// A group's heading: its own ground, its text in the heading style, not selectable.
    Header,
}

/// One row as the app describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRow {
    pub text: String,
    pub badge: Option<String>,
    pub mark: RowMark,
    /// Drawn in the muted ink (a missing or unused source).
    pub dim: bool,
}

/// A keyboard move of the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListNav {
    Up,
    Down,
    PageUp,
    PageDown,
    First,
    Last,
    /// Use the selected row, as a double click does.
    Activate,
}

/// What the person did with the rows.
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserListAction {
    /// A press on `row`, with the modifiers held (the app reads them through the roles).
    Press {
        row: usize,
        mods: Modifiers,
    },
    Activate(usize),
    /// A right click on `row`, at `at` in the list's pixels: the app shows its menu
    /// (`BrowserList::show_menu`).
    Menu {
        row: usize,
        at: Point,
    },
    /// An item of the menu shown.
    Chosen(u32),
    /// A single click on the row that was already selected, without a drag: the click that types
    /// into its name, once the double-click time has passed without a second (C++ `ClickToEdit`).
    NameClicked(usize),
}

pub struct BrowserList {
    rows: Vec<ListRow>,
    texts: Vec<(TextLayout, Option<TextLayout>)>,
    selected: Vec<usize>,
    row_h: f32,
    scroll: f32,
    /// What a drag of the selection carries; none: nothing to drag.
    drag: Option<DragData>,
    pressed_at: Option<Point>,
    dragging: bool,
    /// A press on a row already selected, kept until the release: a drag of the selection must
    /// carry all of it (C++ `BrowserPanel`'s list waited for mouse-up the same way).
    deferred: Option<(usize, Modifiers)>,
    /// The press was on the one row already selected (a second click on it names it).
    on_selected: Option<usize>,
}

const PAD: f32 = 10.0;
const MARK_W: f32 = 28.0;

impl BrowserList {
    pub fn new(row_h: f32) -> Self {
        Self {
            rows: Vec::new(),
            texts: Vec::new(),
            selected: Vec::new(),
            row_h,
            scroll: 0.0,
            drag: None,
            pressed_at: None,
            dragging: false,
            deferred: None,
            on_selected: None,
        }
    }

    pub fn set_rows(&mut self, ctx: &mut WidgetCtx, rows: Vec<ListRow>) {
        if rows == self.rows {
            return;
        }
        self.rows = rows;
        self.relayout(ctx);
        self.clamp(ctx.size());
    }

    pub fn set_selected(&mut self, ctx: &mut WidgetCtx, rows: Vec<usize>) {
        if rows != self.selected {
            self.selected = rows;
            ctx.request_paint();
        }
    }

    /// What a drag of the selection carries now: files, as the OS's file drags are.
    pub fn set_drag(&mut self, files: Option<Vec<PathBuf>>) {
        self.drag = files
            .filter(|f| !f.is_empty())
            .map(|f| DragData::new(DroppedFiles(f)).allow(&[DropEffect::Copy]));
    }

    /// What a drag of the selection carries now: any value (a preset).
    pub fn set_drag_data(&mut self, data: Option<DragData>) {
        self.drag = data;
    }

    pub fn scroll_to_top(&mut self, ctx: &mut WidgetCtx) {
        self.scroll = 0.0;
        ctx.request_paint();
    }

    fn relayout(&mut self, ctx: &mut WidgetCtx) {
        let s = WidgetState::default();
        let text = ctx.theme().text(tokens::ROW_TEXT, s);
        let header = ctx.theme().text(tokens::TABLE_HEADER_TEXT, s);
        let muted = ctx.theme().text(t::SMALL, s);
        let mut dim = text.clone();
        dim.colour = muted.colour;
        self.texts = self
            .rows
            .iter()
            .map(|r| {
                let style = match (r.mark, r.dim) {
                    (RowMark::Header, _) => &header,
                    (_, true) => &dim,
                    _ => &text,
                };
                let main = ctx.text_layout(&r.text, style, None);
                let badge = r.badge.as_ref().map(|b| ctx.text_layout(b, &muted, None));
                (main, badge)
            })
            .collect();
        ctx.request_paint();
    }

    fn clamp(&mut self, size: Size) {
        let max = (self.rows.len() as f32 * self.row_h - size.h).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    /// A move of the selection the keymap asked for (the `browserList` context's actions),
    /// over the rows that can be chosen, headers skipped; reported as a press.
    pub fn navigate(&mut self, ctx: &mut WidgetCtx, nav: ListNav) {
        let choosable: Vec<usize> = (0..self.rows.len())
            .filter(|i| self.rows[*i].mark != RowMark::Header)
            .collect();
        let (Some(&first), Some(&last)) = (choosable.first(), choosable.last()) else {
            return;
        };
        let at = self.selected.last().copied();
        if nav == ListNav::Activate {
            if let Some(r) = at {
                ctx.submit(BrowserListAction::Activate(r));
            }
            return;
        }
        let page = ((ctx.size().h / self.row_h).floor() as usize).max(1);
        let step = |down: bool, n: usize| -> usize {
            let Some(from) = at else {
                return if down { first } else { last };
            };
            let pos = choosable.iter().position(|r| *r >= from).unwrap_or(0);
            let to = if down {
                (pos + n).min(choosable.len() - 1)
            } else {
                pos.saturating_sub(n)
            };
            choosable[to]
        };
        let row = match nav {
            ListNav::Down => step(true, 1),
            ListNav::Up => step(false, 1),
            ListNav::PageDown => step(true, page),
            ListNav::PageUp => step(false, page),
            ListNav::First => first,
            ListNav::Last => last,
            ListNav::Activate => return,
        };
        self.reveal(row, ctx.size());
        ctx.submit(BrowserListAction::Press {
            row,
            mods: Modifiers::default(),
        });
        ctx.request_paint();
    }

    /// Scrolled so that `row` is in view.
    fn reveal(&mut self, row: usize, size: Size) {
        let (top, bottom) = (row as f32 * self.row_h, (row + 1) as f32 * self.row_h);
        if top < self.scroll {
            self.scroll = top;
        } else if bottom > self.scroll + size.h {
            self.scroll = bottom - size.h;
        }
        self.clamp(size);
    }

    fn row_at(&self, y: f32) -> Option<usize> {
        let r = ((y + self.scroll) / self.row_h).floor();
        (r >= 0.0 && (r as usize) < self.rows.len()).then_some(r as usize)
    }
}

/// The menu of a row, shown at `at` in the list's pixels.
pub fn show_menu(ui: &mut zonus_ui::Ui, list: zonus_ui::WidgetId, rows: &[MenuRow], at: Point) {
    let menu = crate::context_menu::menu_of(rows, &Default::default());
    ui.with_widget::<BrowserList, _>(list, |_, ctx| {
        ctx.show_menu(
            menu,
            Rect::new(at.x, at.y, 0.0, 0.0),
            zonus_ui::Placement::At,
        );
    });
}

impl Widget for BrowserList {
    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &zonus_ui::Action) -> bool {
        if let Some(zonus_ui::MenuAction::Chosen(id)) = action.get::<zonus_ui::MenuAction>() {
            ctx.submit(BrowserListAction::Chosen(*id));
            return true;
        }
        false
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let at = ctx.local(e.pos);
        match e.kind {
            PointerKind::Wheel { delta, .. } => {
                let dy = match delta {
                    ScrollDelta::Lines(_, y) => y * self.row_h * 3.0,
                    ScrollDelta::Pixels(_, y) => y,
                };
                self.scroll -= dy;
                self.clamp(ctx.size());
                ctx.request_paint();
            }
            PointerKind::Down(PointerButton::Secondary) => {
                if let Some(row) = self.row_at(at.y) {
                    ctx.submit(BrowserListAction::Menu { row, at });
                }
            }
            PointerKind::Down(PointerButton::Primary) => {
                let Some(row) = self.row_at(at.y) else {
                    return;
                };
                if e.click_count >= 2 {
                    ctx.submit(BrowserListAction::Activate(row));
                    return;
                }
                self.pressed_at = Some(at);
                self.dragging = false;
                self.on_selected = (self.selected == [row]).then_some(row);
                ctx.capture_pointer();
                ctx.request_focus();
                if self.selected.contains(&row) && self.selected.len() > 1 {
                    self.deferred = Some((row, e.modifiers));
                } else {
                    self.deferred = None;
                    ctx.submit(BrowserListAction::Press {
                        row,
                        mods: e.modifiers,
                    });
                }
            }
            PointerKind::Move => {
                let Some(from) = self.pressed_at else {
                    return;
                };
                if self.dragging || (at.x - from.x).hypot(at.y - from.y) < DRAG_DISTANCE {
                    return;
                }
                if let Some(data) = self.drag.clone() {
                    self.dragging = true;
                    self.pressed_at = None;
                    self.deferred = None;
                    self.on_selected = None;
                    ctx.start_drag(data, None);
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                self.pressed_at = None;
                ctx.release_pointer();
                // A click on the selection that did not drag: that row alone, now.
                if let Some((row, mods)) = self.deferred.take() {
                    ctx.submit(BrowserListAction::Press { row, mods });
                }
                if let Some(row) = self.on_selected.take()
                    && !self.dragging
                {
                    ctx.submit(BrowserListAction::NameClicked(row));
                }
            }
            _ => {}
        }
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        if self.texts.len() != self.rows.len() {
            self.relayout(ctx);
        }
        self.clamp(size);
    }

    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.relayout(ctx);
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let s = WidgetState::default();
        let size = ctx.size();
        let selected = ctx.colour(tokens::ROW_SELECTED, s);
        let heading = ctx.colour(tokens::TABLE_HEADER, s);
        let folder = ctx.colour(t::ACCENT, s);
        let dot = ctx.colour(t::TEXT_MUTED, s);
        ctx.push_clip(Rect::new(0.0, 0.0, size.w, size.h), 0.0);
        let first = (self.scroll / self.row_h).floor().max(0.0) as usize;
        let count = (size.h / self.row_h).ceil() as usize + 1;
        for (i, row) in self.rows.iter().enumerate().skip(first).take(count) {
            let y = i as f32 * self.row_h - self.scroll;
            let r = Rect::new(0.0, y, size.w, self.row_h);
            if row.mark == RowMark::Header {
                ctx.fill(r, heading);
            } else if self.selected.contains(&i) {
                ctx.fill(r, selected);
            }
            let x = match row.mark {
                RowMark::Header => 6.0,
                RowMark::Folder => {
                    let m = Rect::new(8.0, y + (self.row_h - 10.0) / 2.0, 13.0, 10.0);
                    ctx.rounded(m, 2.0, folder);
                    MARK_W
                }
                RowMark::File => {
                    let m = Rect::new(10.0, y + (self.row_h - 6.0) / 2.0, 6.0, 6.0);
                    ctx.rounded(m, 3.0, dot);
                    MARK_W
                }
                RowMark::None => PAD,
            };
            let Some((main, badge)) = self.texts.get(i) else {
                continue;
            };
            let bw = badge.as_ref().map_or(0.0, |b| b.width() + 12.0);
            let mid = |l: &TextLayout| y + (self.row_h - l.height()) / 2.0;
            ctx.push_clip(
                Rect::new(x, y, (size.w - x - bw - PAD).max(0.0), self.row_h),
                0.0,
            );
            ctx.text(main, Point::new(x, mid(main)));
            ctx.pop_clip();
            if let Some(b) = badge {
                ctx.text(b, Point::new(size.w - 8.0 - b.width(), mid(b)));
            }
        }
        ctx.pop_clip();
    }

    fn accessibility_role(&self) -> zonus_ui::accesskit::Role {
        zonus_ui::accesskit::Role::List
    }
}
