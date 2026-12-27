//! Settings > Shortcuts (lane I, P6 step 9). A key given, changed or taken away -- a command's or
//! an action's --, a role's modifiers, an unknown entry forgotten: each goes into the shell model's
//! keymap, the keys the app answers to are made again from it, and it is saved as `keymap.json` at
//! once. A key another binding of the same context has is asked about first, and Reset to Defaults
//! too. Export writes the keymap as `keymap.json` writes it; Import reads that.

use zonus_app_core::commands::NameContext;
use zonus_app_core::shortcuts_page::{
    Assign, GestureSet, Item, ShortcutRow, action_display_name, assign, assign_action,
    context_choices, export_keymap, import_keymap, role_name, set_gesture, shortcut_rows,
};
use zonus_app_ui::shortcuts_view::{ShortcutsAction, ShortcutsShown};
use zonus_ui::WindowKey;
use zonus_ui_winit::{Alert, AlertLevel, FileDialog};

use crate::gui::{Host, ZonusApp};

#[derive(Default)]
pub(crate) struct ShortcutsUi {
    query: String,
    /// The context filter's choice (an index into `context_choices`).
    context: usize,
    /// The row's item chosen; it stays chosen while the search hides it.
    chosen: Option<Item>,
}

/// What the page shows, owned (the view borrows it).
pub(crate) struct ShortcutsOwned {
    query: String,
    contexts: Vec<String>,
    context: usize,
    pub(crate) rows: Vec<ShortcutRow>,
    selected: Option<usize>,
}

impl ShortcutsOwned {
    pub(crate) fn shown(&self) -> ShortcutsShown<'_> {
        ShortcutsShown {
            query: &self.query,
            contexts: &self.contexts,
            context: self.context,
            rows: &self.rows,
            selected: self.selected,
        }
    }
}

impl ZonusApp {
    pub(crate) fn shortcuts_shown(&self) -> ShortcutsOwned {
        let s = &self.settings_ui.shortcuts;
        let choices = context_choices();
        let filter = choices.get(s.context).and_then(|(c, _)| *c);
        let rows = shortcut_rows(&self.model, &NameContext::default(), &s.query, filter);
        let selected = s
            .chosen
            .as_ref()
            .and_then(|c| rows.iter().position(|r| r.item.as_ref() == Some(c)));
        ShortcutsOwned {
            query: s.query.clone(),
            contexts: choices.into_iter().map(|(_, n)| n).collect(),
            context: s.context,
            rows,
            selected,
        }
    }

    fn show_shortcuts(&mut self, ui: &mut zonus_ui::Ui) {
        let shown = self.shortcuts_shown();
        if let Some(v) = self.settings_ui.view_mut() {
            v.shortcuts.show_list(ui, &shown.shown());
            v.shortcuts.show_detail(ui, &shown.shown());
        }
    }

    pub(crate) fn shortcuts_action(
        &mut self,
        host: &mut dyn Host,
        win: WindowKey,
        a: ShortcutsAction,
    ) {
        match a {
            ShortcutsAction::Query(q) => self.settings_ui.shortcuts.query = q,
            ShortcutsAction::Context(i) => self.settings_ui.shortcuts.context = i,
            ShortcutsAction::Select(row) => {
                let shown = self.shortcuts_shown();
                self.settings_ui.shortcuts.chosen = row
                    .and_then(|r| shown.rows.get(r))
                    .and_then(|r| r.item.clone());
                // Only the keys under the list: the list shows its choice already.
                let shown = self.shortcuts_shown();
                if let Some(v) = self.settings_ui.view_mut() {
                    v.shortcuts.show_detail(host.ui(), &shown.shown());
                }
                return;
            }
            ShortcutsAction::Captured { key, replacing } => {
                let chosen = self.settings_ui.shortcuts.chosen.clone();
                let keymap = &mut self.model.keymap;
                let give =
                    move |keymap: &mut zonus_app_core::keymap::KeyMap, take: bool| match &chosen {
                        Some(Item::Command(id)) => assign(keymap, *id, key, replacing, take),
                        Some(Item::Action { context, id }) => {
                            assign_action(keymap, context, id, key, replacing, take)
                        }
                        _ => Assign::Unchanged,
                    };
                let question = match give(keymap, false) {
                    Assign::Taken(c) => {
                        let name = self.command_label()(c).unwrap_or_default();
                        Some(format!(
                            "\"{name}\" uses this key.\n\nGive the key to the chosen command?"
                        ))
                    }
                    Assign::TakenByAction(a) => {
                        let name = action_display_name(&a);
                        Some(format!(
                            "\"{name}\" uses this key in the same context.\n\nGive the key to the chosen action?"
                        ))
                    }
                    _ => None,
                };
                if let Some(text) = question {
                    let alert = Alert::new(AlertLevel::Warning, "Key already in use", text)
                        .button("Give it")
                        .button("Cancel");
                    self.ask_in(host, Some(win), alert, move |app, host, answer| {
                        if answer == Some(0) {
                            give(&mut app.model.keymap, true);
                            app.keymap_changed(host.ui());
                        }
                        app.show_shortcuts(host.ui());
                    });
                    return;
                }
                self.keymap_changed(host.ui());
            }
            ShortcutsAction::Remove(key) => {
                match self.settings_ui.shortcuts.chosen.clone() {
                    Some(Item::Command(id)) => self.model.keymap.remove(id, &key),
                    Some(Item::Action { context, id }) => {
                        self.model.keymap.remove_action(&context, &id, &key)
                    }
                    _ => return,
                }
                self.keymap_changed(host.ui());
            }
            ShortcutsAction::Modifiers(m) => {
                let Some(Item::Gesture(role)) = self.settings_ui.shortcuts.chosen.clone() else {
                    return;
                };
                let why = match set_gesture(&mut self.model.keymap, &role, m) {
                    GestureSet::Done => {
                        self.keymap_changed(host.ui());
                        None
                    }
                    GestureSet::Unchanged => return,
                    GestureSet::Empty => Some(
                        "A gesture needs at least one modifier: without one, every plain click would be it."
                            .to_string(),
                    ),
                    // Refused, naming the other role.
                    GestureSet::Conflict(other) => Some(format!(
                        "\"{}\" is read in the same gesture with these modifiers. Give one of the two others first.",
                        role_name(&other)
                    )),
                };
                if let Some(text) = why {
                    host.alert(win, &Alert::new(AlertLevel::Warning, "Not changed", text));
                    return;
                }
            }
            ShortcutsAction::RemoveUnknown => {
                let Some(Item::Unknown(text)) = self.settings_ui.shortcuts.chosen.take() else {
                    return;
                };
                if let Ok(v) = zonus_box::json::parse(&text) {
                    self.model.keymap.remove_unknown(&v);
                    self.keymap_changed(host.ui());
                }
            }
            ShortcutsAction::ResetAll => {
                let alert = Alert::new(
                    AlertLevel::Warning,
                    "Reset to defaults",
                    "All shortcuts go back to their defaults, and yours are lost.",
                )
                .button("Reset")
                .button("Cancel");
                self.ask_in(host, Some(win), alert, |app, host, answer| {
                    if answer == Some(0) {
                        app.model.keymap.reset_to_defaults();
                        app.keymap_changed(host.ui());
                    }
                    app.show_shortcuts(host.ui());
                });
                return;
            }
            ShortcutsAction::Export => {
                let dialog = FileDialog::new()
                    .title("Export the shortcuts")
                    .file_name("keymap.json")
                    .filter("Keymap", &["json"]);
                if let Some(path) = host.save_file(win, &dialog)
                    && let Err(e) = std::fs::write(&path, export_keymap(&self.model.keymap))
                {
                    not_done(host, win, "Shortcuts not exported", &path, &e.to_string());
                }
                return;
            }
            ShortcutsAction::Import => {
                let dialog = FileDialog::new()
                    .title("Import shortcuts")
                    .filter("Keymap", &["json", "xml"]);
                let Some(path) = host.pick_files(win, &dialog).into_iter().next() else {
                    return;
                };
                let read = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|text| import_keymap(&text, &self.model.keymap));
                match read {
                    Ok(m) => {
                        self.model.keymap = m;
                        self.keymap_changed(host.ui());
                    }
                    Err(e) => {
                        not_done(host, win, "Shortcuts not imported", &path, &e);
                        return;
                    }
                }
            }
        }
        self.show_shortcuts(host.ui());
    }

    /// The keys the app answers to made again from the keymap, which is saved; the toolbars made
    /// again too (their tooltips name the keys, their strips read the `toolbar.edit` role).
    fn keymap_changed(&mut self, ui: &mut zonus_ui::Ui) {
        self.shortcuts = crate::gui::shortcuts(&self.model);
        for (_, v) in &mut self.views {
            v.rebuild_toolbars(ui, &self.model, &self.ctx);
        }
        if let Some(dir) = &self.model.dir
            && let Err(e) = self.model.keymap.save(dir)
        {
            eprintln!("zonus: the shortcuts were not saved: {e}");
        }
    }
}

fn not_done(host: &mut dyn Host, win: WindowKey, title: &str, path: &std::path::Path, why: &str) {
    let alert = Alert::new(
        AlertLevel::Warning,
        title,
        format!("{}: {why}", path.display()),
    );
    host.alert(win, &alert);
}
