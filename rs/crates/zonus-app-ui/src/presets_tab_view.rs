//! The Browser's Presets tab (C++ `PresetsBrowser`): Devices / Chains / Tracks, the search, the
//! scope, the category, the device filter's chip, the tag chips with their counts, the count and
//! Clear filters, the rows grouped by device, and the selected entry's detail with its actions.
//! The model is `zonus-app-core`'s `presets_browser`; this draws what `PresetsScene` says.

use zonus_app_core::preset_catalog::{PresetKind, Scope, TagGroup};
use zonus_app_core::presets_browser::BrowserDetail;
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Combo, ComboAction, Container, FieldAction, FieldOptions, Label,
    TextField, ToggleAction, Ui, WidgetId,
};

use crate::arrangement::{grow, grow_row};
use crate::browser_list::{BrowserList, BrowserListAction, ListRow};
use crate::fx_theme::tokens as t;
use crate::tag_chips_view::{TagChipsAction, TagChipsView, TagSelection};

/// What the person did in the tab.
#[derive(Clone, Debug, PartialEq)]
pub enum PresetsAction {
    Kind(PresetKind),
    Search(String),
    Scope(Scope),
    /// The category combo: 0 is every category, then the categories in order.
    Category(usize),
    ClearDevice,
    Tags(TagSelection),
    ClearFilters,
    List(BrowserListAction),
    /// The detail pane's action button `0` (the primary) or `1`.
    Do(usize),
}

/// What the tab shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetsScene {
    pub kind: PresetKind,
    pub scope: Scope,
    pub categories: Vec<String>,
    /// 0: every category.
    pub category: usize,
    pub device_chip: Option<String>,
    pub vocabulary: Vec<TagGroup>,
    pub tags: TagSelection,
    pub counts: std::collections::BTreeMap<String, usize>,
    pub count_text: String,
    pub rows: Vec<ListRow>,
    pub selected: Vec<usize>,
    pub empty: Option<String>,
    pub detail: BrowserDetail,
    /// What a drag of the selected row carries.
    pub drag: Option<zonus_app_core::preset_drag::PresetDrag>,
}

const KINDS: [(PresetKind, &str); 3] = [
    (PresetKind::Device, "Devices"),
    (PresetKind::Chain, "Chains"),
    (PresetKind::Track, "Tracks"),
];
const SCOPES: [(Scope, &str); 3] = [
    (Scope::All, "All"),
    (Scope::Factory, "Factory"),
    (Scope::User, "User"),
];

pub struct PresetsTab {
    kinds: Vec<WidgetId>,
    search: WidgetId,
    scopes: Vec<WidgetId>,
    category: WidgetId,
    chip: WidgetId,
    tags: WidgetId,
    count: WidgetId,
    clear: WidgetId,
    list: WidgetId,
    empty: WidgetId,
    name: WidgetId,
    info: WidgetId,
    warn: WidgetId,
    done: WidgetId,
    actions: [WidgetId; 2],
}

fn row(h: f32) -> Style {
    Style {
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(4.0),
            height: length(0.0),
        },
        flex_shrink: 0.0,
        ..grow_row(Some(h))
    }
}

fn fixed_h(h: f32) -> Style {
    Style {
        size: zonus_ui::taffy::Size {
            width: auto(),
            height: length(h),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

fn line() -> Style {
    Style {
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

/// `id` taken out of the layout, or put back.
pub(crate) fn set_hidden(ui: &mut Ui, id: WidgetId, hidden: bool) {
    let Some(mut style) = ui.style(id).cloned() else {
        return;
    };
    let display = if hidden { Display::None } else { Display::Flex };
    if style.display != display {
        style.display = display;
        ui.set_style(id, style);
    }
}

impl PresetsTab {
    /// The tab inside `page`, which becomes a column.
    pub fn build(ui: &mut Ui, page: WidgetId) -> Option<Self> {
        ui.set_style(
            page,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(6.0),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(4.0),
                },
                ..grow()
            },
        );
        let kinds_row = ui.add_child_styled(page, Container::new(), row(24.0))?;
        let kinds = KINDS
            .iter()
            .map(|(k, label)| {
                ui.add_child_styled(
                    kinds_row,
                    Button::new(*label)
                        .compact()
                        .latching(*k == PresetKind::Device),
                    fixed_h(22.0),
                )
            })
            .collect::<Option<Vec<_>>>()?;
        let search = ui.add_child_styled(
            page,
            TextField::new("").with_options(FieldOptions {
                select_all_on_focus: false,
                placeholder: Some("Search presets and devices\u{2026}".into()),
                ..FieldOptions::default()
            }),
            fixed_h(24.0),
        )?;
        let filters = ui.add_child_styled(page, Container::new(), row(24.0))?;
        let scopes = SCOPES
            .iter()
            .map(|(s, label)| {
                ui.add_child_styled(
                    filters,
                    Button::new(*label).compact().latching(*s == Scope::All),
                    fixed_h(22.0),
                )
            })
            .collect::<Option<Vec<_>>>()?;
        let category = ui.add_child_styled(filters, Combo::new(&["All categories"], 0), grow())?;
        let chip = ui.add_child_styled(page, Button::new("").compact(), fixed_h(22.0))?;
        let tags = ui.add_child_styled(page, TagChipsView::new(), line())?;
        let count_row = ui.add_child_styled(page, Container::new(), row(22.0))?;
        let count = ui.add_child_styled(count_row, Label::new("").with_token(t::SMALL), grow())?;
        let clear = ui.add_child_styled(
            count_row,
            Button::new("Clear filters").compact(),
            fixed_h(20.0),
        )?;
        let empty = ui.add_child_styled(page, Label::new("").with_token(t::SMALL), line())?;
        let list = ui.add_child_styled(page, BrowserList::new(22.0), grow())?;
        let name = ui.add_child_styled(page, Label::new("").with_token(t::CAPTION), line())?;
        let info = ui.add_child_styled(page, Label::new("").with_token(t::SMALL), line())?;
        let warn =
            ui.add_child_styled(page, Label::new("").with_token(t::CAPTION_MISSING), line())?;
        let buttons = ui.add_child_styled(page, Container::new(), row(24.0))?;
        let a0 = ui.add_child_styled(buttons, Button::new("").compact(), fixed_h(22.0))?;
        let a1 = ui.add_child_styled(buttons, Button::new("").compact(), fixed_h(22.0))?;
        let done = ui.add_child_styled(page, Label::new("").with_token(t::SMALL), line())?;
        Some(Self {
            kinds,
            search,
            scopes,
            category,
            chip,
            tags,
            count,
            clear,
            list,
            empty,
            name,
            info,
            warn,
            done,
            actions: [a0, a1],
        })
    }

    /// The tag groups the tab's chips offer.
    pub fn tag_groups(&self, ui: &mut Ui) -> Vec<TagGroup> {
        ui.with_widget::<TagChipsView, _>(self.tags, |c, _| c.vocabulary().to_vec())
            .unwrap_or_default()
    }

    /// The search field.
    pub fn search(&self) -> WidgetId {
        self.search
    }

    pub fn list(&self) -> WidgetId {
        self.list
    }

    /// The search field emptied, as Clear filters empties the query (C++ `search.clear()`).
    pub fn clear_search(&self, ui: &mut Ui) {
        ui.with_widget::<zonus_ui::TextField, _>(self.search, |f, ctx| f.set_text(ctx, ""));
    }

    pub fn show(&self, ui: &mut Ui, scene: PresetsScene) {
        for (id, (k, _)) in self.kinds.iter().zip(KINDS) {
            let on = k == scene.kind;
            ui.with_widget::<Button, _>(*id, |b, ctx| b.set_on(ctx, on));
        }
        let file_kind = scene.kind != PresetKind::Device;
        for (id, (s, _)) in self.scopes.iter().zip(SCOPES) {
            let on = s == scene.scope;
            ui.with_widget::<Button, _>(*id, |b, ctx| {
                b.set_on(ctx, on);
                // Every chain and template is the user's: no scope to choose.
                b.set_enabled(ctx, !file_kind);
            });
        }
        let mut items: Vec<&str> = vec!["All categories"];
        items.extend(scene.categories.iter().map(String::as_str));
        let category = scene.category.min(items.len() - 1);
        ui.with_widget::<Combo, _>(self.category, |c, ctx| c.set_items(ctx, &items, category));
        set_hidden(ui, self.category, file_kind);
        let chip = scene.device_chip.clone();
        set_hidden(ui, self.chip, chip.is_none());
        if let Some(c) = chip {
            ui.with_widget::<Button, _>(self.chip, |b, ctx| {
                b.set_label(ctx, format!("{c}  \u{d7}"))
            });
        }
        let (vocabulary, tags, counts) = (scene.vocabulary, scene.tags, scene.counts);
        ui.with_widget::<TagChipsView, _>(self.tags, |c, ctx| {
            c.set_vocabulary(ctx, vocabulary);
            c.set_selection(ctx, tags);
            c.set_counts(ctx, counts);
        });
        let texts = [
            (self.count, scene.count_text),
            (self.empty, scene.empty.unwrap_or_default()),
            (self.name, scene.detail.name.clone()),
            (self.info, scene.detail.info.join("\n")),
            (self.warn, scene.detail.warn.join("\n")),
            (self.done, scene.detail.done.clone()),
        ];
        for (id, text) in texts {
            ui.with_widget::<Label, _>(id, |l, ctx| l.set_text(ctx, text));
        }
        for (i, id) in self.actions.iter().enumerate() {
            let label = scene.detail.actions.get(i).map(|a| a.label.clone());
            set_hidden(ui, *id, label.is_none());
            if let Some(l) = label {
                ui.with_widget::<Button, _>(*id, |b, ctx| b.set_label(ctx, l));
            }
        }
        let (rows, selected) = (scene.rows, scene.selected);
        let drag = scene
            .drag
            .map(|d| zonus_ui::DragData::new(d).allow(&[zonus_ui::DropEffect::Copy]));
        ui.with_widget::<BrowserList, _>(self.list, |l, ctx| {
            l.set_rows(ctx, rows);
            l.set_selected(ctx, selected);
            l.set_drag_data(drag);
        });
    }

    /// An action of the tab's, if `action` is one.
    pub fn on_action(&self, action: &Action) -> Option<PresetsAction> {
        let s = action.source;
        if let Some(a) = action.get::<BrowserListAction>() {
            return (s == self.list).then(|| PresetsAction::List(a.clone()));
        }
        if let Some(TagChipsAction::Changed(sel)) = action.get::<TagChipsAction>() {
            return (s == self.tags).then(|| PresetsAction::Tags(sel.clone()));
        }
        if let Some(ComboAction::Selected(i)) = action.get::<ComboAction>() {
            return (s == self.category).then_some(PresetsAction::Category(*i));
        }
        if let Some(FieldAction::Edited(text)) = action.get::<FieldAction>() {
            return (s == self.search).then(|| PresetsAction::Search(text.clone()));
        }
        if action.get::<ToggleAction>().is_some() {
            if let Some(i) = self.kinds.iter().position(|k| *k == s) {
                return Some(PresetsAction::Kind(KINDS[i].0));
            }
            if let Some(i) = self.scopes.iter().position(|k| *k == s) {
                return Some(PresetsAction::Scope(SCOPES[i].0));
            }
        }
        if action.get::<ButtonAction>().is_some() {
            if s == self.chip {
                return Some(PresetsAction::ClearDevice);
            }
            if s == self.clear {
                return Some(PresetsAction::ClearFilters);
            }
            if let Some(i) = self.actions.iter().position(|a| *a == s) {
                return Some(PresetsAction::Do(i));
            }
        }
        None
    }
}
