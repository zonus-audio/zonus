//! The Browser panel (C++ `BrowserPanel`): the Files tab (the places bar, Up / the folder / Refresh,
//! the folder's rows), the Project Media tab (the pool's rows) and the Presets tab. Their models are
//! `zonus-app-core`'s (`files_browser`, `media_browser`, `presets_browser`); this draws them and
//! reports what was done.

use zonus_app_core::files_browser::Place;
use zonus_app_core::menu_rows::{MenuRow, item};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Container, EventCtx, Label, LayoutCtx, MenuAction, PaintCtx,
    Placement, Point, PointerButton, PointerEvent, PointerKind, Rect, Size, Tabs, TabsAction,
    TextLayout, Ui, Widget, WidgetCtx, WidgetId, WidgetState, tokens,
};

use crate::arrangement::{grow, grow_row};
use crate::browser_list::{BrowserList, BrowserListAction, ListRow};
use crate::fx_theme::tokens as t;

/// What the person did in the Browser.
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserAction {
    Tab(usize),
    /// A place of the bar clicked.
    Place(usize),
    /// A favourite's "Remove favourite".
    Unpin(usize),
    Pin,
    Up,
    Refresh,
    Files(BrowserListAction),
    Media(BrowserListAction),
    Presets(crate::presets_tab_view::PresetsAction),
    Audition(crate::audition_bar::AuditionAction),
}

pub const FILES_TAB: usize = 0;
pub const MEDIA_TAB: usize = 1;
pub const PRESETS_TAB: usize = 2;

const ROW: f32 = 26.0;
const UNPIN: u32 = 0xF360_0001;

/// The places bar: one chip per place, the ones that do not fit left out; a right click on a
/// favourite offers to unpin it.
#[derive(Default)]
struct PlacesBar {
    places: Vec<Place>,
    texts: Vec<TextLayout>,
    rects: Vec<Rect>,
    /// The favourite whose menu is open.
    menu: Option<usize>,
    /// The place under the pointer: its full path is the tooltip (C++ `FavButton`'s).
    hovered: Option<usize>,
}

impl PlacesBar {
    fn set_places(&mut self, ctx: &mut WidgetCtx, places: Vec<Place>) {
        if places != self.places {
            self.places = places;
            ctx.request_layout();
        }
    }
}

impl Widget for PlacesBar {
    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        let style = ctx
            .theme()
            .text(tokens::BUTTON_TEXT, WidgetState::default());
        self.texts = self
            .places
            .iter()
            .map(|p| ctx.text_layout(&p.label, &style, None))
            .collect();
        self.rects.clear();
        let mut x = 0.0;
        for l in &self.texts {
            let w = l.width().ceil() + 16.0;
            // Overflow: hidden, as C++ did.
            if x + w > size.w {
                self.rects.push(Rect::default());
                continue;
            }
            self.rects.push(Rect::new(x, 1.0, w, size.h - 2.0));
            x += w + 4.0;
        }
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let at = ctx.local(e.pos);
        let under = self.rects.iter().position(|r| r.w > 0.0 && r.contains(at));
        if e.kind == PointerKind::Move {
            self.hovered = under;
        }
        let Some(i) = under else {
            return;
        };
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => ctx.submit(BrowserAction::Place(i)),
            PointerKind::Down(PointerButton::Secondary) if self.places[i].favourite => {
                self.menu = Some(i);
                let menu = crate::context_menu::menu_of(
                    &[item(UNPIN, "Remove favourite")],
                    &Default::default(),
                );
                ctx.show_menu(menu, Rect::new(at.x, at.y, 0.0, 0.0), Placement::At);
            }
            _ => {}
        }
    }

    fn tooltip(&self) -> Option<String> {
        let p = self.places.get(self.hovered?)?;
        Some(p.path.to_string_lossy().to_string())
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        if let Some(MenuAction::Chosen(UNPIN)) = action.get::<MenuAction>()
            && let Some(i) = self.menu.take()
        {
            ctx.submit(BrowserAction::Unpin(i));
            return true;
        }
        false
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let s = WidgetState::default();
        let face = ctx.colour(tokens::BUTTON_BOTTOM, s);
        let edge = ctx.colour(tokens::BUTTON_EDGE, s);
        for (r, l) in self.rects.iter().zip(&self.texts) {
            if r.w <= 0.0 {
                continue;
            }
            ctx.bordered(
                *r,
                4.0,
                face,
                zonus_ui::Border {
                    width: 1.0,
                    colour: edge,
                },
            );
            ctx.text(l, Point::new(r.x + 8.0, r.y + (r.h - l.height()) / 2.0));
        }
    }

    fn accessibility_role(&self) -> zonus_ui::accesskit::Role {
        zonus_ui::accesskit::Role::Toolbar
    }
}

/// What the Files tab shows: the places, the folder, its rows and which are chosen, and what a
/// drag of them carries.
pub struct FilesScene {
    pub places: Vec<Place>,
    pub folder: String,
    pub can_go_up: bool,
    pub rows: Vec<ListRow>,
    pub selected: Vec<usize>,
    pub drag: Option<Vec<std::path::PathBuf>>,
}

/// The Browser's widgets.
pub struct BrowserPanel {
    tabs: WidgetId,
    places: WidgetId,
    pin: WidgetId,
    up: WidgetId,
    refresh: WidgetId,
    path: WidgetId,
    files: WidgetId,
    media: WidgetId,
    media_empty: WidgetId,
    /// The Presets tab.
    pub presets: crate::presets_tab_view::PresetsTab,
    /// The audition bar under the Files and Project Media tabs.
    pub audition: crate::audition_bar::AuditionBar,
}

fn column(pad: f32) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        padding: zonus_ui::taffy::Rect::length(pad),
        gap: zonus_ui::taffy::Size {
            width: length(0.0),
            height: length(4.0),
        },
        ..grow()
    }
}

fn row(h: f32) -> Style {
    Style {
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(6.0),
            height: length(0.0),
        },
        ..grow_row(Some(h))
    }
}

fn sized(w: Option<f32>, h: f32) -> Style {
    Style {
        size: zonus_ui::taffy::Size {
            width: w.map_or(auto(), length),
            height: length(h),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

impl BrowserPanel {
    /// The panel inside `parent` (the dock's panel), which becomes a column.
    pub fn build(ui: &mut Ui, parent: WidgetId) -> Option<Self> {
        ui.set_style(parent, column(0.0));
        let tabs = ui.add_child_styled(
            parent,
            Tabs::new(&["Files", "Project Media", "Presets"], 0),
            grow(),
        )?;
        // Files.
        let files_page = ui.add_child_styled(tabs, Container::new(), column(6.0))?;
        let places_row = ui.add_child_styled(files_page, Container::new(), row(ROW))?;
        let places = ui.add_child_styled(places_row, PlacesBar::default(), grow())?;
        let pin = ui.add_child_styled(
            places_row,
            Button::new("+")
                .compact()
                .with_tooltip("Pin the current folder to the places bar"),
            sized(Some(26.0), 24.0),
        )?;
        let header = ui.add_child_styled(files_page, Container::new(), row(ROW))?;
        let up = ui.add_child_styled(header, Button::new("Up").compact(), sized(None, 24.0))?;
        let path = ui.add_child_styled(header, Label::new("").with_token(t::SMALL), grow())?;
        let refresh =
            ui.add_child_styled(header, Button::new("Refresh").compact(), sized(None, 24.0))?;
        let files = ui.add_child_styled(files_page, BrowserList::new(22.0), grow())?;
        // Project Media.
        let media_page = ui.add_child_styled(tabs, Container::new(), column(0.0))?;
        let media_empty = ui.add_child_styled(
            media_page,
            Label::new("").with_token(t::SMALL),
            Style {
                margin: zonus_ui::taffy::Rect::length(8.0),
                ..Style::DEFAULT
            },
        )?;
        let media = ui.add_child_styled(media_page, BrowserList::new(26.0), grow())?;
        // Presets: its view builds into the page.
        let presets_page = ui.add_child_styled(tabs, Container::new(), column(0.0))?;
        let presets = crate::presets_tab_view::PresetsTab::build(ui, presets_page)?;
        let audition = crate::audition_bar::AuditionBar::build(ui, parent)?;
        Some(Self {
            tabs,
            places,
            pin,
            up,
            refresh,
            path,
            files,
            media,
            media_empty,
            presets,
            audition,
        })
    }

    pub fn files_list(&self) -> WidgetId {
        self.files
    }

    pub fn media_list(&self) -> WidgetId {
        self.media
    }

    /// The Files tab as `scene` says.
    pub fn show_files(&self, ui: &mut Ui, scene: FilesScene) {
        let FilesScene {
            places,
            folder,
            can_go_up,
            rows,
            selected,
            drag,
        } = scene;
        ui.with_widget::<PlacesBar, _>(self.places, |b, ctx| b.set_places(ctx, places));
        ui.with_widget::<Label, _>(self.path, |l, ctx| l.set_text(ctx, folder));
        ui.with_widget::<Button, _>(self.up, |b, ctx| b.set_enabled(ctx, can_go_up));
        ui.with_widget::<BrowserList, _>(self.files, |l, ctx| {
            l.set_rows(ctx, rows);
            l.set_selected(ctx, selected);
            l.set_drag(drag);
        });
    }

    /// The Project Media tab.
    pub fn show_media(
        &self,
        ui: &mut Ui,
        rows: Vec<ListRow>,
        selected: Vec<usize>,
        empty: Option<&str>,
        drag: Option<Vec<std::path::PathBuf>>,
    ) {
        let empty = empty.unwrap_or_default().to_string();
        ui.with_widget::<Label, _>(self.media_empty, |l, ctx| l.set_text(ctx, empty));
        ui.with_widget::<BrowserList, _>(self.media, |l, ctx| {
            l.set_rows(ctx, rows);
            l.set_selected(ctx, selected);
            l.set_drag(drag);
        });
    }

    /// A row's menu in one of the lists.
    pub fn show_row_menu(&self, ui: &mut Ui, list: WidgetId, rows: &[MenuRow], at: Point) {
        crate::browser_list::show_menu(ui, list, rows, at);
    }

    pub fn select_tab(&self, ui: &mut Ui, tab: usize) {
        ui.with_widget::<Tabs, _>(self.tabs, |t, ctx| t.set_selected(ctx, tab));
        self.tab_shown(ui, tab);
    }

    /// The audition bar belongs to the two tabs that hold audio.
    pub fn tab_shown(&self, ui: &mut Ui, tab: usize) {
        crate::presets_tab_view::set_hidden(ui, self.audition.row(), tab == PRESETS_TAB);
    }

    pub fn tab(&self, ui: &mut Ui) -> usize {
        ui.with_widget::<Tabs, _>(self.tabs, |t, _| t.selected())
            .unwrap_or(0)
    }

    /// An action of the Browser's, if `action` is one.
    pub fn on_action(&self, action: &Action) -> Option<BrowserAction> {
        if let Some(a) = self.presets.on_action(action) {
            return Some(BrowserAction::Presets(a));
        }
        if let Some(a) = self.audition.on_action(action) {
            return Some(BrowserAction::Audition(a));
        }
        let s = action.source;
        if let Some(a) = action.get::<BrowserAction>() {
            return (s == self.places).then(|| a.clone());
        }
        if let Some(a) = action.get::<BrowserListAction>() {
            return match s {
                s if s == self.files => Some(BrowserAction::Files(a.clone())),
                s if s == self.media => Some(BrowserAction::Media(a.clone())),
                _ => None,
            };
        }
        if let Some(TabsAction::Selected(i)) = action.get::<TabsAction>() {
            return (s == self.tabs).then_some(BrowserAction::Tab(*i));
        }
        if action.get::<ButtonAction>().is_some() {
            return match s {
                s if s == self.pin => Some(BrowserAction::Pin),
                s if s == self.up => Some(BrowserAction::Up),
                s if s == self.refresh => Some(BrowserAction::Refresh),
                _ => None,
            };
        }
        None
    }
}
