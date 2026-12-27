//! What FM Six's pictures, labels and buttons show, drawn from the functions the audio path calls.

use super::*;

impl FmSixApp {
    // --- what the pictures show ---------------------------------------------------------------------

    pub(super) fn audible(values: &[f64]) -> [bool; NUM_OPERATORS] {
        std::array::from_fn(|n| values[p::op(n, p::LEVEL)] > 0.5)
    }

    /// The envelope of the chosen operator at middle C and full velocity (the real generator, asked
    /// at fewer points), its title, and the four points to drag.
    pub(super) fn trace(&mut self, values: &[f64]) -> (Vec<i32>, String, Vec<(f32, f32)>) {
        let (frame, eg) = self.frame_for(values);
        let span = frame.span_seconds;
        let trace = trace_envelope(
            &eg,
            frame.ceiling,
            frame.speed,
            TRACE_POINTS,
            RELEASE_AT,
            span,
        );
        let handles = envelope_edit::points(&eg, &frame)
            .iter()
            .map(|pt| (pt.x, pt.loud))
            .collect();
        (
            trace,
            format!(
                "OP {} ENVELOPE   C4, vel 127   {span:.2} s",
                self.selected_op + 1
            ),
            handles,
        )
    }

    /// The chosen operator's envelope and the frame its picture is drawn in: during a drag the
    /// frame the drag began with; otherwise the span shown before while the envelope fills at
    /// least half of it and does not outgrow it, else the envelope's own.
    pub(super) fn frame_for(&mut self, values: &[f64]) -> (Frame, EnvelopeParams) {
        let cfg = build_config(values);
        let selected = self.selected_op;
        let op = &cfg.op[selected];
        if let Some((o, _, frame, _)) = self.drag_base
            && o == selected
        {
            return (frame, op.eg);
        }
        let speed = rate_scaling_factor(60, op.rate_scaling);
        let ceiling = Voice::ceiling_for(op, 60, 127);
        let natural = Self::fitting_span(&op.eg, speed, ceiling);
        let span = match self.shown_span {
            Some((o, s)) if o == selected && natural <= s * 1.000_001 && natural >= s * 0.5 => s,
            _ => {
                self.shown_span = Some((selected, natural));
                natural
            }
        };
        (
            Frame {
                span_seconds: span,
                speed,
                ceiling,
                release_at: RELEASE_AT,
            },
            op.eg,
        )
    }

    /// A span all four points fit in: the whole envelope's time over the part before the key comes
    /// up, widened when the release would end past the right edge (it begins at `RELEASE_AT`, so a
    /// long release on a short attack and decay did, and its point could not be taken).
    fn fitting_span(eg: &EnvelopeParams, speed: f64, ceiling: i32) -> f64 {
        let span = envelope_span_seconds(eg, speed) / RELEASE_AT;
        let frame = Frame {
            span_seconds: span,
            speed,
            ceiling,
            release_at: RELEASE_AT,
        };
        const EDGE: f64 = 0.96;
        let pts = envelope_edit::points(eg, &frame);
        // The first three sit at their time over the span; the release's at the key's place plus
        // its time over the span.
        let before = pts[..3].iter().fold(0.0f64, |m, p| m.max(f64::from(p.x)));
        let release = (f64::from(pts[3].x) - RELEASE_AT).max(0.0);
        span.max(span * before / EDGE)
            .max(span * release / (EDGE - RELEASE_AT))
    }

    pub(super) fn is_fixed(values: &[f64], op: usize) -> bool {
        values[p::OP1_FIXED + op].round() as i32 == 1
    }

    /// Operator `op`'s frequency as its card says it: a fixed one in hertz, else the ratio to the
    /// note with the detune in cents beside it.
    pub(super) fn frequency_text(values: &[f64], op: usize) -> String {
        if Self::is_fixed(values, op) {
            let hz = values[p::OP1_FIXHZ + op];
            return if hz >= 1000.0 {
                format!("{:.2} kHz", hz / 1000.0)
            } else {
                format!("{hz:.1} Hz")
            };
        }
        let detune = values[p::op(op, p::DETUNE)].round() as i32;
        let r = crate::fm::core::ratio_for(
            values[p::op(op, p::COARSE)].round() as i32,
            values[p::op(op, p::FINE)].round() as i32,
            7,
        );
        if detune == 7 {
            format!("x {r:.2}")
        } else {
            format!("x {r:.2} {:+.0}ct", f64::from(detune - 7) * 2.7)
        }
    }

    /// What each operator's card says: its role in the algorithm, frequency, level, wave, mute, solo.
    pub(super) fn card_infos(&self, values: &[f64]) -> Vec<CardInfo> {
        let cfg = build_config(values);
        let a = crate::fm::core::algorithm(values[p::ALGO].round() as i32);
        let carriers = cfg.carriers();
        // Who operator `op` modulates: the algorithm's table, or the custom grid's amounts.
        let feeds = |op: usize, t: usize| match &cfg.custom {
            Some(c) => t != op && c.amount[t][op] > 0.0,
            None => a.modulators[t] & (1 << op) != 0,
        };
        (0..NUM_OPERATORS)
            .map(|op| {
                let carrier = carriers & (1 << op) != 0;
                let to: Vec<String> = (0..NUM_OPERATORS)
                    .filter(|t| feeds(op, *t))
                    .map(|t| (t + 1).to_string())
                    .collect();
                let role = match (carrier, to.is_empty()) {
                    (true, true) => "carrier".to_string(),
                    (true, false) => format!("out, to {}", to.join(", ")),
                    (false, false) => format!("to {}", to.join(", ")),
                    (false, true) => "unused".to_string(),
                };
                CardInfo {
                    carrier,
                    role,
                    frequency: Self::frequency_text(values, op),
                    level: (values[p::op(op, p::LEVEL)] / 99.0) as f32,
                    wave: waves::NAMES[waves::effective(values, op)],
                    muted: values[p::OP1_MUTE + op].round() as i32 == 1,
                    soloed: self.solo.as_ref().is_some_and(|(s, _)| *s == op),
                }
            })
            .collect()
    }

    /// The other operators' envelopes in the chosen one's frame, each in its role's colour; the
    /// chosen one's colour; and its stages in time and level.
    pub(super) fn envelope_context(&mut self, values: &[f64]) -> EnvelopeContext {
        let (frame, eg) = self.frame_for(values);
        let cfg = build_config(values);
        let carriers = cfg.carriers();
        let selected = self.selected_op;
        let others = (0..NUM_OPERATORS)
            .filter(|op| *op != selected)
            .map(|n| {
                let op = &cfg.op[n];
                let speed = rate_scaling_factor(60, op.rate_scaling);
                let ceiling = Voice::ceiling_for(op, 60, 127);
                (
                    trace_envelope(
                        &op.eg,
                        ceiling,
                        speed,
                        TRACE_POINTS,
                        RELEASE_AT,
                        frame.span_seconds,
                    ),
                    carriers & (1 << n) != 0,
                )
            })
            .collect();
        let pts = envelope_edit::points(&eg, &frame);
        let span = frame.span_seconds;
        let x = |i: usize| f64::from(pts[i].x);
        let times = [
            x(0) * span,
            (x(1) - x(0)).max(0.0) * span,
            (x(2) - x(1)).max(0.0) * span,
            (x(3) - RELEASE_AT).max(0.0) * span,
        ];
        let summary = format!(
            "atk {}   dec {} / {}   sus {}   rel {}",
            time_text(times[0]),
            time_text(times[1]),
            time_text(times[2]),
            level_text(eg.level[2]),
            time_text(times[3]),
        );
        (others, carriers & (1 << selected) != 0, summary, times)
    }

    /// Everything the pictures, the labels and the buttons are drawn from: the lot, and the chosen
    /// operator.
    pub(super) fn signature(&self) -> Vec<f64> {
        let mut s = self.values();
        s.push(self.selected_op as f64);
        s.push(self.solo.is_some() as u8 as f64);
        s
    }

    pub(super) fn refresh(&mut self, ui: &mut Ui) {
        let values = self.values();
        let selected = self.selected_op;
        let algo = values[p::ALGO].round() as i32;
        let audible = Self::audible(&values);
        if let Some(id) = self.diagram {
            ui.with_widget::<AlgorithmView, _>(id, |w, ctx| w.set(ctx, algo, selected, audible));
        }
        let (trace, title, handles) = self.trace(&values);
        let (others, colour, summary, times) = self.envelope_context(&values);
        if let Some(id) = self.envelope {
            ui.with_widget::<EnvelopeView, _>(id, |w, ctx| {
                w.set(ctx, trace, title, handles);
                w.set_context(ctx, others, colour, summary);
            });
        }
        if let Some(id) = self.cards {
            let cards = self.card_infos(&values);
            ui.with_widget::<OperatorCards, _>(id, |w, ctx| w.set(ctx, cards, selected));
        }
        // A rate knob's tooltip says how long its stage takes, as the picture draws it.
        for slot in &self.slots {
            if let Target::Operator(OpParam::Legacy(what)) = slot.target
                && let Some((stage, false)) = eg_stage(what)
            {
                let tip = format!(
                    "{}: {}",
                    PARAMS[p::op(selected, what)].name,
                    time_text(times[stage])
                );
                ui.with_widget::<Knob, _>(slot.id, |k, ctx| k.set_tooltip(ctx, tip));
            }
        }
        self.show_frequency_knobs(ui, &values);
        let (bp, ld, rd) = (
            values[p::op(selected, p::BREAK_POINT)] as i32,
            values[p::op(selected, p::LEFT_DEPTH)] as i32,
            values[p::op(selected, p::RIGHT_DEPTH)] as i32,
        );
        let (lc, rc) = (
            crate::fm::envelope::ScalingCurve::from_index(
                values[p::op(selected, p::LEFT_CURVE)] as i32,
            ),
            crate::fm::envelope::ScalingCurve::from_index(
                values[p::op(selected, p::RIGHT_CURVE)] as i32,
            ),
        );
        let level = values[p::op(selected, p::LEVEL)];
        let keys: Vec<f32> = (21..=108)
            .map(|n| {
                ((level + level_scaling_offset(n, bp, ld, rd, lc, rc)) / 99.0).clamp(0.0, 1.0)
                    as f32
            })
            .collect();
        if let Some(id) = self.key_curve {
            ui.with_widget::<CurveView, _>(id, |w, ctx| w.set(ctx, keys));
        }
        let curve = values[p::VEL_CURVE].round() as i32;
        let vel: Vec<f32> = (1..=127)
            .map(|v| crate::fm::device::shape_velocity(v, curve) as f32 / 127.0)
            .collect();
        if let Some(id) = self.velocity_curve {
            ui.with_widget::<CurveView, _>(id, |w, ctx| w.set(ctx, vel));
        }
        // The custom algorithm's grid stands where the diagram does while it is chosen.
        let custom = values[p::ALGO_MODE].round() as i32 == 1;
        if let (Some(d), Some(g)) = (self.diagram, self.algo_grid) {
            for (id, on) in [(d, !custom), (g, custom)] {
                let mut style = ui.style(id).cloned().unwrap_or_default();
                let want = if on { Display::Flex } else { Display::None };
                if style.display != want {
                    style.display = want;
                    ui.set_style(id, style);
                }
            }
            let cells = Self::grid_cells(&values);
            ui.with_widget::<AlgoGrid, _>(g, |w, ctx| w.set(ctx, cells));
        }
        if let Some(id) = self.wave_picker {
            let wave = waves::effective(&values, selected);
            ui.with_widget::<WavePicker, _>(id, |w, ctx| w.set(ctx, wave));
        }
        if let Some(id) = self.morph_pad {
            let (x, y) = (values[p::MORPH_X] as f32, values[p::MORPH_Y] as f32);
            ui.with_widget::<MorphPad, _>(id, |w, ctx| w.set(ctx, x, y));
        }
        if let Some(id) = self.lane {
            let cells = self.lane_cells(&values);
            let length = values[p::ARP_LANE].round().max(0.0) as usize;
            ui.with_widget::<LaneView, _>(id, |w, ctx| w.set(ctx, cells, length));
        }
        if let Some(id) = self.chain {
            let rows = self.chain_rows(&values);
            let chosen = self.fx_selected;
            ui.with_widget::<ChainView, _>(id, |w, ctx| w.set(ctx, rows, chosen));
        }
        self.drawn = self.signature();
    }

    /// The custom grid's cells (`to * 7 + column`, the last column the output) from the parameters.
    pub(super) fn grid_cells(values: &[f64]) -> Vec<f32> {
        (0..NUM_OPERATORS)
            .flat_map(|to| {
                (0..=NUM_OPERATORS)
                    .map(move |c| values[grid_param(to * (NUM_OPERATORS + 1) + c)] as f32)
            })
            .collect()
    }

    /// The lane's sixteen steps from the parameters.
    pub(super) fn lane_cells(&self, values: &[f64]) -> Vec<LaneCell> {
        (0..16)
            .map(|n| {
                let at = |k: usize| values[p::ARP_STEP1 + n * p::ARP_STEP_STRIDE + k];
                LaneCell {
                    kind: at(0).round().clamp(0.0, 2.0) as usize,
                    level: at(1) as f32,
                    ratchet: at(2).round() as i32,
                    octave: at(3).round() as i32,
                }
            })
            .collect()
    }

    /// The chain's rows from the parameters: the order the slots give, each module lit while on.
    pub(super) fn chain_rows(&self, values: &[f64]) -> Vec<ChainRow> {
        let rack = crate::fm::rack::RackSetup::read(values, &Matrix::read(values), 120.0);
        rack.order()
            .iter()
            .map(|&m| ChainRow {
                module: m,
                on: rack.is_on(m),
                send: values[p::FX_BUS1 + m].round() as i32 == 1,
            })
            .collect()
    }

    /// The ratio knobs for an operator on a ratio, the fixed frequency for one on a fixed
    /// frequency: only what changes the sound is on show.
    fn show_frequency_knobs(&mut self, ui: &mut Ui, values: &[f64]) {
        let op = self.selected_op;
        let fixed = Self::is_fixed(values, op);
        if self.frequency_shown == Some((op, fixed)) {
            return;
        }
        self.frequency_shown = Some((op, fixed));
        for (ids, on) in [(&self.ratio_only, !fixed), (&self.fixed_only, fixed)] {
            for id in ids {
                let mut style = ui.style(*id).cloned().unwrap_or_default();
                style.display = if on { Display::Flex } else { Display::None };
                ui.set_style(*id, style);
            }
        }
    }

    /// The live output: drawn again when the device put out something since it was last read.
    pub(super) fn refresh_scope(&mut self, ui: &mut Ui) {
        let Some(id) = self.scope else {
            return;
        };
        let mut buf = std::mem::take(&mut self.scope_buf);
        let written = self.context.output(&mut buf);
        if written != self.scope_seen {
            self.scope_seen = written;
            let shown = scope::triggered(&buf, scope::SHOWN_FRAMES);
            let peak = scope::peak_db(&buf);
            ui.with_widget::<ScopeView, _>(id, |w, ctx| w.set(ctx, shown, peak));
            if let (Some(sid), Some(rate)) = (self.spectrum, self.context.sample_rate()) {
                let levels = spectrum::bands(&buf, rate);
                ui.with_widget::<SpectrumView, _>(sid, |w, ctx| w.set(ctx, levels));
            }
        }
        self.scope_buf = buf;
    }
}

/// The other operators' traces with their colours, the chosen one's colour, its stage line, and
/// its four stage times in seconds.
pub(super) type EnvelopeContext = (Vec<(Vec<i32>, bool)>, bool, String, [f64; 4]);

/// Which envelope stage an operator parameter is, and whether it is the stage's level (else its
/// rate); `None` for anything but the eight envelope parameters.
pub(super) fn eg_stage(what: usize) -> Option<(usize, bool)> {
    (p::EG..p::EG + 8)
        .contains(&what)
        .then(|| ((what - p::EG) / 2, (what - p::EG) % 2 == 1))
}

/// A time as a person reads it: milliseconds under a second, seconds above.
pub(super) fn time_text(seconds: f64) -> String {
    if seconds < 1.0 {
        format!("{:.0} ms", seconds * 1000.0)
    } else {
        format!("{seconds:.2} s")
    }
}

/// A 0..99 level in decibels below full, by the taper the level dial and the envelope share.
pub(super) fn level_text(level: i32) -> String {
    if level <= 0 {
        return "-inf dB".into();
    }
    let att = crate::fm::envelope::attenuation_for_level(level);
    let db = -f64::from(att) / f64::from(crate::fm::core::LOG_ONE) * 20.0 * 2f64.log10();
    // No minus sign on a level that is full.
    format!("{:.1} dB", if db > -0.05 { 0.0 } else { db })
}

/// The matrix's destination a parameter's knob stands for, if it has one: the knob a source can be
/// dropped on, and that wears a ring.
pub(super) fn destination_of(index: usize) -> Option<usize> {
    for n in 0..NUM_OPERATORS {
        if index == p::op(n, p::LEVEL) {
            return Some(modn::DST_LEVEL1 + n);
        }
        if index == p::op(n, p::COARSE) {
            return Some(modn::DST_RATIO1 + n);
        }
    }
    let fx = |k: usize| Some(modn::DST_FX1 + k);
    match index {
        p::TRANSPOSE => Some(modn::DST_PITCH),
        p::FEEDBACK => Some(modn::DST_FEEDBACK),
        p::OUTPUT => Some(modn::DST_AMP),
        p::FLT_CUT => Some(modn::DST_CUTOFF),
        p::FLT_RES => Some(modn::DST_RESONANCE),
        p::LFO1_RATE => Some(modn::DST_LFO1_RATE),
        p::LFO2_RATE => Some(modn::DST_LFO2_RATE),
        p::EG_ATTACK | p::EG_RELEASE => Some(modn::DST_ENV_TIME),
        p::CHORUS_MIX => fx(modn::FX_CHORUS),
        p::DELAY_MIX => fx(modn::FX_DELAY),
        p::REVERB_MIX => fx(modn::FX_REVERB),
        p::DRV_DRIVE => fx(modn::FX_DRIVE),
        p::FLG_MIX => fx(modn::FX_FLANGER),
        p::PHS_MIX => fx(modn::FX_PHASER),
        p::TRM_DEPTH => fx(modn::FX_TREMOLO),
        p::SEND_LEVEL => fx(modn::FX_SEND),
        _ => None,
    }
}

/// Where a value sits along its knob's travel, 0..1, the parameter's skew applied as the knob does.
pub(super) fn travel_of(index: usize, value: f64) -> f32 {
    let spec = &PARAMS[index];
    let span = (spec.max - spec.min).max(f64::EPSILON);
    let linear = ((value - spec.min) / span).clamp(0.0, 1.0);
    match spec.skew_centre {
        Some(c) => {
            let skew = 0.5f64.ln() / ((c - spec.min) / span).ln();
            linear.powf(skew) as f32
        }
        None => linear as f32,
    }
}

impl FmSixApp {
    /// The rings on the knobs the matrix moves, on the page in view, and the line saying what moves
    /// the control last taken hold of.
    pub(super) fn refresh_rings(&mut self, ui: &mut Ui) {
        let Some(zone_id) = self.zone else {
            return;
        };
        let Some(zone) = ui.rect(zone_id) else {
            return;
        };
        let values = self.values();
        let matrix = Matrix::read(&values);
        let op = self.selected_op;
        let mut rings = Vec::new();
        for slot in &self.slots {
            if slot.tab != Some(self.tab) || ui.widget::<Knob>(slot.id).is_none() {
                continue;
            }
            let hidden = ui
                .style(slot.id)
                .is_some_and(|s| s.display == Display::None);
            let index = slot.target.index(op);
            let (Some(dest), Some(rect), false) = (destination_of(index), ui.rect(slot.id), hidden)
            else {
                continue;
            };
            let routes: Vec<_> = matrix
                .routes()
                .iter()
                .filter(|r| r.dst as usize == dest)
                .collect();
            let Some(first) = routes.first() else {
                continue;
            };
            let depth: f32 = routes.iter().map(|r| r.amount).sum();
            let centre = dial_centre(rect);
            rings.push(Ring {
                centre: zonus_ui::Point::new(centre.x - zone.x, centre.y - zone.y),
                at: travel_of(index, values[index]),
                depth: depth.clamp(-1.0, 1.0),
                bipolar: matches!(
                    first.src as usize,
                    modn::SRC_LFO1 | modn::SRC_LFO2 | modn::SRC_KEY | modn::SRC_RANDOM
                ),
                colour: source_colour(first.src as usize),
            });
        }
        ui.with_widget::<ModZone, _>(zone_id, |z, ctx| z.set_rings(ctx, rings));
        if let Some(info) = self.info {
            let text = match self.touched.map(|i| (i, destination_of(i))) {
                Some((i, Some(dest))) => {
                    let said: Vec<String> = matrix
                        .routes()
                        .iter()
                        .filter(|r| r.dst as usize == dest)
                        .map(|r| {
                            let via = if r.via == 0 {
                                String::new()
                            } else {
                                format!(" via {}", p::MOD_SOURCES[r.via as usize])
                            };
                            format!(
                                "{}{} {:+.0}%",
                                p::MOD_SOURCES[r.src as usize],
                                via,
                                r.amount * 100.0
                            )
                        })
                        .collect();
                    if said.is_empty() {
                        format!("{}: nothing modulates it", PARAMS[i].name)
                    } else {
                        format!("{}: {}", PARAMS[i].name, said.join(", "))
                    }
                }
                Some((i, None)) => format!("{}: not a modulation destination", PARAMS[i].name),
                None => "Take hold of a knob to see what modulates it".into(),
            };
            ui.with_widget::<Label, _>(info, |l, ctx| l.set_text(ctx, text));
        }
    }
}

/// The parameter behind cell `cell` of the custom grid.
pub(super) fn grid_param(cell: usize) -> usize {
    let (to, c) = (cell / (NUM_OPERATORS + 1), cell % (NUM_OPERATORS + 1));
    if c == NUM_OPERATORS {
        p::CUSTOM_OUT1 + to
    } else {
        p::CUSTOM1 + to * NUM_OPERATORS + c
    }
}
