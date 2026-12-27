//! The preset browser on the left of FM Six's window: built, folded away and back, filtered, stepped
//! through; user presets saved and deleted, and a DX7 bank file read. The sound's name heads the
//! window.

use super::*;

impl FmSixApp {
    pub(super) fn build_browser(&mut self, ui: &mut Ui, parent: WidgetId) {
        let Some(col) = ui.add_child_styled(
            parent,
            Container::new(),
            Style {
                flex_direction: FlexDirection::Column,
                size: TaffySize {
                    width: length(BROWSER_W),
                    height: percent(1.0),
                },
                ..column(6.0)
            },
        ) else {
            return;
        };
        self.browser_box = Some(col);
        let search = TextField::new("").with_options(FieldOptions {
            placeholder: Some("Search presets".into()),
            select_all_on_focus: false,
            ..FieldOptions::default()
        });
        if let Some(id) = ui.add_child_styled(col, search, sized(BROWSER_W, 28.0)) {
            self.roles.insert(id, Role::Search);
        }
        ui.add_child_styled(
            col,
            SectionHeading::new("CATEGORIES"),
            sized(BROWSER_W, 20.0),
        );
        let titles: Vec<String> = self
            .browser
            .categories()
            .iter()
            .map(Category::title)
            .collect();
        let n = titles.len();
        if let Some(id) = ui.add_child_styled(
            col,
            List::new(n, move |i| titles[i].clone()),
            sized(BROWSER_W, 22.0 * n.min(8) as f32 + 6.0),
        ) {
            self.roles.insert(id, Role::Categories);
            self.categories_list = Some(id);
        }
        // A gap and a heading of its own: the presets are a second list, not more categories.
        ui.add_child_styled(col, Container::new(), sized(BROWSER_W, 6.0));
        self.presets_heading = ui.add_child_styled(
            col,
            SectionHeading::new(self.presets_heading_text()),
            sized(BROWSER_W, 20.0),
        );
        let names = self.preset_labels();
        let list = List::new(names.len(), move |i| names[i].clone());
        let style = Style {
            flex_grow: 1.0,
            size: TaffySize {
                width: length(BROWSER_W),
                height: Dimension::auto(),
            },
            min_size: TaffySize {
                width: length(BROWSER_W),
                height: length(120.0),
            },
            ..Style::DEFAULT
        };
        if let Some(id) = ui.add_child_styled(col, list, style) {
            self.roles.insert(id, Role::Presets);
            self.presets_list = Some(id);
        }
        let name = TextField::new("").with_options(FieldOptions {
            placeholder: Some("Name to save as".into()),
            select_all_on_focus: false,
            ..FieldOptions::default()
        });
        if let Some(id) = ui.add_child_styled(col, name, sized(BROWSER_W, 28.0)) {
            self.roles.insert(id, Role::Name);
            self.name_field = Some(id);
        }
        if let Some(r) = ui.add_child_styled(col, Container::new(), row(4.0)) {
            self.button(
                ui,
                r,
                "Save",
                Tool::Save,
                "Save the sound as a user preset under the name above",
                64.0,
            );
            self.button(
                ui,
                r,
                "Delete",
                Tool::Delete,
                "Delete the chosen user preset",
                70.0,
            );
            self.button(
                ui,
                r,
                "Load .syx",
                Tool::Load,
                "Read a DX7 32-voice bank file of your own",
                92.0,
            );
        }
        if let Some(r) = ui.add_child_styled(col, Container::new(), row(4.0)) {
            for (label, tool, tip) in [
                (
                    "Lock FX",
                    Tool::LockFx,
                    "Keep the effects as they are when another preset is chosen",
                ),
                (
                    "Lock Arp",
                    Tool::LockArp,
                    "Keep the arpeggiator as it is (off, for an external one) when another preset is chosen",
                ),
            ] {
                // Switches, after the component design: a lock is a state, not an action.
                if let Some(id) = ui.add_child_styled(
                    r,
                    zonus_ui::Toggle::new(label, false).with_tooltip(tip),
                    sized(100.0, 28.0),
                ) {
                    self.roles.insert(id, Role::Button(tool));
                }
            }
        }
    }

    /// Folds the browser away, the rest of the window taking its width, or brings it back.
    pub(super) fn toggle_browser(&mut self, ui: &mut Ui) {
        self.browser_open = !self.browser_open;
        if let Some(id) = self.browser_box {
            let mut style = ui.style(id).cloned().unwrap_or_default();
            style.display = if self.browser_open {
                Display::Flex
            } else {
                Display::None
            };
            ui.set_style(id, style);
        }
    }

    /// The sound's name at the head of the window, with its family and character.
    pub(super) fn refresh_title(&mut self, ui: &mut Ui) {
        let (name, detail) = match self.current {
            Some(c) => {
                let e = &self.browser.entries[c];
                let family = e.family().map(|f| Category::Family(f).title());
                let characters: Vec<&str> = e
                    .info
                    .tags
                    .iter()
                    .map(String::as_str)
                    .filter(|t| Some(*t) != e.family())
                    .collect();
                let mut detail: Vec<String> = family.into_iter().collect();
                if !characters.is_empty() {
                    detail.push(characters.join(", "));
                }
                let source = match e.source {
                    Source::Factory => None,
                    Source::User => Some("user".to_string()),
                    Source::Imported => Some("from a bank file".to_string()),
                };
                detail.extend(source);
                (
                    e.info.name.clone(),
                    detail.join("  \u{b7}  ").to_uppercase(),
                )
            }
            None => (self.unnamed.clone(), String::new()),
        };
        if let Some(id) = self.title {
            ui.with_widget::<PresetTitle, _>(id, |t, ctx| t.set(ctx, name, detail));
        }
    }

    pub(super) fn preset_labels(&self) -> Vec<String> {
        self.shown
            .iter()
            .map(|i| {
                let e = &self.browser.entries[*i];
                let star = if self.browser.is_favourite(e) {
                    "* "
                } else {
                    ""
                };
                let mark = match e.source {
                    Source::Factory => "",
                    Source::User => "(user) ",
                    Source::Imported => "(file) ",
                };
                format!("{star}{mark}{}", e.info.name)
            })
            .collect()
    }

    // --- the browser -------------------------------------------------------------------------------

    /// "PRESETS", the category and how many it shows.
    pub(super) fn presets_heading_text(&self) -> String {
        format!(
            "PRESETS  \u{b7}  {}  \u{b7}  {}",
            self.category.title().to_uppercase(),
            self.shown.len()
        )
    }

    pub(super) fn refilter(&mut self, ui: &mut Ui) {
        self.shown = self.browser.filter(&self.category, &self.search);
        if let Some(id) = self.presets_heading {
            let text = self.presets_heading_text();
            ui.with_widget::<SectionHeading, _>(id, |h, ctx| h.set(ctx, text));
        }
        let names = self.preset_labels();
        if let Some(id) = self.presets_list {
            let n = names.len();
            ui.with_widget::<List, _>(id, |l, ctx| l.set_labels(ctx, n, move |i| names[i].clone()));
            self.select_current(ui);
        }
    }

    pub(super) fn select_current(&mut self, ui: &mut Ui) {
        let row = self
            .current
            .and_then(|c| self.shown.iter().position(|i| *i == c));
        if let Some(id) = self.presets_list {
            ui.with_widget::<List, _>(id, |l, ctx| l.set_selected(ctx, row.as_slice()));
        }
    }

    pub(super) fn rebuild_categories(&mut self, ui: &mut Ui) {
        let cats = self.browser.categories();
        let titles: Vec<String> = cats.iter().map(Category::title).collect();
        let at = cats.iter().position(|c| *c == self.category).unwrap_or(0);
        if let Some(id) = self.categories_list {
            let n = titles.len();
            ui.with_widget::<List, _>(id, |l, ctx| {
                l.set_labels(ctx, n, move |i| titles[i].clone());
                l.set_selected(ctx, &[at]);
            });
        }
    }

    pub(super) fn choose_preset(&mut self, ui: &mut Ui, entry: usize) {
        let mut info = self.browser.entries[entry].info.clone();
        self.current = Some(entry);
        // A locked group keeps what it has: its keys come from now, not from the preset.
        if self.lock_fx || self.lock_arp {
            let locked =
                |i: usize| (self.lock_arp && is_arp_param(i)) || (self.lock_fx && is_fx_param(i));
            info.values.retain(|(k, _)| {
                PARAMS
                    .iter()
                    .position(|s| s.key == k)
                    .is_none_or(|i| !locked(i))
            });
            for (i, spec) in PARAMS.iter().enumerate().filter(|(i, _)| locked(*i)) {
                info.values
                    .push((spec.key.to_string(), self.context.value(i)));
            }
        }
        self.context.apply_preset(&info);
        let note = self.approximation_note(&info);
        self.say(ui, format!("{}{}", info.name, note));
        if let Some(id) = self.name_field {
            let name = info.name.clone();
            ui.with_widget::<TextField, _>(id, |f, ctx| f.set_text(ctx, &name));
        }
    }

    /// A word for the person when a bank file's voice was brought across approximately.
    pub(super) fn approximation_note(&self, info: &PresetInfo) -> String {
        let uses = info
            .values
            .iter()
            .any(|(k, _)| k.starts_with("lfo1") || k.ends_with("fixed") || k.ends_with("ams"));
        if self
            .current
            .is_some_and(|c| self.browser.entries[c].source == Source::Imported)
            && uses
        {
            "   (LFO / fixed frequency: approximate)"
        } else {
            ""
        }
        .to_string()
    }

    pub(super) fn step(&mut self, ui: &mut Ui, forward: bool) {
        if let Some(next) = Browser::step(&self.shown, self.current, forward) {
            self.choose_preset(ui, next);
            self.select_current(ui);
        }
    }

    pub(super) fn save(&mut self, ui: &mut Ui) {
        let typed = self
            .name_field
            .and_then(|id| ui.widget::<TextField>(id).map(TextField::text))
            .unwrap_or_default();
        let name = typed.trim().to_string();
        if name.is_empty() {
            self.say(ui, "Type a name to save the sound under");
            return;
        }
        if self.context.save_user_preset(&name, &[]) {
            self.browser.set_user(self.context.user_presets());
            self.category = Category::User;
            self.rebuild_categories(ui);
            self.search.clear();
            self.refilter(ui);
            self.current = self
                .browser
                .entries
                .iter()
                .position(|e| e.source == Source::User && e.info.name == name);
            self.select_current(ui);
            self.say(ui, format!("Saved {name}"));
        } else {
            self.say(ui, "Could not save the preset");
        }
    }

    pub(super) fn delete(&mut self, ui: &mut Ui) {
        let Some(c) = self.current else { return };
        let entry = &self.browser.entries[c];
        if entry.source != Source::User {
            self.say(ui, "Only your own presets can be deleted");
            return;
        }
        let name = entry.info.name.clone();
        if self.context.delete_user_preset(&name) {
            self.browser.set_user(self.context.user_presets());
            self.current = None;
            self.rebuild_categories(ui);
            self.refilter(ui);
            self.say(ui, format!("Deleted {name}"));
        }
    }

    /// Opens the platform's dialog for a DX7 bank, attached to the editor and not blocking the
    /// host: the answer comes back through `poll` and `update` (`take_bank_answer`).
    pub(super) fn load_bank(&mut self, _: &mut Ui) {
        if self.bank_dialog.as_ref().is_some_and(|d| d.is_open()) {
            return;
        }
        let dialog = zonus_ui::FileDialog::new()
            .title("Import a DX7 voice bank")
            .filter("DX7 voice bank", &["syx"]);
        self.bank_dialog = Some(zonus_ui_baseview::pick_file(&dialog));
    }

    /// The bank dialog's answer, once it gave one: `Some(Some(path))` chosen, `Some(None)`
    /// cancelled, `None` still open or none open.
    pub(super) fn poll_bank_dialog(&mut self) -> Option<Option<std::path::PathBuf>> {
        match self.bank_dialog.as_mut()?.poll() {
            std::task::Poll::Ready(answer) => {
                self.bank_dialog = None;
                Some(answer)
            }
            std::task::Poll::Pending => None,
        }
    }

    /// Imports the DX7 bank at `path` into the browser's Imported category.
    pub fn import_bank_file(&mut self, ui: &mut Ui, path: &std::path::Path) {
        let file = path
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned());
        match std::fs::read(path)
            .map_err(|e| format!("could not read {file}: {e}"))
            .and_then(|bytes| sysex::parse_bulk_dump(&bytes))
        {
            Ok(bank) => {
                let voices: Vec<PresetInfo> = bank
                    .voices
                    .iter()
                    .map(|v| sysex::to_preset(v).preset)
                    .collect();
                let count = voices.len();
                self.browser.set_imported(voices);
                self.category = Category::Imported;
                self.rebuild_categories(ui);
                self.refilter(ui);
                let checksum = if bank.checksum_matched {
                    ""
                } else {
                    " (checksum does not match)"
                };
                self.say(ui, format!("{file}: {count} voices{checksum}"));
            }
            Err(problem) => self.say(ui, problem),
        }
    }
}

/// The arpeggiator's parameters: what Lock Arp keeps.
pub(super) fn is_arp_param(i: usize) -> bool {
    (p::ARP_ON..p::PHASE_D_END).contains(&i)
}

/// The effects' parameters (the first round's chorus, delay and reverb and the rack's): what Lock FX
/// keeps.
pub(super) fn is_fx_param(i: usize) -> bool {
    (p::CHORUS_MIX..=p::REVERB_WIDTH).contains(&i)
        || i == p::DELAY_SYNC
        || (p::PHASE_B_END..p::PHASE_C_END).contains(&i)
}
