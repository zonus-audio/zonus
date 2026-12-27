//! What the widgets of FM Six's window do: the tools, the knobs and macros, the envelope's points,
//! the operator cards' mute and solo, the tabs, the lists, and choosing an operator.

use super::*;

impl FmSixApp {
    pub(super) fn tool(&mut self, ui: &mut Ui, tool: Tool) {
        match tool {
            Tool::Previous => self.step(ui, false),
            Tool::Next => self.step(ui, true),
            Tool::Favourite => {
                if let Some(c) = self.current {
                    let name = self.browser.entries[c].info.name.clone();
                    self.browser.toggle_favourite(&name);
                    self.refilter(ui);
                }
            }
            Tool::Init => {
                self.context.apply_preset(&PresetInfo {
                    name: "Init".into(),
                    tags: Vec::new(),
                    values: Vec::new(),
                });
                self.current = None;
                self.unnamed = "Init".into();
                self.say(ui, "Every parameter at its default");
            }
            Tool::Save => self.save(ui),
            Tool::Delete => self.delete(ui),
            Tool::Load => self.load_bank(ui),
            Tool::Randomise => {
                self.seed = self
                    .seed
                    .wrapping_mul(1_664_525)
                    .wrapping_add(1_013_904_223)
                    ^ std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(7, |d| d.subsec_nanos());
                let values = self.values();
                let changes = randomise::mutate(&values, self.force, self.force > 0.5, self.seed);
                self.write(&changes);
                self.current = None;
                self.unnamed = UNSAVED.into();
                self.say(
                    ui,
                    format!("A new sound ({} parameters moved)", changes.len()),
                );
            }
            Tool::Compare => {
                let now = self.values();
                self.compare[self.compare_on] = Some(now.clone());
                self.compare_on = 1 - self.compare_on;
                match self.compare[self.compare_on].clone() {
                    Some(other) => {
                        let changes: Vec<(usize, f64)> =
                            other.iter().copied().enumerate().collect();
                        self.write(&changes);
                    }
                    None => self.compare[self.compare_on] = Some(now),
                }
                self.say(
                    ui,
                    if self.compare_on == 0 {
                        "Sound A"
                    } else {
                        "Sound B"
                    },
                );
            }
            Tool::Copy => {
                let op = self.selected_op;
                let mut copied: Vec<(OpParam, f64)> = (0..p::OP_STRIDE)
                    .map(|w| (OpParam::Legacy(w), self.context.value(p::op(op, w))))
                    .collect();
                copied.extend(
                    [p::OP1_AMS, p::OP1_WAVE, p::OP1_FIXED, p::OP1_FIXHZ]
                        .map(|g| (OpParam::Group(g), self.context.value(g + op))),
                );
                self.clipboard = Some(copied);
                self.say(ui, format!("Copied operator {}", op + 1));
            }
            Tool::Paste => {
                if let Some(copied) = self.clipboard.clone() {
                    let op = self.selected_op;
                    let changes: Vec<(usize, f64)> =
                        copied.iter().map(|(o, v)| (o.index(op), *v)).collect();
                    self.write(&changes);
                    self.say(ui, format!("Pasted onto operator {}", op + 1));
                }
            }
            Tool::Browser | Tool::LockFx | Tool::LockArp => {}
            Tool::StoreCorner(c) => {
                let n = p::MORPH_SET.len();
                let changes: Vec<(usize, f64)> = p::MORPH_SET
                    .iter()
                    .enumerate()
                    .map(|(k, &i)| (p::MORPH_B1 + c * n + k, self.context.value(i)))
                    .collect();
                self.write(&changes);
                self.say(
                    ui,
                    format!("Corner {} is this sound now", ["B", "C", "D"][c]),
                );
            }
        }
    }

    pub(super) fn value_action(&mut self, role: Option<Role>, source: WidgetId, a: &ValueAction) {
        if let Some(Role::Force) = role {
            if let ValueAction::Changed(v) | ValueAction::Committed(v) = a {
                self.force = *v;
            }
            return;
        }
        if let Some(slot) = self.slots.iter_mut().find(|s| s.id == source) {
            let index = slot.target.index(self.selected_op);
            apply_action(&self.context, index, a);
            // What the device holds is what it rounded the knob's value to.
            slot.shown = self.context.value(index);
            if let ValueAction::Touch(true) = a {
                self.touched = Some(index);
            }
        }
    }

    /// The chain: a module chosen shows its controls; a row moved writes the ten slots; a badge
    /// flips the module between the chain and the bus.
    pub(super) fn chain_action(&mut self, ui: &mut Ui, a: ChainAction) {
        match a {
            ChainAction::Chosen(m) => {
                self.fx_selected = m;
                if let Some(id) = self.chain {
                    let rows = self.chain_rows(&self.values());
                    ui.with_widget::<ChainView, _>(id, |w, ctx| w.set(ctx, rows, m));
                }
                for (k, id) in self.fx_pages.iter().enumerate() {
                    let mut style = ui.style(*id).cloned().unwrap_or_default();
                    style.display = if k == m { Display::Flex } else { Display::None };
                    ui.set_style(*id, style);
                }
            }
            ChainAction::Moved { from, to } => {
                let mut order = crate::fm::rack::chain_order(&self.values()).to_vec();
                let m = order.remove(from);
                order.insert(to.min(order.len()), m);
                let changes: Vec<(usize, f64)> = order
                    .iter()
                    .enumerate()
                    .map(|(slot, m)| (p::FX_SLOT1 + slot, *m as f64))
                    .collect();
                self.write(&changes);
                self.say(ui, format!("{} moved to place {}", p::FX_NAMES[m], to + 1));
            }
            ChainAction::Place(m) => {
                let i = p::FX_BUS1 + m;
                let send = self.context.value(i).round() as i32 == 1;
                self.write(&[(i, if send { 0.0 } else { 1.0 })]);
            }
        }
    }

    /// A drag on the custom grid (one cell, one gesture) or on the morph's pad (X and Y together).
    pub(super) fn pad_drag(&mut self, role: Option<Role>, d: PadDrag) {
        let params: Vec<usize> = match (role, d) {
            (Some(Role::Grid), PadDrag::Begin(c) | PadDrag::Set(c, ..) | PadDrag::End(c)) => {
                vec![grid_param(c)]
            }
            (Some(Role::Morph), _) => vec![p::MORPH_X, p::MORPH_Y],
            _ => return,
        };
        match d {
            PadDrag::Begin(_) => params.iter().for_each(|i| self.context.begin(*i)),
            PadDrag::Set(_, x, y) => {
                self.context.set(params[0], f64::from(x));
                if let Some(i) = params.get(1) {
                    self.context.set(*i, f64::from(y));
                }
            }
            PadDrag::End(_) => params.iter().for_each(|i| self.context.end(*i)),
        }
    }

    /// The lane: a click cycles a step's kind, ratchet or octave; a drag on its bar is one gesture
    /// of its level.
    pub(super) fn lane_action(&mut self, a: LaneAction) {
        let at = |n: usize, k: usize| p::ARP_STEP1 + n * p::ARP_STEP_STRIDE + k;
        let cycle = |v: f64, lo: i32, hi: i32| {
            let n = v.round() as i32 + 1;
            f64::from(if n > hi { lo } else { n })
        };
        match a {
            LaneAction::Kind(n) => {
                let i = at(n, 0);
                self.write(&[(i, cycle(self.context.value(i), 0, 2))]);
            }
            LaneAction::Ratchet(n) => {
                let i = at(n, 2);
                self.write(&[(i, cycle(self.context.value(i), 1, 4))]);
            }
            LaneAction::Octave(n) => {
                let i = at(n, 3);
                self.write(&[(i, cycle(self.context.value(i), -2, 2))]);
            }
            LaneAction::LevelBegin(n) => self.context.begin(at(n, 1)),
            LaneAction::Level(n, v) => self.context.set(at(n, 1), f64::from(v)),
            LaneAction::LevelEnd(n) => self.context.end(at(n, 1)),
        }
    }

    /// A number field: its drag is one gesture, from the first change to the commit.
    pub(super) fn number_action(&mut self, source: WidgetId, a: &NumberAction) {
        let Some(slot) = self.slots.iter_mut().find(|s| s.id == source) else {
            return;
        };
        let index = slot.target.index(self.selected_op);
        match a {
            NumberAction::Changed(v) => {
                if self.number_gesture != Some(index) {
                    self.context.begin(index);
                    self.number_gesture = Some(index);
                }
                self.context.set(index, *v);
            }
            NumberAction::Committed(v) => {
                if self.number_gesture.take() != Some(index) {
                    self.context.begin(index);
                }
                self.context.set(index, *v);
                self.context.end(index);
            }
        }
        slot.shown = self.context.value(index);
    }

    /// A source dropped on a knob: a new route of the matrix from it to what the knob sets, at half
    /// its amount, in the first free slot.
    pub(super) fn mod_dropped(&mut self, ui: &mut Ui, d: ModDropped) {
        let Some(zone) = self.zone.and_then(|z| ui.rect(z)) else {
            return;
        };
        let at = zonus_ui::Point::new(zone.x + d.at.x, zone.y + d.at.y);
        let op = self.selected_op;
        let hit = self.slots.iter().find(|s| {
            ui.widget::<Knob>(s.id).is_some() && ui.rect(s.id).is_some_and(|r| r.contains(at))
        });
        let Some(slot) = hit else {
            self.say(ui, "Drop a source on a knob");
            return;
        };
        let index = slot.target.index(op);
        let Some(dest) = destination_of(index) else {
            self.say(ui, format!("{} cannot be modulated", PARAMS[index].name));
            return;
        };
        let free = (0..p::MM_SLOTS).find(|n| {
            let first = p::MM1 + n * p::MM_STRIDE;
            self.context.value(first + p::MM_SRC).round() as i32 == 0
                || self.context.value(first + p::MM_DST).round() as i32 == 0
        });
        let Some(n) = free else {
            self.say(ui, "All twelve routes are in use");
            return;
        };
        let first = p::MM1 + n * p::MM_STRIDE;
        self.write(&[
            (first + p::MM_SRC, d.source as f64),
            (first + p::MM_VIA, 0.0),
            (first + p::MM_DST, dest as f64),
            (first + p::MM_AMT, 0.5),
        ]);
        self.touched = Some(index);
        self.say(
            ui,
            format!(
                "Route {}: {} to {}",
                n + 1,
                p::MOD_SOURCES[d.source],
                p::MOD_DESTS[dest]
            ),
        );
    }

    pub(super) fn envelope_drag(&mut self, d: EnvelopeDrag) {
        let op = self.selected_op;
        match d {
            EnvelopeDrag::Begin(stage) => {
                let values = self.values();
                let (frame, eg) = self.frame_for(&values);
                for i in Self::dragged_params(op, stage) {
                    self.context.begin(i);
                }
                self.drag_base = Some((op, stage, frame, eg));
            }
            EnvelopeDrag::Move { stage, x, loud } => {
                let Some((o, s, frame, base)) = self.drag_base else {
                    return;
                };
                if (o, s) != (op, stage) {
                    return;
                }
                let eg = envelope_edit::drag_keeping(stage, x, loud, &base, &frame);
                // Only what the drag holds (the dragged stage and the next rate), and only when it
                // moved: anything else would reach the host outside a gesture.
                for i in Self::dragged_params(op, stage) {
                    let n = (i - p::op(op, p::EG)) / 2;
                    let v = if (i - p::op(op, p::EG)).is_multiple_of(2) {
                        eg.rate[n]
                    } else {
                        eg.level[n]
                    };
                    if self.context.value(i) != f64::from(v) {
                        self.context.set(i, f64::from(v));
                    }
                }
            }
            EnvelopeDrag::End(stage) => {
                for i in Self::dragged_params(op, stage) {
                    self.context.end(i);
                }
                self.drag_base = None;
            }
        }
    }

    /// What a drag of point `stage` moves: its rate and level, and the next segment's rate (which
    /// keeps the next point where it was).
    fn dragged_params(op: usize, stage: usize) -> Vec<usize> {
        let mut out = vec![
            p::op(op, p::EG + 2 * stage),
            p::op(op, p::EG + 2 * stage + 1),
        ];
        if stage < 3 {
            out.push(p::op(op, p::EG + 2 * (stage + 1)));
        }
        out
    }

    /// A card's mute flips its operator; its solo leaves only that operator sounding, and pressed
    /// again (or another card's solo) puts the mutes back as they were first.
    pub(super) fn card_toggle(&mut self, t: CardToggle) {
        match t {
            CardToggle::Mute(n) => {
                let i = p::OP1_MUTE + n;
                let muted = self.context.value(i).round() as i32 == 1;
                self.write(&[(i, if muted { 0.0 } else { 1.0 })]);
            }
            CardToggle::Solo(n) => {
                let was = self.solo.take().map(|(s, prior)| {
                    let back: Vec<(usize, f64)> = prior
                        .iter()
                        .enumerate()
                        .map(|(m, v)| (p::OP1_MUTE + m, *v))
                        .collect();
                    self.write(&back);
                    s
                });
                if was == Some(n) {
                    return;
                }
                let prior: Vec<f64> = (0..NUM_OPERATORS)
                    .map(|m| self.context.value(p::OP1_MUTE + m))
                    .collect();
                let changes: Vec<(usize, f64)> = (0..NUM_OPERATORS)
                    .map(|m| (p::OP1_MUTE + m, if m == n { 0.0 } else { 1.0 }))
                    .collect();
                self.write(&changes);
                self.solo = Some((n, prior));
            }
        }
    }

    pub(super) fn show_tab(&mut self, ui: &mut Ui, tab: usize) {
        self.tab = tab;
        for (t, id) in self.tab_boxes.iter().enumerate() {
            let mut style = ui.style(*id).cloned().unwrap_or_default();
            style.display = if t == tab {
                Display::Flex
            } else {
                Display::None
            };
            ui.set_style(*id, style);
        }
    }

    pub(super) fn list_action(&mut self, ui: &mut Ui, role: Option<Role>, a: &ListAction) {
        match (role, a) {
            (Some(Role::Categories), ListAction::Selected(rows)) => {
                if let Some(c) = rows
                    .first()
                    .and_then(|r| self.browser.categories().get(*r).cloned())
                {
                    self.category = c;
                    self.refilter(ui);
                }
            }
            (Some(Role::Presets), ListAction::Selected(rows)) => {
                if let Some(entry) = rows.first().and_then(|r| self.shown.get(*r).copied())
                    && self.current != Some(entry)
                {
                    self.choose_preset(ui, entry);
                }
            }
            _ => {}
        }
    }

    /// The operator knobs and choices show the chosen operator's values.
    pub(super) fn retarget(&mut self, ui: &mut Ui) {
        let op = self.selected_op;
        for slot in self
            .slots
            .iter_mut()
            .filter(|s| matches!(s.target, Target::Operator(_)))
        {
            let index = slot.target.index(op);
            let value = self.context.value(index);
            let id = slot.id;
            if ui.widget::<Knob>(id).is_some() {
                // The tooltip names the parameter: now the chosen operator's.
                let name = PARAMS[index].name;
                ui.with_widget::<Knob, _>(id, |k, ctx| {
                    k.set_value(ctx, value);
                    k.set_tooltip(ctx, name);
                });
            } else {
                ui.with_widget::<Segments, _>(id, |s, ctx| {
                    s.set(ctx, value.round().max(0.0) as usize)
                });
            }
            slot.shown = value;
        }
    }
}
