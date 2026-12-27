//! Building FM Six's window, the tabs' pages: the operator, modulation, filter, effects, play,
//! matrix, arpeggiator and morph pages. The frame around them is `build.rs`.

use super::build::fx_controls;
use super::*;

impl FmSixApp {
    pub(super) fn build_operator_tab(&mut self, ui: &mut Ui, page: WidgetId) {
        // The tone (level, frequency, wave), the envelope with every operator's attack and release
        // beside it, then key scaling with its graph and the operator's copy and paste. The ratio
        // knobs and the fixed frequency share the frequency's place: the mode shows one or the other.
        let rows: [&[usize]; 3] = [
            &[0, 1, 2, 3, 18, 17, 12, 13],
            &[4, 5, 6, 7, 8, 9, 10, 11],
            &[14, 15, 16],
        ];
        for (r, which) in rows.iter().enumerate() {
            let Some(row_id) = self.knob_row(ui, page) else {
                continue;
            };
            for k in *which {
                let (o, caption) = OPERATOR_KNOBS[*k];
                let id = self.add_knob(ui, row_id, Target::Operator(o), caption);
                match (*k, id) {
                    (1..=3, Some(id)) => self.ratio_only.push(id),
                    (18, Some(id)) => self.fixed_only.push(id),
                    _ => {}
                }
            }
            if r == 0 {
                // One wave of twelve, drawn; it writes the first round's wave or the extended one.
                let wave = waves::effective(&self.values(), self.selected_op);
                self.wave_picker =
                    ui.add_child_styled(row_id, WavePicker::new(wave), sized(320.0, 92.0));
                self.add_choice(
                    ui,
                    row_id,
                    Target::Operator(OpParam::Group(p::OP1_FIXED)),
                    "FREQUENCY",
                    &p::OP_FREQ_MODES,
                    110.0,
                );
            }
            if r == 1 {
                // A gap, then the two that act on all six operators at once.
                ui.add_child_styled(row_id, Container::new(), sized(18.0, 1.0));
                self.add_knob(ui, row_id, Target::Fixed(p::EG_ATTACK), "ALL ATK");
                self.add_knob(ui, row_id, Target::Fixed(p::EG_RELEASE), "ALL REL");
                ui.add_child_styled(row_id, Container::new(), sized(18.0, 1.0));
                self.add_knob(
                    ui,
                    row_id,
                    Target::Operator(OpParam::Group(p::OP1_PAN)),
                    "PAN",
                );
                self.add_knob(
                    ui,
                    row_id,
                    Target::Operator(OpParam::Group(p::OP1_FB)),
                    "OWN FB",
                );
            }
            if r == 2 {
                self.add_choice(
                    ui,
                    row_id,
                    Target::Operator(OpParam::Legacy(p::LEFT_CURVE)),
                    "LEFT CURVE",
                    &p::CURVES,
                    150.0,
                );
                self.add_choice(
                    ui,
                    row_id,
                    Target::Operator(OpParam::Legacy(p::RIGHT_CURVE)),
                    "RIGHT CURVE",
                    &p::CURVES,
                    150.0,
                );
                ui.add_child_styled(row_id, Container::new(), sized(8.0, 1.0));
                self.key_curve = self.curve(ui, row_id, "Key scaling");
                ui.add_child_styled(row_id, Container::new(), sized(8.0, 1.0));
                if let Some(c) = ui.add_child_styled(row_id, Container::new(), column(4.0)) {
                    self.button(
                        ui,
                        c,
                        "Copy",
                        Tool::Copy,
                        "Copy the chosen operator's settings",
                        60.0,
                    );
                    self.button(
                        ui,
                        c,
                        "Paste",
                        Tool::Paste,
                        "Paste them onto the chosen operator",
                        60.0,
                    );
                }
            }
        }
    }

    pub(super) fn lfo_row(&mut self, ui: &mut Ui, page: WidgetId, n: usize) {
        let off = n * (p::LFO2_WAVE - p::LFO1_WAVE);
        let Some(r) = self.knob_row(ui, page) else {
            return;
        };
        let (wave, key) = if n == 0 {
            ("LFO 1 WAVE", "RESTART")
        } else {
            ("LFO 2 WAVE", "RESTART")
        };
        self.add_choice(
            ui,
            r,
            Target::Fixed(p::LFO1_WAVE + off),
            wave,
            &p::LFO_WAVES,
            230.0,
        );
        self.add_choice(
            ui,
            r,
            Target::Fixed(p::LFO1_KEY + off),
            key,
            &p::LFO_RETRIGGER,
            100.0,
        );
        for (first, caption) in [
            (p::LFO1_RATE, "RATE"),
            (p::LFO1_FADE, "FADE IN"),
            (p::LFO1_PITCH, "PITCH"),
            (p::LFO1_AMP, "LEVEL"),
            (p::LFO1_CUT, "CUTOFF"),
            (p::LFO1_BRIGHT, "BRIGHT"),
        ] {
            self.add_knob(ui, r, Target::Fixed(first + off), caption);
        }
    }

    /// The note values an LFO or the delay can be locked to, one choice under its row.
    pub(super) fn sync_row(
        &mut self,
        ui: &mut Ui,
        page: WidgetId,
        index: usize,
        caption: &'static str,
    ) {
        if let Some(r) = self.knob_row(ui, page) {
            self.add_choice(ui, r, Target::Fixed(index), caption, &p::SYNC_MODES, 620.0);
        }
    }

    pub(super) fn build_modulation_tab(&mut self, ui: &mut Ui, page: WidgetId) {
        self.lfo_row(ui, page, 0);
        self.sync_row(
            ui,
            page,
            p::LFO1_SYNC,
            "LFO 1 SYNC (a note value replaces RATE)",
        );
        self.lfo_row(ui, page, 1);
        self.sync_row(
            ui,
            page,
            p::LFO2_SYNC,
            "LFO 2 SYNC (a note value replaces RATE)",
        );
        if let Some(r) = self.knob_row(ui, page) {
            for (i, caption) in [
                (p::WHEEL_VIBRATO, "WHEEL VIB"),
                (p::AFTER_VIBRATO, "PRES VIB"),
                (p::WHEEL_BRIGHT, "WHL BRT"),
                (p::AFTER_BRIGHT, "PRS BRT"),
            ] {
                self.add_knob(ui, r, Target::Fixed(i), caption);
            }
            // The pitch envelope: four rates and levels, 50 the note's own pitch.
            ui.add_child_styled(r, Container::new(), sized(18.0, 1.0));
            for (n, caption) in [
                "PITCH R1", "PITCH L1", "PITCH R2", "PITCH L2", "PITCH R3", "PITCH L3", "PITCH R4",
                "PITCH L4",
            ]
            .iter()
            .enumerate()
            {
                self.add_knob(ui, r, Target::Fixed(p::PITCH_EG + n), caption);
            }
        }
    }

    pub(super) fn build_filter_tab(&mut self, ui: &mut Ui, page: WidgetId) {
        if let Some(r) = self.knob_row(ui, page) {
            self.add_choice(
                ui,
                r,
                Target::Fixed(p::FLT_MODE),
                "FILTER",
                &p::FILTER_MODES,
                230.0,
            );
            for (i, c) in [
                (p::FLT_CUT, "CUTOFF"),
                (p::FLT_RES, "RESO"),
                (p::FLT_KEY, "KEY TRK"),
                (p::FLT_ENV, "ENV AMT"),
                (p::FLT_VEL, "VELOCITY"),
                (p::FLT_WHEEL, "WHEEL"),
            ] {
                self.add_knob(ui, r, Target::Fixed(i), c);
            }
        }
        if let Some(r) = self.knob_row(ui, page) {
            for (i, c) in [
                (p::FLT_ATK, "ATTACK"),
                (p::FLT_DEC, "DECAY"),
                (p::FLT_SUS, "SUSTAIN"),
                (p::FLT_REL, "RELEASE"),
            ] {
                self.add_knob(ui, r, Target::Fixed(i), c);
            }
        }
    }

    /// The effects: the chain on the left (drag a row to move a module, click its badge to put it on
    /// the bus), the chosen module's controls on the right, the send bus under them.
    pub(super) fn build_effects_tab(&mut self, ui: &mut Ui, page: WidgetId) {
        let Some(r) = ui.add_child_styled(
            page,
            Container::new(),
            Style {
                align_items: AlignItems::FLEX_START,
                ..row(10.0)
            },
        ) else {
            return;
        };
        let rows = self.chain_rows(&self.values());
        self.chain = ui.add_child_styled(
            r,
            ChainView::new(rows, self.fx_selected),
            sized(220.0, crate::fm::chain::ROW_H * p::FX_MODULES as f32),
        );
        let Some(right) = ui.add_child_styled(r, Container::new(), column(4.0)) else {
            return;
        };
        for m in 0..p::FX_MODULES {
            let style = Style {
                display: if m == self.fx_selected {
                    Display::Flex
                } else {
                    Display::None
                },
                ..column(2.0)
            };
            let Some(module_page) = ui.add_child_styled(right, Container::new(), style) else {
                continue;
            };
            self.fx_pages.push(module_page);
            let (knobs, choices) = fx_controls(m);
            for half in knobs.chunks(7) {
                if let Some(kr) = self.knob_row(ui, module_page) {
                    for (i, caption) in half {
                        self.add_knob(ui, kr, Target::Fixed(*i), caption);
                    }
                }
            }
            if !choices.is_empty()
                && let Some(cr) = ui.add_child_styled(module_page, Container::new(), row(8.0))
            {
                for (i, labels) in choices {
                    ui.add_child_styled(cr, Label::new(PARAMS[*i].name), sized(150.0, 20.0));
                    self.add_combo(ui, cr, Target::Fixed(*i), labels, 110.0);
                }
            }
        }
        if let Some(bus) = self.knob_row(ui, right) {
            for (i, caption) in [
                (p::SEND_LEVEL, "SEND"),
                (p::SEND_RETURN, "RETURN"),
                (p::SEND_LOWCUT, "LOW CUT"),
                (p::SEND_DUCK, "DUCK"),
            ] {
                self.add_knob(ui, bus, Target::Fixed(i), caption);
            }
            if let Some(c) = ui.add_child_styled(bus, Container::new(), column(4.0)) {
                ui.add_child_styled(c, Label::new("SEND BUS TAP"), sized(110.0, 20.0));
                self.add_combo(ui, c, Target::Fixed(p::SEND_TAP), &p::SEND_TAPS, 90.0);
            }
        }
    }

    pub(super) fn build_play_tab(&mut self, ui: &mut Ui, page: WidgetId) {
        if let Some(r) = self.knob_row(ui, page) {
            for (i, c) in [
                (p::ALGO, "ALGO"),
                (p::FEEDBACK, "FEEDBACK"),
                (p::OUTPUT, "OUTPUT"),
                (p::PORTA, "GLIDE"),
                (p::TRANSPOSE, "TRANSP"),
                (p::BEND_RANGE, "BEND"),
            ] {
                self.add_knob(ui, r, Target::Fixed(i), c);
            }
            self.add_choice(
                ui,
                r,
                Target::Fixed(p::MODE),
                "VOICE MODE",
                &p::MODES,
                170.0,
            );
        }
        if let Some(r) = self.knob_row(ui, page) {
            self.add_choice(
                ui,
                r,
                Target::Fixed(p::VOICES),
                "VOICES",
                &["8", "16", "32"],
                130.0,
            );
            self.add_choice(
                ui,
                r,
                Target::Fixed(p::VEL_CURVE),
                "VELOCITY CURVE",
                &p::VEL_CURVES,
                190.0,
            );
            self.velocity_curve = self.curve(ui, r, "Velocity");
        }
        if let Some(r) = self.knob_row(ui, page) {
            self.add_choice(
                ui,
                r,
                Target::Fixed(p::QUALITY),
                "QUALITY",
                &p::QUALITIES,
                260.0,
            );
            self.add_choice(
                ui,
                r,
                Target::Fixed(p::CHARACTER),
                "CHARACTER",
                &p::CHARACTERS,
                170.0,
            );
            self.add_knob(ui, r, Target::Fixed(p::TONE), "TONE");
            for (i, c) in [
                (p::UNISON, "UNISON"),
                (p::UNISON_DETUNE, "DETUNE"),
                (p::UNISON_SPREAD, "SPREAD"),
            ] {
                self.add_knob(ui, r, Target::Fixed(i), c);
            }
        }
    }

    /// A small knob with its value under it and no caption (a column heading or the row names it),
    /// for the dense pages.
    pub(super) fn add_compact_knob(
        &mut self,
        ui: &mut Ui,
        parent: WidgetId,
        index: usize,
        format: Option<fn(f64) -> String>,
    ) -> Option<WidgetId> {
        let spec = PARAMS[index];
        let mut range = ValueRange::new(spec.min, spec.max, spec.default);
        if let Some(mid) = spec.skew_centre {
            range = range.with_mid(mid);
        }
        let mut knob = Knob::compact(range, self.context.value(index))
            .with_read_out()
            .with_format(format.unwrap_or(crate::knob_panel::format_for(&spec)))
            .with_tooltip(spec.name)
            .with_label(spec.name);
        if spec.min < 0.0 {
            knob = knob.bipolar();
        }
        let id = ui.add_child_styled(parent, knob, sized(56.0, 46.0))?;
        self.roles.insert(id, Role::Knob);
        self.slots.push(Slot {
            id,
            target: Target::Fixed(index),
            shown: self.context.value(index),
            tab: self.building_tab,
        });
        Some(id)
    }

    /// The modulation envelopes as two rows of small knobs under one heading, then the twelve
    /// routes of the matrix in two columns: source, via, destination and amount each.
    pub(super) fn build_matrix_tab(&mut self, ui: &mut Ui, page: WidgetId) {
        if let Some(h) = ui.add_child_styled(page, Container::new(), row(0.0)) {
            for (text, w) in [
                ("", 64.0),
                ("ATTACK", 60.0),
                ("DECAY", 60.0),
                ("SUSTAIN", 60.0),
                ("RELEASE", 60.0),
                ("CURVE", 60.0),
                ("LOOP", 120.0),
            ] {
                ui.add_child_styled(h, Label::new(text), sized(w, 16.0));
            }
        }
        for n in 0..2 {
            let Some(r) = ui.add_child_styled(page, Container::new(), row(4.0)) else {
                continue;
            };
            ui.add_child_styled(
                r,
                Label::new(if n == 0 { "ENV 1" } else { "ENV 2" }),
                sized(60.0, 20.0),
            );
            let first = p::MENV1 + n * p::MENV_STRIDE;
            for k in 0..5 {
                self.add_compact_knob(ui, r, first + k, None);
            }
            self.add_choice(
                ui,
                r,
                Target::Fixed(first + p::MENV_LOOP),
                "",
                &p::MENV_LOOPS,
                110.0,
            );
        }
        if let Some(h) = ui.add_child_styled(page, Container::new(), row(16.0)) {
            for _ in 0..2 {
                if let Some(c) = ui.add_child_styled(h, Container::new(), row(4.0)) {
                    for (text, w) in [
                        ("#", 16.0),
                        ("SOURCE", 104.0),
                        ("VIA", 96.0),
                        ("DESTINATION", 112.0),
                        ("AMOUNT", 56.0),
                    ] {
                        ui.add_child_styled(c, Label::new(text), sized(w, 16.0));
                    }
                }
            }
        }
        let Some(grid) = ui.add_child_styled(
            page,
            Container::new(),
            Style {
                align_items: AlignItems::FLEX_START,
                ..row(16.0)
            },
        ) else {
            return;
        };
        for half in 0..2 {
            let Some(col) = ui.add_child_styled(grid, Container::new(), column(2.0)) else {
                continue;
            };
            for n in half * 6..half * 6 + 6 {
                let Some(r) = ui.add_child_styled(col, Container::new(), row(4.0)) else {
                    continue;
                };
                ui.add_child_styled(r, Label::new(format!("{}", n + 1)), sized(16.0, 20.0));
                let first = p::MM1 + n * p::MM_STRIDE;
                self.add_combo(
                    ui,
                    r,
                    Target::Fixed(first + p::MM_SRC),
                    &p::MOD_SOURCES,
                    104.0,
                );
                self.add_combo(
                    ui,
                    r,
                    Target::Fixed(first + p::MM_VIA),
                    &p::MOD_SOURCES,
                    96.0,
                );
                self.add_combo(
                    ui,
                    r,
                    Target::Fixed(first + p::MM_DST),
                    &p::MOD_DESTS,
                    112.0,
                );
                let index = first + p::MM_AMT;
                let amount = NumberEntry::new(self.context.value(index), -1.0, 1.0)
                    .with_format(|v| format!("{:+.0}%", v * 100.0))
                    .with_parse(|t| {
                        t.trim()
                            .trim_end_matches('%')
                            .trim()
                            .parse::<f64>()
                            .ok()
                            .map(|v| v / 100.0)
                    })
                    .with_drag_step(0.005)
                    .with_label(PARAMS[index].name);
                if let Some(id) = ui.add_child_styled(r, amount, sized(56.0, 24.0)) {
                    self.roles.insert(id, Role::Number);
                    self.slots.push(Slot {
                        id,
                        target: Target::Fixed(index),
                        shown: self.context.value(index),
                        tab: self.building_tab,
                    });
                }
            }
        }
    }

    /// The arpeggiator: its lists, its small knobs under a heading, and the step lane.
    pub(super) fn build_arp_tab(&mut self, ui: &mut Ui, page: WidgetId) {
        if let Some(r) = ui.add_child_styled(page, Container::new(), row(6.0)) {
            for (i, labels, caption) in [
                (p::ARP_ON, &p::OFF_ON[..], "ARPEGGIATOR"),
                (p::ARP_STYLE, &zonus_arp::pattern::STYLES[..], "STYLE"),
                (p::ARP_DIV, &p::ARP_DIVISIONS[..], "RATE"),
                (p::ARP_DMOD, &p::ARP_MODIFIERS[..], "FEEL"),
                (p::ARP_HOLD, &p::OFF_ON[..], "HOLD"),
                (p::ARP_RETRIG, &p::ARP_RETRIGGERS[..], "RESTART"),
                (p::ARP_TRANS_MODE, &p::ARP_TRANSPOSES[..], "TRANSPOSE"),
                (p::ARP_ROOT, &p::ARP_ROOTS[..], "ROOT"),
            ] {
                if let Some(c) = ui.add_child_styled(r, Container::new(), column(2.0)) {
                    ui.add_child_styled(c, Label::new(caption), sized(100.0, 16.0));
                    let w = if i == p::ARP_STYLE { 130.0 } else { 100.0 };
                    self.add_combo(ui, c, Target::Fixed(i), labels, w);
                }
            }
        }
        let knobs = [
            (p::ARP_OCT, "OCT"),
            (p::ARP_OFFSET, "OFFSET"),
            (p::ARP_GATE, "GATE"),
            (p::ARP_SWING, "SWING"),
            (p::ARP_REPEATS, "REPEAT"),
            (p::ARP_RETRIG_BEATS, "EVERY"),
            (p::ARP_TRANS_DIST, "DIST"),
            (p::ARP_TRANS_STEPS, "STEPS"),
            (p::ARP_VEL_DECAY, "FADE"),
            (p::ARP_VEL_TARGET, "FADE TO"),
            (p::ARP_LANE, "LANE"),
        ];
        if let Some(h) = ui.add_child_styled(page, Container::new(), row(4.0)) {
            for (_, caption) in knobs {
                ui.add_child_styled(h, Label::new(caption), sized(56.0, 16.0));
            }
        }
        if let Some(r) = ui.add_child_styled(page, Container::new(), row(4.0)) {
            for (i, _) in knobs {
                self.add_compact_knob(ui, r, i, None);
            }
        }
        let cells = self.lane_cells(&self.values());
        let length = self.context.value(p::ARP_LANE).round().max(0.0) as usize;
        self.lane = ui.add_child_styled(page, LaneView::new(cells, length), sized(832.0, 110.0));
    }

    /// The morph's pad and the corners to store, then the algorithm's mode, MPE and the tuning.
    pub(super) fn build_morph_tab(&mut self, ui: &mut Ui, page: WidgetId) {
        if let Some(r) = ui.add_child_styled(page, Container::new(), row(12.0)) {
            let values = self.values();
            self.morph_pad = ui.add_child_styled(
                r,
                MorphPad::new(values[p::MORPH_X] as f32, values[p::MORPH_Y] as f32),
                sized(220.0, 180.0),
            );
            if let Some(id) = self.morph_pad {
                self.roles.insert(id, Role::Morph);
            }
            if let Some(c) = ui.add_child_styled(r, Container::new(), column(6.0)) {
                ui.add_child_styled(
                    c,
                    Label::new("A is the patch. Store the sound as it is into a corner:"),
                    sized(420.0, 20.0),
                );
                if let Some(b) = ui.add_child_styled(c, Container::new(), row(6.0)) {
                    for (n, label) in ["Store B", "Store C", "Store D"].iter().enumerate() {
                        self.button(
                            ui,
                            b,
                            label,
                            Tool::StoreCorner(n),
                            "Take the operators' levels and ratios, the feedback, the filter and the effects' mixes as they are now",
                            90.0,
                        );
                    }
                }
                if let Some(k) = self.knob_row(ui, c) {
                    self.add_knob(ui, k, Target::Fixed(p::MORPH_X), "MORPH X");
                    self.add_knob(ui, k, Target::Fixed(p::MORPH_Y), "MORPH Y");
                }
            }
        }
        if let Some(r) = self.knob_row(ui, page) {
            self.add_choice(
                ui,
                r,
                Target::Fixed(p::ALGO_MODE),
                "ALGORITHM",
                &p::ALGO_MODES,
                170.0,
            );
            self.add_choice(ui, r, Target::Fixed(p::MPE), "MPE", &p::OFF_ON, 120.0);
            self.add_knob(ui, r, Target::Fixed(p::MPE_BEND), "MPE BEND");
            self.add_choice(
                ui,
                r,
                Target::Fixed(p::TUNING),
                "TUNING",
                &p::TUNINGS,
                170.0,
            );
        }
    }
}
