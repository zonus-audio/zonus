//! What the FX chain panel draws (C++ `FxChainPanel::paint`, `paintTreeBar`, `refreshSelectedBlock`):
//! the graph's blocks, links, "+"s and drop marks, the tree chips, the selected block's strip,
//! and the states that dim it all (the whole chain bypassed, the track frozen). Plain data; the
//! view picks the colours from the theme.

use zonus_box::Uuid;
use zonus_model::fx_role::{self, Role};
use zonus_model::plugin::{self, PluginRef};
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::fx_chain_panel::{FxChainPanel, SCROLL_W};
use crate::fx_graph_layout::{CAP_H, Connector, DropKind};
use crate::fx_tree_bar;
use crate::geometry::Rect;

/// What a block's left edge says, one thing at a time and in this order: solo (transient, and the
/// loudest claim), a block that receives nothing (something is wrong), then what the block IS --
/// an instrument, or a MIDI effect, in the MIDI colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlockEdge {
    #[default]
    None,
    Solo,
    Starved,
    Instrument,
    MidiFx,
}

/// One block of the graph.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockDraw {
    pub device: Uuid,
    pub bounds: Rect,
    pub name: String,
    pub selected: bool,
    pub bypassed: bool,
    pub muted: bool,
    pub soloed: bool,
    pub dry_muted: bool,
    /// Being dragged: drawn faded.
    pub dragged: bool,
    /// Muted, or an effect in front of the instrument that is handed silence: drawn dim, because
    /// the whole defect was that nothing on screen looked wrong.
    pub dim: bool,
    pub edge: BlockEdge,
    /// A stand-in for a device this machine cannot make: what is wrong, in place of the badges.
    pub missing: Option<&'static str>,
    /// On a track wider than two, the channels it works on ("3/4", "1-16"), left of its badges.
    pub channels: Option<String>,
}

/// A "+", lit when the pointer is on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InsertDraw {
    pub bounds: Rect,
    pub hot: bool,
}

/// The graph's scrollbar: where, and over what range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollDraw {
    pub bar: Rect,
    pub content: i32,
    pub visible: i32,
    pub offset: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphScene {
    pub blocks: Vec<BlockDraw>,
    /// Parallel containers' outlines.
    pub containers: Vec<Rect>,
    /// The links, the in and out caps' included.
    pub connectors: Vec<Connector>,
    /// "in" and "out", where they are written.
    pub caps: Option<(Rect, Rect)>,
    pub inserts: Vec<InsertDraw>,
    /// An empty chain's hint.
    pub empty_text: Option<String>,
    /// Where a dragged block would land.
    pub drop_marker: Option<Rect>,
    /// A block dragged out of the graph: removed when let go.
    pub removing: Option<Rect>,
    pub scroll: Option<ScrollDraw>,
}

/// The selected block's strip along the bottom: its name, and the chain's controls for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StripScene {
    pub caption: String,
    /// A stand-in: its caption says what is wrong, drawn in the missing colour.
    pub missing: bool,
    /// The block's wet/dry mix; None when nothing running is selected.
    pub mix: Option<f32>,
    pub dry_muted: bool,
    /// A plug-in not installed: Scan for Plug-ins in place of its controls (a built-in comes back
    /// with a device library that has it, not with a scan).
    pub scan: bool,
    /// On a track wider than two, which of its channels the device works on; None otherwise, for
    /// a stand-in, and for a device writing all its outputs.
    pub window: Option<crate::fx_channel_window::WindowPicker>,
}

/// A tree chip.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChipDraw {
    pub bounds: Rect,
    pub label: String,
    pub selected: bool,
    /// A disabled tree is dimmed rather than hidden: it is still there, and still yours.
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FxScene {
    pub title: String,
    pub has_track: bool,
    pub chain_bypassed: bool,
    /// The chain is in a freeze render: shown read-only, saying why.
    pub frozen: bool,
    /// Every tree's label, which the view measures to lay the chips out.
    pub tree_labels: Vec<String>,
    pub chips: Vec<ChipDraw>,
    pub add_tree: Option<Rect>,
    /// The shown tree's return level.
    pub tree_level: f32,
    pub graph: GraphScene,
    pub strip: StripScene,
    /// Edit and Remove are offered.
    pub can_edit: bool,
    /// The tree has blocks: Edit and Remove are shown.
    pub has_blocks: bool,
}

impl FxChainPanel {
    /// What the panel shows now.
    pub fn scene(&self, project: &Project) -> FxScene {
        let p = self.parts();
        if p.track.is_nil() {
            return FxScene {
                title: "No track selected".into(),
                ..FxScene::default()
            };
        }
        let frozen = project.is_track_edit_locked(p.track);
        let trees = project.fx_tree_ids(p.track);
        let shown = trees.get(p.tree).copied().unwrap_or(Uuid::nil());
        let chips = self
            .tree_bar()
            .chips
            .iter()
            .filter_map(|c| {
                let t = *trees.get(c.index)?;
                Some(ChipDraw {
                    bounds: c.bounds,
                    label: fx_tree_bar::tree_label(project, t),
                    selected: c.index == p.tree,
                    enabled: project.is_fx_tree_enabled(t),
                })
            })
            .collect();
        let track_box = project.track_box(p.track);
        let selected_running = !p.selected.is_nil() && !p.stand_ins.contains(&p.selected);
        let width = project.track_channels(p.track);
        let selected_box = project.graph().get_box(p.selected);
        let strip = match selected_box {
            None => StripScene {
                caption: "(select an effect)".into(),
                ..StripScene::default()
            },
            Some(b) => {
                let name = device_name(project, p.selected, p.registry);
                let missing = !selected_running;
                StripScene {
                    caption: if missing {
                        format!("{name}  -  {}", missing_strip_caption(b))
                    } else {
                        name
                    },
                    missing,
                    mix: selected_running.then(|| b.get(key::MIX).to_double() as f32),
                    dry_muted: b.get(key::DRY_MUTE).to_bool(),
                    scan: missing && plugin::is_hosted(b),
                    window: selected_running
                        .then(|| {
                            let ran = p.run_widths.get(&p.selected).copied();
                            crate::fx_channel_window::picker(project, p.selected, width, ran)
                        })
                        .flatten(),
                }
            }
        };
        FxScene {
            title: format!("FX  -  {}", project.track_name(p.track)),
            has_track: true,
            chain_bypassed: track_box.is_some_and(|b| b.get(key::FX_CHAIN_BYPASS).to_bool()),
            frozen,
            tree_labels: self.tree_labels(project),
            chips,
            add_tree: (!self.tree_bar().row.is_empty()).then_some(self.tree_bar().add),
            tree_level: project.fx_tree_wet(shown),
            graph: self.graph_scene(project, frozen),
            strip,
            // A block selected (C++ `updateFxActions`); the buttons are not shown on an empty tree.
            can_edit: !p.selected.is_nil() && p.order.contains(&p.selected) && !frozen,
            has_blocks: !p.order.is_empty(),
        }
    }

    fn graph_scene(&self, project: &Project, frozen: bool) -> GraphScene {
        let p = self.parts();
        let l = p.layout;
        let mut g = GraphScene {
            containers: l.containers.clone(),
            connectors: l.connectors.clone(),
            // Nothing lands on a frozen chain, so it offers nowhere to put anything.
            inserts: if frozen {
                Vec::new()
            } else {
                l.inserts
                    .iter()
                    .enumerate()
                    .map(|(i, ip)| InsertDraw {
                        bounds: ip.bounds,
                        hot: p.hovered == Some(i),
                    })
                    .collect()
            },
            ..GraphScene::default()
        };
        if p.content_h > p.size.1 {
            g.scroll = Some(ScrollDraw {
                bar: Rect::new(p.size.0 - SCROLL_W, 0, SCROLL_W, p.size.1),
                content: p.content_h,
                visible: p.size.1,
                offset: p.scroll_y,
            });
        }
        if p.order.is_empty() {
            g.empty_text = Some(if frozen { "Frozen." } else { "No effects yet." }.into());
            return g;
        }
        let width = project.track_channels(p.track);
        let a = l.area;
        let (inc, outc) = (
            Rect::new(a.x, a.y, a.w, CAP_H),
            Rect::new(a.x, a.bottom() - CAP_H, a.w, CAP_H),
        );
        g.caps = Some((inc, outc));
        let cx = a.x + a.w / 2;
        g.connectors.push(((cx, a.y + CAP_H / 2), l.root_in));
        g.connectors
            .push((l.root_out, (cx, a.bottom() - CAP_H / 2)));

        // What each block IS, so the chain can say the order it already has. BY BOX ID: the
        // roles are in CHAIN order and a device's index is its insertion order.
        let roles = project.fx_roles_in_tree(p.track, p.tree);
        let (dragged, target) = p.dragging.unzip();
        for b in &l.blocks {
            let device = p
                .order
                .get(b.device as usize)
                .copied()
                .unwrap_or(Uuid::nil());
            let Some(db) = project.graph().get_box(device) else {
                continue;
            };
            let flag = |k: &str| db.get(k).to_bool();
            let pos = roles.position_of(device);
            let role = pos.map_or(Role::AudioFx, |i| roles.roles[i]);
            let starved = pos.is_some_and(|i| fx_role::receives_nothing(i, &roles.roles));
            let soloed = flag(key::SOLOED);
            let stand_in = p.stand_ins.contains(&device);
            g.blocks.push(BlockDraw {
                device,
                bounds: b.bounds,
                name: device_name(project, device, p.registry),
                selected: device == p.selected,
                bypassed: flag(key::BYPASS),
                muted: flag(key::MUTED),
                soloed,
                dry_muted: flag(key::DRY_MUTE),
                dragged: dragged == Some(device),
                dim: flag(key::MUTED) || starved,
                edge: if soloed {
                    BlockEdge::Solo
                } else if starved {
                    BlockEdge::Starved
                } else if role == Role::Instrument {
                    BlockEdge::Instrument
                } else if role == Role::MidiFx {
                    BlockEdge::MidiFx
                } else {
                    BlockEdge::None
                },
                missing: stand_in.then(|| missing_caption(db)),
                channels: crate::fx_channel_window::block_channels(
                    project,
                    device,
                    width,
                    p.run_widths.get(&device).copied(),
                ),
            });
        }
        match target {
            Some(t) if t.kind == DropKind::Remove => {
                g.removing = dragged
                    .and_then(|d| g.blocks.iter().find(|b| b.device == d))
                    .map(|b| b.bounds);
            }
            Some(t) if t.kind != DropKind::None => g.drop_marker = Some(t.marker),
            _ => {}
        }
        g
    }
}

/// What a stand-in says of itself.
fn missing_caption(b: &zonus_box::BoxData) -> &'static str {
    if plugin::is_hosted(b) {
        "not installed"
    } else {
        "not in this build"
    }
}

/// What the strip says of a stand-in: what is wrong, and that nothing was lost.
fn missing_strip_caption(b: &zonus_box::BoxData) -> &'static str {
    if plugin::is_hosted(b) {
        "not installed; its settings are kept"
    } else {
        "not in this build's devices; its settings are kept"
    }
}

/// A device box's name: a plug-in's own, a built-in's from the registry (its id without one).
pub fn device_name(
    project: &Project,
    device: Uuid,
    registry: &[crate::preset_catalog::DeviceInfo],
) -> String {
    let Some(b) = project.graph().get_box(device) else {
        return "?".into();
    };
    if plugin::is_hosted(b) {
        let n = b.get(key::NAME).to_text();
        return if n.is_empty() {
            PluginRef::of(b).unwrap_or_default().display_name()
        } else {
            n
        };
    }
    let id = b.get(key::DEVICE_ID).to_text();
    registry
        .iter()
        .find(|d| d.id == id)
        .map_or(id, |d| d.name.clone())
}
