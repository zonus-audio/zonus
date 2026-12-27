//! The take folder's right-click menus, as data (the C++ `ArrangementView::showTakeMenu`,
//! `showCompMenu`): a take in its row -- rename, delete, reverse, loop and its fades, the fade's
//! own shapes when the click was on one -- and a comp's chip -- rename, duplicate, delete (never the
//! last). Each choice is one undo step; renaming opens the in-place field, which is the app's.
//!
//! A take's gain and mute are not here: a take is heard only through the comp that selects it.

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::arrangement::Arrangement;
use crate::clip_menu::shapes;
use crate::menu_rows::{MenuRow, item, item_if, ticked};
use crate::take_edit::TakeEditKind;
use crate::view_state::ViewState;

const BASE: u32 = 0xF200_0000;
pub const TAKE_RENAME: u32 = BASE + 1;
pub const TAKE_DELETE: u32 = BASE + 2;
pub const TAKE_REVERSE: u32 = BASE + 3;
pub const TAKE_LOOP: u32 = BASE + 4;
pub const TAKE_FADE_IN_SHAPE: u32 = BASE + 100;
pub const TAKE_FADE_OUT_SHAPE: u32 = BASE + 200;
pub const TAKE_REMOVE_FADES: u32 = BASE + 300;
pub const TAKE_REMOVE_FADE_IN: u32 = BASE + 301;
pub const TAKE_REMOVE_FADE_OUT: u32 = BASE + 302;
pub const CHIP_RENAME: u32 = BASE + 0x1001;
pub const CHIP_DUPLICATE: u32 = BASE + 0x1002;
pub const CHIP_DELETE: u32 = BASE + 0x1003;
/// The compact switcher's comps, first at this id.
pub const DROPDOWN_PICK: u32 = BASE + 0x1100;

/// What the menu was opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompMenuTarget {
    /// A take of comp group `comp`; `zone` is the fade the click was on, if one.
    Take {
        comp: Uuid,
        take: Uuid,
        zone: Option<TakeEditKind>,
    },
    /// Comp `index` of comp group `comp`, by its chip.
    Chip { comp: Uuid, index: i32 },
    /// The compact "▾ active" switcher of comp group `comp`, shown when its chips do not fit.
    Dropdown { comp: Uuid },
}

/// What a choice asks of the app beyond the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompMenuOutcome {
    Edited,
    /// Open the name field on the target.
    Rename,
    Nothing,
}

/// A take's fades, their curves, reversed and looped, as its box says.
struct TakeState {
    name: String,
    fades: (i64, i64),
    curves: (i32, i32),
    reversed: bool,
    looped: bool,
}

fn take_state(project: &Project, take: Uuid) -> Option<TakeState> {
    let b = project.graph().get_box(take)?;
    let tc = project.time_conv();
    let int = |k: &str| if b.has(k) { b.get(k).to_int() } else { 1 };
    Some(TakeState {
        name: b.get(key::NAME).to_text(),
        fades: (
            zonus_model::boxtime::fade_in(b, &tc),
            zonus_model::boxtime::fade_out(b, &tc),
        ),
        curves: (int(key::FADE_IN_CURVE), int(key::FADE_OUT_CURVE)),
        reversed: b.get(key::REVERSED).to_bool(),
        looped: b.get(key::LOOP_ENABLED).to_bool(),
    })
}

/// A comp's label as its chip shows it: its name, else A, B, ...
pub fn comp_label(project: &Project, comp: Uuid, index: i32) -> String {
    let comps = project.comps(comp);
    match usize::try_from(index).ok().and_then(|i| comps.get(i)) {
        Some(c) if !c.name.is_empty() => c.name.clone(),
        _ if (0..26).contains(&index) => char::from(b'A' + index as u8).to_string(),
        _ => (index + 1).to_string(),
    }
}

/// The menu for `target`.
pub fn comp_menu(project: &Project, target: CompMenuTarget) -> Vec<MenuRow> {
    match target {
        CompMenuTarget::Take { take, zone, .. } => {
            let Some(st) = take_state(project, take) else {
                return Vec::new();
            };
            let mut rows = vec![
                MenuRow::Header(if st.name.is_empty() {
                    "Take".into()
                } else {
                    st.name.clone()
                }),
                item(TAKE_RENAME, "Rename take"),
                item(TAKE_DELETE, "Delete take"),
                MenuRow::Separator,
                ticked(TAKE_REVERSE, "Reverse", st.reversed),
                ticked(TAKE_LOOP, "Loop", st.looped),
                MenuRow::Separator,
            ];
            match zone {
                Some(TakeEditKind::FadeIn) => {
                    rows.push(MenuRow::Header("Fade In".into()));
                    rows.extend(shapes(TAKE_FADE_IN_SHAPE, st.curves.0, true));
                    rows.push(item_if(
                        TAKE_REMOVE_FADE_IN,
                        "Remove Fade In",
                        st.fades.0 > 0,
                    ));
                }
                Some(TakeEditKind::FadeOut) => {
                    rows.push(MenuRow::Header("Fade Out".into()));
                    rows.extend(shapes(TAKE_FADE_OUT_SHAPE, st.curves.1, false));
                    rows.push(item_if(
                        TAKE_REMOVE_FADE_OUT,
                        "Remove Fade Out",
                        st.fades.1 > 0,
                    ));
                }
                _ => {
                    rows.push(MenuRow::Submenu {
                        title: "Fade In Shape".into(),
                        rows: shapes(TAKE_FADE_IN_SHAPE, st.curves.0, true),
                    });
                    rows.push(MenuRow::Submenu {
                        title: "Fade Out Shape".into(),
                        rows: shapes(TAKE_FADE_OUT_SHAPE, st.curves.1, false),
                    });
                    rows.push(item_if(
                        TAKE_REMOVE_FADES,
                        "Remove Fades",
                        st.fades.0 > 0 || st.fades.1 > 0,
                    ));
                }
            }
            rows
        }
        CompMenuTarget::Dropdown { comp } => {
            // Every comp to pick, then the chip's verbs on the active one (`showCompDropdownMenu`).
            let active = project.active_comp(comp);
            let mut rows: Vec<MenuRow> = (0..project.comps(comp).len() as i32)
                .map(|i| {
                    ticked(
                        DROPDOWN_PICK + i as u32,
                        &format!("Comp {}", comp_label(project, comp, i)),
                        i == active,
                    )
                })
                .collect();
            rows.push(MenuRow::Separator);
            rows.push(item(CHIP_RENAME, "Rename active"));
            rows.push(item(CHIP_DUPLICATE, "Duplicate active"));
            rows.push(item_if(
                CHIP_DELETE,
                "Delete active",
                project.comps(comp).len() > 1,
            ));
            rows
        }
        CompMenuTarget::Chip { comp, index } => vec![
            MenuRow::Header(format!("Comp {}", comp_label(project, comp, index))),
            item(CHIP_RENAME, "Rename"),
            item(CHIP_DUPLICATE, "Duplicate"),
            item_if(CHIP_DELETE, "Delete", project.comps(comp).len() > 1),
        ],
    }
}

/// A choice from `target`'s menu.
pub fn perform(project: &mut Project, target: CompMenuTarget, id: u32) -> CompMenuOutcome {
    match target {
        CompMenuTarget::Take { comp, take, .. } => {
            let Some(st) = take_state(project, take) else {
                return CompMenuOutcome::Nothing;
            };
            match id {
                TAKE_RENAME => return CompMenuOutcome::Rename,
                TAKE_DELETE => project.remove_take(comp, take),
                TAKE_REVERSE => project.set_clip_reversed(take, !st.reversed),
                TAKE_LOOP => project.set_clip_looped(take, !st.looped),
                // The length kept, the curve set; takes keep a clip's fade keys.
                x if (TAKE_FADE_IN_SHAPE..TAKE_FADE_IN_SHAPE + 5).contains(&x) => {
                    project.set_clip_fade_in(take, st.fades.0, (x - TAKE_FADE_IN_SHAPE) as i32)
                }
                x if (TAKE_FADE_OUT_SHAPE..TAKE_FADE_OUT_SHAPE + 5).contains(&x) => {
                    project.set_clip_fade_out(take, st.fades.1, (x - TAKE_FADE_OUT_SHAPE) as i32)
                }
                TAKE_REMOVE_FADES => project.remove_fades(take),
                TAKE_REMOVE_FADE_IN => project.set_clip_fade_in(take, 0, st.curves.0),
                TAKE_REMOVE_FADE_OUT => project.set_clip_fade_out(take, 0, st.curves.1),
                _ => return CompMenuOutcome::Nothing,
            }
        }
        CompMenuTarget::Dropdown { comp } => {
            let n = project.comps(comp).len() as u32;
            if (DROPDOWN_PICK..DROPDOWN_PICK + n).contains(&id) {
                project.set_active_comp(comp, (id - DROPDOWN_PICK) as i32);
                return CompMenuOutcome::Edited;
            }
            let index = project.active_comp(comp);
            return perform(project, CompMenuTarget::Chip { comp, index }, id);
        }
        CompMenuTarget::Chip { comp, index } => match id {
            CHIP_RENAME => return CompMenuOutcome::Rename,
            CHIP_DUPLICATE => {
                project.duplicate_comp(comp, index, "");
            }
            CHIP_DELETE if project.comps(comp).len() > 1 => project.remove_comp(comp, index),
            _ => return CompMenuOutcome::Nothing,
        },
    }
    CompMenuOutcome::Edited
}

/// Whether an id is one of these menus'.
pub fn is_comp_item(id: u32) -> bool {
    (BASE..BASE + 0x2000).contains(&id)
}

impl Arrangement {
    /// Where take `take`'s name field goes: along the top of its block in its row, as its name is
    /// drawn, kept on screen; None when the block is too narrow or not shown.
    pub fn take_name_rect(
        &mut self,
        project: &Project,
        view: &ViewState,
        take: Uuid,
    ) -> Option<(f32, f32, f32, f32)> {
        let scene = self.lanes_scene(project, view);
        let c = scene.clips.iter().find(|c| c.id == take)?;
        let left = c.x.max(0.0) + 2.0;
        let right = (c.x + c.w).min(self.width as f32) - 2.0;
        (right - left >= 24.0).then_some((left, c.y + 1.0, right - left, 16.0))
    }
}
