//! The performance panel: the block against its deadline and a
//! minute of it, what the figures say to do, the threads, and the tracks with their plug-ins worst
//! first. It shows what the app gives it (`zonus_app_core::performance::PerformanceView`) and
//! reports nothing: it is read, not operated.

use std::cell::RefCell;
use std::rc::Rc;

use zonus_app_core::performance::{PerformanceView, TrackRow};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{Column, Label, PaintCtx, Rect as R, Size as S, Table, Ui, Widget, WidgetId};

use crate::arrangement::grow;
use crate::arrangement_strips::colour;
use crate::theme::tokens as t;

/// The history strip's height.
const HISTORY_H: f32 = 48.0;

/// The worst block per tick as bars against the deadline (its line at 100 %): green, amber past
/// 70 %, red past 100 %.
#[derive(Default)]
struct HistoryStrip {
    values: Vec<f32>,
    capacity: usize,
}

impl Widget for HistoryStrip {
    fn paint(&mut self, ctx: &mut PaintCtx) {
        let S { w, h } = ctx.size();
        ctx.fill(R::new(0.0, 0.0, w, h), colour(ctx, t::METER_TROUGH));
        let n = self.capacity.max(1);
        let step = w / n as f32;
        // 125 % is the top: a block past its deadline still shows how far past.
        let y_of = |pct: f32| h - (pct / 125.0).clamp(0.0, 1.0) * h;
        let offset = n.saturating_sub(self.values.len());
        for (k, v) in self.values.iter().enumerate() {
            let token = match *v {
                v if v >= 100.0 => t::METER_HIGH,
                v if v >= 70.0 => t::METER_MID,
                _ => t::METER_LOW,
            };
            let x = (offset + k) as f32 * step;
            let top = y_of(*v);
            ctx.fill(R::new(x, top, step.max(1.0), h - top), colour(ctx, token));
        }
        ctx.fill(R::new(0.0, y_of(100.0), w, 1.0), colour(ctx, t::DIVIDER));
    }
}

/// The table rows as text, shared with the tables' cell functions.
#[derive(Default)]
struct Shown {
    threads: Vec<[String; 6]>,
    other: Vec<[String; 2]>,
    tracks: Vec<[String; 6]>,
    memory: Vec<[String; 3]>,
}

pub struct PerformancePanel {
    summary: WidgetId,
    device: WidgetId,
    history: WidgetId,
    note: WidgetId,
    work: WidgetId,
    threads: WidgetId,
    other: WidgetId,
    tracks: WidgetId,
    memory: WidgetId,
    shown: Rc<RefCell<Shown>>,
}

fn label(ui: &mut Ui, parent: WidgetId, token: &'static str) -> Option<WidgetId> {
    ui.add_child_styled(
        parent,
        Label::new("").with_token(token),
        Style {
            size: Size {
                width: auto(),
                height: length(20.0),
            },
            flex_shrink: 0.0,
            ..Style::DEFAULT
        },
    )
}

fn table_style(min: f32) -> Style {
    Style {
        min_size: Size {
            width: length(0.0),
            height: length(min),
        },
        ..grow()
    }
}

/// "1.234 ms".
fn ms(v: f32) -> String {
    format!("{v:.3} ms")
}

/// The tracks' table: a track's row, then its plug-ins' indented under it; where a track's chain
/// runs (live, or rendered ahead) on its own row.
fn track_rows(tracks: &[TrackRow]) -> Vec<[String; 6]> {
    let mut rows = Vec::new();
    for tr in tracks {
        rows.push([
            tr.name.clone(),
            ms(tr.average_ms),
            ms(tr.worst_ms),
            format!("{:.1} % CPU", tr.average_pct),
            String::new(),
            tr.where_words(),
        ]);
        for d in &tr.devices {
            rows.push([
                format!("    {}", d.name),
                ms(d.average_ms),
                ms(d.worst_ms),
                format!(
                    "{:.1} % CPU, {:.0} % of the track",
                    d.block_pct, d.share_pct
                ),
                if d.latency > 0 {
                    format!("{} samples", d.latency)
                } else {
                    String::new()
                },
                String::new(),
            ]);
        }
    }
    rows
}

impl PerformancePanel {
    /// The panel inside `parent`, which becomes a column.
    pub fn build(ui: &mut Ui, parent: WidgetId) -> Option<Self> {
        ui.set_style(
            parent,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: Rect::length(8.0),
                gap: Size {
                    width: length(0.0),
                    height: length(4.0),
                },
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                ..grow()
            },
        );
        let summary = label(ui, parent, t::TEXT_BRIGHT)?;
        let device = label(ui, parent, t::TEXT_MUTED)?;
        let history = ui.add_child_styled(
            parent,
            HistoryStrip {
                values: Vec::new(),
                capacity: zonus_app_core::performance::HISTORY_TICKS,
            },
            Style {
                size: Size {
                    width: auto(),
                    height: length(HISTORY_H),
                },
                flex_shrink: 0.0,
                ..Style::DEFAULT
            },
        )?;
        let work = label(ui, parent, t::TEXT)?;
        let note = label(ui, parent, t::ACCENT_LIGHT)?;

        let shown: Rc<RefCell<Shown>> = Rc::default();
        let cells = Rc::clone(&shown);
        let threads = Table::new(
            vec![
                Column::new("Thread", 120.0),
                Column::new("Busy", 70.0),
                Column::new("Worst block", 90.0),
                Column::new("CPU", 70.0),
                Column::new("Tasks / block", 100.0),
                Column::new("Real-time", 140.0),
            ],
            0,
            move |r, c| {
                cells
                    .borrow()
                    .threads
                    .get(r)
                    .map(|row| row[c].clone())
                    .unwrap_or_default()
            },
        );
        let threads = ui.add_child_styled(parent, threads, table_style(90.0))?;
        let cells = Rc::clone(&shown);
        let other = Table::new(
            vec![
                Column::new("Part of Zonus", 120.0),
                Column::new("Now", 560.0),
            ],
            0,
            move |r, c| {
                cells
                    .borrow()
                    .other
                    .get(r)
                    .map(|row| row[c].clone())
                    .unwrap_or_default()
            },
        );
        let other = ui.add_child_styled(parent, other, table_style(80.0))?;
        let cells = Rc::clone(&shown);
        let tracks = Table::new(
            vec![
                Column::new("Track / plug-in", 220.0),
                Column::new("Average", 90.0),
                Column::new("Worst", 90.0),
                Column::new("Share (average)", 200.0),
                Column::new("Latency", 100.0),
                Column::new("Runs", 200.0),
            ],
            0,
            move |r, c| {
                cells
                    .borrow()
                    .tracks
                    .get(r)
                    .map(|row| row[c].clone())
                    .unwrap_or_default()
            },
        );
        let tracks = ui.add_child_styled(parent, tracks, table_style(120.0))?;
        let cells = Rc::clone(&shown);
        let memory = Table::new(
            vec![
                Column::new("Memory", 140.0),
                Column::new("Size", 90.0),
                Column::new("What", 520.0),
            ],
            0,
            move |r, c| {
                cells
                    .borrow()
                    .memory
                    .get(r)
                    .map(|row| row[c].clone())
                    .unwrap_or_default()
            },
        );
        let memory = ui.add_child_styled(parent, memory, table_style(120.0))?;
        Some(Self {
            summary,
            device,
            history,
            note,
            work,
            threads,
            other,
            tracks,
            memory,
            shown,
        })
    }

    /// The figures as `v` has them.
    pub fn show(&self, ui: &mut Ui, v: &PerformanceView) {
        let set = |ui: &mut Ui, id: WidgetId, text: String| {
            ui.with_widget::<Label, _>(id, |l, ctx| {
                if l.text() != text {
                    l.set_text(ctx, text);
                }
            });
        };
        set(
            ui,
            self.summary,
            format!(
                "Load {:.0} %   Worst block {:.0} % (last 10 s: {:.0} %)   Dropouts {}",
                v.load_pct, v.worst_pct, v.worst_recent_pct, v.xruns
            ),
        );
        set(ui, self.device, v.device.clone());
        set(
            ui,
            self.work,
            if v.measured {
                format!(
                    "The tracks' work {:.0} % of a block, its longest chain {:.0} %",
                    v.work_pct, v.critical_pct
                )
            } else {
                "Measuring...".to_string()
            },
        );
        set(ui, self.note, v.note.clone().unwrap_or_default());
        ui.with_widget::<HistoryStrip, _>(self.history, |h, ctx| {
            h.values.clone_from(&v.history);
            ctx.request_paint();
        });

        let threads: Vec<[String; 6]> = v
            .threads
            .iter()
            .map(|th| {
                [
                    th.name.clone(),
                    format!("{:.0} %", th.busy_pct),
                    format!("{:.0} %", th.worst_pct),
                    format!("{:.0} %", th.cpu_pct),
                    if th.shared_per_block > 0.0 {
                        format!(
                            "{:.1} + {:.1} shared",
                            th.tasks_per_block, th.shared_per_block
                        )
                    } else {
                        format!("{:.1}", th.tasks_per_block)
                    },
                    th.realtime.clone(),
                ]
            })
            .collect();
        let tracks = track_rows(&v.tracks);
        let other: Vec<[String; 2]> = v
            .other
            .iter()
            .map(|o| [o.part.clone(), o.figure.clone()])
            .collect();
        let memory: Vec<[String; 3]> = v
            .memory
            .iter()
            .map(|m| [m.part.clone(), m.size.clone(), m.detail.clone()])
            .collect();
        let (thread_count, other_count, track_count, memory_count) = {
            let s = self.shown.borrow();
            (
                (s.threads != threads).then_some((s.threads.len(), threads.len())),
                (s.other != other).then_some((s.other.len(), other.len())),
                (s.tracks != tracks).then_some((s.tracks.len(), tracks.len())),
                (s.memory != memory).then_some((s.memory.len(), memory.len())),
            )
        };
        {
            let mut s = self.shown.borrow_mut();
            s.threads = threads;
            s.other = other;
            s.tracks = tracks;
            s.memory = memory;
        }
        for (id, change) in [
            (self.threads, thread_count),
            (self.other, other_count),
            (self.tracks, track_count),
            (self.memory, memory_count),
        ] {
            if let Some((was, now)) = change {
                ui.with_widget::<Table, _>(id, |t, ctx| {
                    if was == now {
                        t.refresh(ctx);
                    } else {
                        t.set_count(ctx, now);
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zonus_app_core::arrangement::Uuid;
    use zonus_app_core::performance::DeviceRow;

    #[test]
    fn a_tracks_plug_ins_follow_it_indented() {
        let rows = track_rows(&[TrackRow {
            box_id: Uuid::nil(),
            name: "Guitar".into(),
            average_ms: 1.5,
            worst_ms: 2.0,
            worst_pct: 19.0,
            average_pct: 14.5,
            ahead: true,
            ready_blocks: 18,
            late: 0,
            devices: vec![DeviceRow {
                box_id: Uuid::nil(),
                name: "Z-FX Amp".into(),
                average_ms: 1.25,
                worst_ms: 1.75,
                block_pct: 12.0,
                share_pct: 83.0,
                latency: 64,
            }],
        }]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][0], "Guitar");
        assert_eq!(rows[0][3], "14.5 % CPU");
        assert_eq!(rows[1][3], "12.0 % CPU, 83 % of the track");
        assert_eq!(rows[1][0], "    Z-FX Amp");
        assert_eq!(
            (rows[0][5].as_str(), rows[1][5].as_str()),
            ("ahead, 18 blocks ready", ""),
            "where the track's chain runs, on its row"
        );
        assert_eq!(
            (rows[1][1].as_str(), rows[1][4].as_str()),
            ("1.250 ms", "64 samples")
        );
    }
}
