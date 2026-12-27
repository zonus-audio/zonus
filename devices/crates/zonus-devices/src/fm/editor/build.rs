//! Building FM Six's window: the header, the pictures, the operator cards, the tabs and their knobs,
//! the macros.

use super::*;

impl FmSixApp {
    pub(super) fn add_knob(
        &mut self,
        ui: &mut Ui,
        parent: WidgetId,
        target: Target,
        caption: &str,
    ) -> Option<WidgetId> {
        let index = target.index(self.selected_op);
        let mut knob = knob_for(&self.context, index, caption);
        if let Target::Operator(o) = target
            && let Some(format) = Self::operator_format(o)
        {
            knob = knob.with_format(format);
        }
        if let Target::Fixed(i) = target
            && (p::MACRO1..p::MACRO1 + p::MACROS).contains(&i)
        {
            knob = knob.with_format(|v| format!("{:.0}%", v * 100.0));
        }
        let id = ui.add_child(parent, knob)?;
        self.roles.insert(id, Role::Knob);
        self.slots.push(Slot {
            id,
            target,
            shown: self.context.value(index),
            tab: self.building_tab,
        });
        Some(id)
    }

    /// The read-out of an operator's knob in the units it is heard in: a level in decibels, the
    /// coarse ratio as a multiple, the fine step as a percentage, the detune in cents. The DX number
    /// is what typing a value takes.
    fn operator_format(o: OpParam) -> Option<fn(f64) -> String> {
        let OpParam::Legacy(what) = o else {
            return None;
        };
        let is_level = what == p::LEVEL || eg_stage(what).is_some_and(|(_, level)| level);
        if is_level {
            return Some(|v| level_text(v.round() as i32));
        }
        match what {
            p::COARSE => Some(|v| {
                let c = v.round() as i32;
                if c == 0 {
                    "x0.5".into()
                } else {
                    format!("x{c}")
                }
            }),
            p::FINE => Some(|v| format!("+{:.0}%", v.round())),
            p::DETUNE => Some(|v| format!("{:+.0} ct", (v.round() - 7.0) * 2.7)),
            _ => None,
        }
    }

    pub(super) fn add_choice(
        &mut self,
        ui: &mut Ui,
        parent: WidgetId,
        target: Target,
        caption: &'static str,
        labels: &'static [&'static str],
        width: f32,
    ) {
        let index = target.index(self.selected_op);
        let seg = Segments::new(
            caption,
            labels,
            self.context.value(index).round().max(0.0) as usize,
        );
        if let Some(id) = ui.add_child_styled(parent, seg, sized(width, 52.0)) {
            self.roles.insert(id, Role::Choice);
            self.slots.push(Slot {
                id,
                target,
                shown: self.context.value(index),
                tab: self.building_tab,
            });
        }
    }

    /// A list to choose from (a modulation source or destination), as a parameter's choice.
    pub(super) fn add_combo(
        &mut self,
        ui: &mut Ui,
        parent: WidgetId,
        target: Target,
        labels: &[&str],
        width: f32,
    ) -> Option<WidgetId> {
        let index = target.index(self.selected_op);
        let value = self.context.value(index);
        let combo = Combo::new(labels, value.round().max(0.0) as usize)
            .with_tooltip(PARAMS[index].name)
            .with_label(PARAMS[index].name);
        let id = ui.add_child_styled(parent, combo, sized(width, 24.0))?;
        self.roles.insert(id, Role::Combo);
        self.slots.push(Slot {
            id,
            target,
            shown: value,
            tab: self.building_tab,
        });
        Some(id)
    }

    pub(super) fn button(
        &mut self,
        ui: &mut Ui,
        parent: WidgetId,
        label: &str,
        tool: Tool,
        tip: &str,
        width: f32,
    ) -> Option<WidgetId> {
        let id = ui.add_child_styled(
            parent,
            Button::new(label).with_tooltip(tip),
            sized(width, 28.0),
        )?;
        self.roles.insert(id, Role::Button(tool));
        Some(id)
    }

    pub(super) fn knob_row(&mut self, ui: &mut Ui, parent: WidgetId) -> Option<WidgetId> {
        ui.add_child_styled(
            parent,
            Container::new(),
            Style {
                align_items: AlignItems::FLEX_START,
                ..row(2.0)
            },
        )
    }

    pub(super) fn build_pictures(&mut self, ui: &mut Ui, parent: WidgetId) {
        let values = self.values();
        let Some(top) = ui.add_child_styled(
            parent,
            Container::new(),
            Style {
                size: TaffySize {
                    width: percent(1.0),
                    height: length(190.0),
                },
                ..row(MARGIN)
            },
        ) else {
            return;
        };
        let algo = AlgorithmView::new(
            values[p::ALGO].round() as i32,
            self.selected_op,
            Self::audible(&values),
        );
        self.diagram = ui.add_child_styled(
            top,
            algo,
            Style {
                size: TaffySize {
                    width: Dimension::auto(),
                    height: percent(1.0),
                },
                ..grow()
            },
        );
        // The custom algorithm's grid, in the diagram's place while it is chosen.
        self.algo_grid = ui.add_child_styled(
            top,
            AlgoGrid::new(Self::grid_cells(&values)),
            Style {
                display: Display::None,
                size: TaffySize {
                    width: Dimension::auto(),
                    height: percent(1.0),
                },
                ..grow()
            },
        );
        if let Some(id) = self.algo_grid {
            self.roles.insert(id, Role::Grid);
        }
        let (trace, title, handles) = self.trace(&values);
        let env = EnvelopeView::new(trace, title, RELEASE_AT as f32);
        self.envelope = ui.add_child_styled(
            top,
            env,
            Style {
                size: TaffySize {
                    width: Dimension::auto(),
                    height: percent(1.0),
                },
                ..grow()
            },
        );
        if let Some(id) = self.envelope {
            ui.with_widget::<EnvelopeView, _>(id, |w, ctx| {
                w.set(ctx, Vec::new(), String::new(), handles.clone())
            });
        }
        // The output as a wave and as its partials, one over the other.
        let Some(out) = ui.add_child_styled(
            top,
            Container::new(),
            Style {
                size: TaffySize {
                    width: Dimension::auto(),
                    height: percent(1.0),
                },
                ..column(4.0)
            }
            .grown(),
        ) else {
            return;
        };
        self.scope = ui.add_child_styled(out, ScopeView::default(), grow());
        self.spectrum = ui.add_child_styled(out, SpectrumView::default(), grow());
    }

    /// The head of the window: the browser's fold, previous and next, the sound's name, the preset
    /// tools, and what the last of them did.
    pub(super) fn build_header(&mut self, ui: &mut Ui, parent: WidgetId) {
        let Some(bar) = ui.add_child_styled(
            parent,
            Container::new(),
            Style {
                size: TaffySize {
                    width: percent(1.0),
                    height: length(HEADER_H),
                },
                ..row(6.0)
            },
        ) else {
            return;
        };
        if let Some(id) = ui.add_child_styled(
            bar,
            Button::new("Presets")
                .latching(true)
                .with_tooltip("Show or hide the preset browser"),
            sized(76.0, 28.0),
        ) {
            self.roles.insert(id, Role::Button(Tool::Browser));
        }
        self.button(ui, bar, "<", Tool::Previous, "The previous preset", 32.0);
        self.button(ui, bar, ">", Tool::Next, "The next preset", 32.0);
        self.title = ui.add_child_styled(bar, PresetTitle::new(), sized(380.0, 28.0));
        self.button(
            ui,
            bar,
            "Star",
            Tool::Favourite,
            "Mark or unmark as a favourite",
            50.0,
        );
        self.button(
            ui,
            bar,
            "A/B",
            Tool::Compare,
            "Switch between two sounds to compare them",
            46.0,
        );
        self.button(
            ui,
            bar,
            "Init",
            Tool::Init,
            "Every parameter at its default",
            46.0,
        );
        self.button(
            ui,
            bar,
            "Rnd",
            Tool::Randomise,
            "A new sound near this one: the FORCE knob says how far",
            46.0,
        );
        self.status = ui.add_child_styled(bar, Label::new(""), grow());
    }

    /// All six operators side by side, the chosen one outlined.
    pub(super) fn build_cards(&mut self, ui: &mut Ui, parent: WidgetId) {
        let values = self.values();
        let cards = OperatorCards::new(self.card_infos(&values), self.selected_op);
        self.cards = ui.add_child_styled(
            parent,
            cards,
            Style {
                size: TaffySize {
                    width: percent(1.0),
                    height: length(84.0),
                },
                flex_shrink: 0.0,
                ..Style::DEFAULT
            },
        );
    }

    /// A small graph beside a tab's knobs.
    pub(super) fn curve(&mut self, ui: &mut Ui, parent: WidgetId, title: &str) -> Option<WidgetId> {
        ui.add_child_styled(
            parent,
            CurveView::new(title, Vec::new(), None),
            sized(200.0, 72.0),
        )
    }

    pub(super) fn build_tabs(&mut self, ui: &mut Ui, parent: WidgetId) {
        let tabs = Tabs::new(&TABS, 0);
        if let Some(id) = ui.add_child_styled(parent, tabs, sized(620.0, 30.0)) {
            self.roles.insert(id, Role::Tabs);
        }
        // The pages sit in the zone a modulation source is dropped on.
        self.zone = ui.add_child_styled(
            parent,
            ModZone::default(),
            Style {
                flex_grow: 1.0,
                ..column(0.0)
            },
        );
        let Some(zone) = self.zone else {
            return;
        };
        for t in 0..TABS.len() {
            let style = Style {
                display: if t == 0 { Display::Flex } else { Display::None },
                ..column(4.0)
            };
            let Some(page) = ui.add_child_styled(zone, Container::new(), style) else {
                continue;
            };
            self.tab_boxes.push(page);
            self.building_tab = Some(t);
            match t {
                0 => self.build_operator_tab(ui, page),
                1 => self.build_modulation_tab(ui, page),
                2 => self.build_filter_tab(ui, page),
                3 => self.build_effects_tab(ui, page),
                4 => self.build_play_tab(ui, page),
                5 => self.build_matrix_tab(ui, page),
                6 => self.build_arp_tab(ui, page),
                _ => self.build_morph_tab(ui, page),
            }
        }
        self.building_tab = None;
    }

    /// The performance strip under the pages: the four macros, the sources to drag onto a knob, the
    /// randomiser's force, and what modulates the control last taken hold of.
    pub(super) fn build_perform(&mut self, ui: &mut Ui, parent: WidgetId) {
        let Some(r) = ui.add_child_styled(
            parent,
            Container::new(),
            Style {
                justify_content: JustifyContent::FLEX_START,
                ..row(6.0)
            },
        ) else {
            return;
        };
        for k in 0..p::MACROS {
            let caption = ["MACRO 1", "MACRO 2", "MACRO 3", "MACRO 4"][k];
            if let Some(id) = self.add_knob(ui, r, Target::Fixed(p::MACRO1 + k), caption) {
                self.macro_knobs.push(id);
            }
        }
        let force = Knob::new("FORCE", ValueRange::new(0.0, 1.0, 0.3), self.force)
            .with_format(|v| format!("{:.0}%", v * 100.0))
            .with_tooltip("How far Rnd moves the sound");
        if let Some(id) = ui.add_child(r, force) {
            self.roles.insert(id, Role::Force);
        }
        let Some(right) = ui.add_child_styled(r, Container::new(), column(6.0)) else {
            return;
        };
        if let Some(chips) = ui.add_child_styled(right, Container::new(), row(4.0)) {
            ui.add_child_styled(chips, Label::new("Drag onto a knob:"), sized(112.0, 22.0));
            for (label, source) in [
                ("LFO 1", modn::SRC_LFO1),
                ("LFO 2", modn::SRC_LFO2),
                ("ENV 1", modn::SRC_ENV1),
                ("ENV 2", modn::SRC_ENV2),
                ("M1", modn::SRC_MACRO1),
                ("M2", modn::SRC_MACRO1 + 1),
                ("M3", modn::SRC_MACRO1 + 2),
                ("M4", modn::SRC_MACRO1 + 3),
            ] {
                let w = if label.len() > 2 { 48.0 } else { 34.0 };
                ui.add_child_styled(chips, ModChip::new(label, source), sized(w, 22.0));
            }
        }
        self.info = ui.add_child_styled(right, Label::new(""), sized(520.0, 22.0));
    }
}

/// A module's knobs (parameter, caption) and its lists (parameter, labels).
pub(super) type FxControls = (
    &'static [(usize, &'static str)],
    &'static [(usize, &'static [&'static str])],
);

pub(super) fn fx_controls(module: usize) -> FxControls {
    match module {
        0 => (
            &[
                (p::DRV_MIX, "MIX"),
                (p::DRV_DRIVE, "DRIVE"),
                (p::DRV_BIAS, "BIAS"),
                (p::DRV_OUT, "OUTPUT"),
                (p::DRV_BITS, "BITS"),
                (p::DRV_RATE, "LO-FI RATE"),
            ],
            &[(p::DRV_MODE, &p::DRIVE_MODES)],
        ),
        1 => (
            &[
                (p::EQ_LOW_GAIN, "LOW"),
                (p::EQ_LOW_FREQ, "LOW Hz"),
                (p::EQ_MID_GAIN, "MID"),
                (p::EQ_MID_FREQ, "MID Hz"),
                (p::EQ_MID_Q, "MID Q"),
                (p::EQ_HIGH_GAIN, "HIGH"),
                (p::EQ_HIGH_FREQ, "HIGH Hz"),
            ],
            &[],
        ),
        2 => (
            &[
                (p::CMP_MIX, "MIX"),
                (p::CMP_THR, "THRESH"),
                (p::CMP_RATIO, "RATIO"),
                (p::CMP_ATK, "ATTACK"),
                (p::CMP_REL, "RELEASE"),
                (p::CMP_MAKEUP, "MAKEUP"),
            ],
            &[],
        ),
        3 => (
            &[
                (p::CHORUS_MIX, "MIX"),
                (p::CHORUS_RATE, "RATE"),
                (p::CHORUS_DEPTH, "DEPTH"),
                (p::CHORUS_WIDTH, "WIDTH"),
            ],
            &[(p::CHORUS_MODE, &p::CHORUS_MODES)],
        ),
        4 => (
            &[
                (p::FLG_MIX, "MIX"),
                (p::FLG_RATE, "RATE"),
                (p::FLG_DEPTH, "DEPTH"),
                (p::FLG_FB, "FEEDBACK"),
                (p::FLG_WIDTH, "WIDTH"),
            ],
            &[],
        ),
        5 => (
            &[
                (p::PHS_MIX, "MIX"),
                (p::PHS_RATE, "RATE"),
                (p::PHS_DEPTH, "DEPTH"),
                (p::PHS_CENTRE, "CENTRE"),
                (p::PHS_FB, "FEEDBACK"),
                (p::PHS_WIDTH, "WIDTH"),
            ],
            &[(p::PHS_STAGES, &p::PHASER_STAGES)],
        ),
        6 => (
            &[
                (p::TRM_DEPTH, "DEPTH"),
                (p::TRM_RATE, "RATE"),
                (p::TRM_STEREO, "STEREO"),
            ],
            &[
                (p::TRM_SHAPE, &p::TREMOLO_SHAPES),
                (p::TRM_SYNC, &p::SYNC_MODES),
            ],
        ),
        7 => (
            &[
                (p::ROT_MIX, "MIX"),
                (p::ROT_DOPPLER, "DOPPLER"),
                (p::ROT_BALANCE, "BALANCE"),
                (p::ROT_WIDTH, "WIDTH"),
            ],
            &[(p::ROT_SPEED, &p::ROTARY_SPEEDS)],
        ),
        8 => (
            &[
                (p::DELAY_MIX, "MIX"),
                (p::DELAY_TIME, "TIME"),
                (p::DELAY_FB, "FEEDBACK"),
                (p::DELAY_LC, "LOW CUT"),
                (p::DELAY_HC, "HIGH CUT"),
                (p::DELAY_OFFSET, "R OFFSET"),
                (p::DELAY_TAPE, "TAPE"),
            ],
            &[
                (p::DELAY_MODE, &p::DELAY_MODES),
                (p::DELAY_COLOUR, &p::DELAY_COLOURS),
                (p::DELAY_SYNC, &p::SYNC_MODES),
            ],
        ),
        _ => (
            &[
                (p::REVERB_MIX, "MIX"),
                (p::REVERB_SIZE, "SIZE"),
                (p::REVERB_DECAY, "DECAY"),
                (p::REVERB_DAMP, "DAMP"),
                (p::REVERB_PRE, "PRE-DLY"),
                (p::REVERB_WIDTH, "WIDTH"),
                (p::REVERB_SHIFT, "SHIFT"),
                (p::REVERB_FB, "SHIMMER"),
            ],
            &[(p::REVERB_TYPE, &p::REVERB_TYPES)],
        ),
    }
}
