//! Settings > Macros (the C++ `MacroSettingsTab`), without its widgets: which macro is edited, with
//! New, Rename, Duplicate, Delete and Run beside it; its shortcut, given in the Shortcuts tab; and
//! its steps in the shared command-list editor, numbered, since their order is what it does. The
//! rules -- which steps a macro may hold, a fresh id for every new one -- are `MacroSet`'s; this
//! page reads and writes the set, and every edit goes out at once (a macro is a command the moment
//! it exists).

use crate::command_ids::CommandId;
use crate::command_list::{CommandList, ListOptions, ListRow};
use crate::command_surfaces::CommandItem;
use crate::commands::is_allowed_in_macro;
use crate::keymap::KeyMap;
use crate::macros::{MacroSet, is_macro_id};

pub const NOTE: &str =
    "Runs top to bottom as one undo step, and stops at the first step that can't run.";
pub const EMPTY: &str = "No macros yet. New creates one; then add the commands it runs, in order.";

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacrosView {
    pub names: Vec<String>,
    /// The macro edited, an index into `names`; None with no macros (only New is live).
    pub selected: Option<usize>,
    pub shortcut: String,
    pub steps: Vec<ListRow>,
    /// The step chosen, an index into `steps`.
    pub step_selected: Option<usize>,
}

/// The page's state: the macro edited and its steps' editor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MacrosPage {
    pub selected: Option<CommandId>,
    pub steps: CommandList,
}

impl MacrosPage {
    /// The page over `set`, on its first macro (or `show`, one a recording just made).
    pub fn new(set: &MacroSet, show: Option<CommandId>) -> Self {
        let mut p = Self::default();
        p.select(set, show.or_else(|| set.all().first().map(|m| m.id)));
        p
    }

    /// Macro `id` edited (the first when it is gone).
    pub fn select(&mut self, set: &MacroSet, id: Option<CommandId>) {
        let id = id
            .filter(|i| set.find(*i).is_some())
            .or_else(|| set.all().first().map(|m| m.id));
        self.selected = id;
        let items = id
            .and_then(|i| set.find(i))
            .map(|m| {
                m.steps
                    .iter()
                    .map(|s| CommandItem::Command(s.0 as i32))
                    .collect()
            })
            .unwrap_or_default();
        self.steps = CommandList::new(items);
    }

    /// The page, `name` naming a step.
    pub fn view(
        &self,
        set: &MacroSet,
        keymap: &KeyMap,
        name: &dyn Fn(CommandId) -> Option<String>,
    ) -> MacrosView {
        let selected = self
            .selected
            .and_then(|id| set.all().iter().position(|m| m.id == id));
        let shortcut = match self.selected {
            None => String::new(),
            Some(id) => match keymap.keys_for(id).first() {
                None => "No shortcut. Give it one in the Shortcuts tab.".into(),
                Some(k) => format!(
                    "Shortcut: {}. Change it in the Shortcuts tab.",
                    k.description()
                ),
            },
        };
        let note = |id: CommandId| step_note(id, name);
        MacrosView {
            names: set.all().iter().map(|m| m.name.clone()).collect(),
            selected,
            shortcut,
            steps: self.steps.rows(ListOptions::SEQUENCE, name, &note),
            step_selected: self.steps.selected,
        }
    }

    /// What Add Command may offer for the macro edited: not Undo or Redo, not itself, not a macro
    /// that already runs it.
    pub fn can_add(&self, set: &MacroSet, id: CommandId) -> bool {
        self.selected
            .is_some_and(|m| is_allowed_in_macro(id) && set.can_contain(m, id))
    }

    /// The steps as the editor now holds them stored in `set`; false (and the editor shows what the
    /// macro still holds) when refused -- it would close a cycle.
    pub fn store_steps(&mut self, set: &mut MacroSet) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        let steps = self
            .steps
            .items
            .iter()
            .filter_map(|it| match it {
                CommandItem::Command(raw) => Some(CommandId(*raw as u32)),
                _ => None,
            })
            .collect();
        if set.set_steps(id, steps) {
            return true;
        }
        let keep = self.steps.selected;
        self.select(set, Some(id));
        self.steps.selected = keep;
        false
    }

    /// New: an empty macro, named "Macro N", edited.
    pub fn add(&mut self, set: &mut MacroSet) -> bool {
        let name = set.unique_name("Macro");
        let Some(id) = set.add(&name) else {
            return false;
        };
        self.select(set, Some(id));
        true
    }

    /// Duplicate: "<name> copy" with the same steps, edited.
    pub fn duplicate(&mut self, set: &mut MacroSet) -> bool {
        let Some(m) = self.selected.and_then(|id| set.find(id)) else {
            return false;
        };
        let (id, name) = (m.id, format!("{} copy", m.name));
        let Some(new) = set.duplicate(id, &name) else {
            return false;
        };
        self.select(set, Some(new));
        true
    }

    /// Rename, by the macro's id; a blank name is refused.
    pub fn rename(&mut self, set: &mut MacroSet, name: &str) -> bool {
        self.selected.is_some_and(|id| set.rename(id, name))
    }

    /// Delete (asked first by the app: the shortcut, a toolbar button, a menu entry and another
    /// macro's step go with it).
    pub fn remove(&mut self, set: &mut MacroSet) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        if !set.remove(id) {
            return false;
        }
        self.select(set, None);
        true
    }

    /// The question Delete asks: (title, text).
    pub fn delete_question(&self, set: &MacroSet) -> Option<(String, String)> {
        let m = set.find(self.selected?)?;
        Some((
            format!("Delete \"{}\"?", m.name),
            "Its shortcut goes too, and so does any toolbar button, menu entry or step in another \
             macro that runs it."
                .into(),
        ))
    }
}

/// The note at a step's right: "macro" for another macro, and for a command that asks something
/// first (its name ends in "..."), that the run carries on without the answer.
pub fn step_note(id: CommandId, name: &dyn Fn(CommandId) -> Option<String>) -> String {
    if is_macro_id(id) {
        return "macro".into();
    }
    match name(id) {
        Some(n) if n.ends_with("...") => "opens a dialog, not waited for".into(),
        _ => String::new(),
    }
}
