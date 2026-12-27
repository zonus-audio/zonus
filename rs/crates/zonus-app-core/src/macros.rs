//! The user's macro commands (the C++ `model/MacroCommands` and `app/MacroRecorder`): a command of
//! one's own that runs a sequence of existing ones. A
//! macro IS a command, under an id of its own, so every surface reaches it as it reaches a built-in.

use zonus_box::{BoxGraph, Object, Value};

use crate::commands::{CommandId, FIRST_MACRO_COMMAND_ID, is_allowed_in_macro};

/// The ids macros are given: a range of their own, far above the app's commands.
pub const MACRO_ID_SPAN: u32 = 0x100000;
/// The most steps a run expands to: nesting can grow a list exponentially.
pub const MAX_EXPANDED_STEPS: usize = 4096;

pub fn is_macro_id(id: CommandId) -> bool {
    (FIRST_MACRO_COMMAND_ID..FIRST_MACRO_COMMAND_ID + MACRO_ID_SPAN).contains(&id.0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Macro {
    pub id: CommandId,
    pub name: String,
    /// Run in order; a step may be another macro.
    pub steps: Vec<CommandId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacroSet {
    macros: Vec<Macro>,
    next_id: u32,
}

impl Default for MacroSet {
    fn default() -> Self {
        Self {
            macros: Vec::new(),
            next_id: FIRST_MACRO_COMMAND_ID,
        }
    }
}

impl MacroSet {
    pub fn all(&self) -> &[Macro] {
        &self.macros
    }
    pub fn find(&self, id: CommandId) -> Option<&Macro> {
        self.macros.iter().find(|m| m.id == id)
    }
    fn find_mut(&mut self, id: CommandId) -> Option<&mut Macro> {
        self.macros.iter_mut().find(|m| m.id == id)
    }

    /// A new empty macro and its id -- one never handed out before, not even to a macro since
    /// deleted, because every surface remembers a command by its number. None when the range is spent.
    pub fn add(&mut self, name: &str) -> Option<CommandId> {
        if !is_macro_id(CommandId(self.next_id)) {
            return None;
        }
        let id = CommandId(self.next_id);
        self.next_id += 1;
        let name = if name.trim().is_empty() {
            self.unique_name("Macro")
        } else {
            name.trim().to_string()
        };
        self.macros.push(Macro {
            id,
            name,
            steps: Vec::new(),
        });
        Some(id)
    }

    /// A copy of a macro's steps under a fresh id.
    pub fn duplicate(&mut self, id: CommandId, name: &str) -> Option<CommandId> {
        let steps = self.find(id)?.steps.clone();
        let new = self.add(name)?;
        self.find_mut(new).unwrap().steps = steps;
        Some(new)
    }

    /// False for an unknown macro or an empty (trimmed) name; names need not be unique.
    pub fn rename(&mut self, id: CommandId, name: &str) -> bool {
        match self.find_mut(id) {
            Some(m) if !name.trim().is_empty() => {
                m.name = name.trim().to_string();
                true
            }
            _ => false,
        }
    }

    /// The macro, and every step of another macro that ran it (a step naming nothing would stop
    /// every run of the macro holding it).
    pub fn remove(&mut self, id: CommandId) -> bool {
        let before = self.macros.len();
        self.macros.retain(|m| m.id != id);
        if self.macros.len() == before {
            return false;
        }
        for m in &mut self.macros {
            m.steps.retain(|s| *s != id);
        }
        true
    }

    /// Refused (nothing changed) for an unknown macro or a step that would make it run itself.
    pub fn set_steps(&mut self, id: CommandId, steps: Vec<CommandId>) -> bool {
        if self.find(id).is_none() || !steps.iter().all(|s| self.can_contain(id, *s)) {
            return false;
        }
        self.find_mut(id).unwrap().steps = steps;
        true
    }

    fn runs(&self, from: CommandId, target: CommandId, visiting: &mut Vec<CommandId>) -> bool {
        if from == target {
            return true;
        }
        if visiting.contains(&from) {
            return false; // a cycle in the data, and not the one asked about
        }
        let Some(m) = self.find(from) else {
            return false;
        };
        visiting.push(from);
        for s in &m.steps {
            if is_macro_id(*s) && self.runs(*s, target, visiting) {
                return true;
            }
        }
        visiting.pop();
        false
    }

    /// Whether `candidate` may be a step of `macro_id`: not 0, not the macro itself, not a macro that
    /// runs it (the step that would close a cycle). Which built-ins a macro may not hold is
    /// `is_allowed_in_macro`'s.
    pub fn can_contain(&self, macro_id: CommandId, candidate: CommandId) -> bool {
        if candidate.0 == 0 || candidate == macro_id {
            return false;
        }
        if !is_macro_id(candidate) {
            return true;
        }
        !self.runs(candidate, macro_id, &mut Vec::new())
    }

    fn expand_into(
        &self,
        id: CommandId,
        out: &mut Vec<CommandId>,
        visiting: &mut Vec<CommandId>,
        cut: &mut bool,
    ) {
        let Some(m) = self.find(id) else {
            return;
        };
        visiting.push(id);
        for s in &m.steps {
            if out.len() >= MAX_EXPANDED_STEPS {
                *cut = true;
                break;
            }
            if is_macro_id(*s) && self.find(*s).is_some() {
                if !visiting.contains(s) {
                    self.expand_into(*s, out, visiting, cut);
                }
                continue; // a cycle is cut here
            }
            out.push(*s);
        }
        visiting.pop();
    }

    /// What running `id` performs: its steps with every macro among them replaced by its own; a
    /// cycle is cut, a step naming a missing macro stays (and stops the run); capped, and the bool
    /// says so.
    pub fn expand(&self, id: CommandId) -> (Vec<CommandId>, bool) {
        let mut out = Vec::new();
        let mut cut = false;
        self.expand_into(id, &mut out, &mut Vec::new(), &mut cut);
        (out, cut)
    }

    /// The step that decides whether macro `id` can run (C++ `macroCommandInfo`): its first, the
    /// only one whose state is knowable before the run; None when it has none or the first is not
    /// a step a macro may take -- the macro is then never enabled.
    pub fn first_step(&self, id: CommandId) -> Option<CommandId> {
        self.find(id)?;
        let (steps, cut) = self.expand(id);
        steps
            .first()
            .copied()
            .filter(|s| !cut && is_allowed_in_macro(*s))
    }

    /// `base` and the lowest number from 1 no macro's name has yet.
    pub fn unique_name(&self, base: &str) -> String {
        (1..)
            .map(|i| format!("{base} {i}"))
            .find(|c| !self.macros.iter().any(|m| &m.name == c))
            .unwrap()
    }

    pub fn to_value(&self) -> Value {
        let items: Vec<Value> = self
            .macros
            .iter()
            .map(|m| {
                Object::new()
                    .with("id", m.id.0 as i32)
                    .with("name", m.name.as_str())
                    .with(
                        "steps",
                        m.steps
                            .iter()
                            .map(|s| Value::from(s.0 as i32))
                            .collect::<Vec<_>>(),
                    )
                    .into()
            })
            .collect();
        Object::new()
            .with("next", self.next_id as i32)
            .with("items", items)
            .into()
    }

    /// Tolerant: an id outside the range or already taken is dropped, a step that is not a number
    /// skipped; the next id is never below the highest in use.
    pub fn from_value(v: &Value) -> Self {
        let mut set = Self::default();
        let is_int = |x: &Value| matches!(x, Value::Int(_));
        let mut highest = FIRST_MACRO_COMMAND_ID - 1;
        for iv in v.get("items").as_array().unwrap_or(&[]) {
            let raw = iv.get("id");
            let id = CommandId(if is_int(raw) { raw.to_int() as u32 } else { 0 });
            if !is_macro_id(id) || set.find(id).is_some() {
                continue;
            }
            let mut name = iv.get("name").to_text().trim().to_string();
            if name.is_empty() {
                name = "Macro".into();
            }
            let steps = iv
                .get("steps")
                .as_array()
                .unwrap_or(&[])
                .iter()
                .filter(|s| is_int(s))
                .map(|s| CommandId(s.to_int() as u32))
                .collect();
            highest = highest.max(id.0);
            set.macros.push(Macro { id, name, steps });
        }
        let stored = if is_int(v.get("next")) {
            v.get("next").to_int().max(0) as u32
        } else {
            0
        };
        set.next_id = FIRST_MACRO_COMMAND_ID.max(highest + 1).max(stored);
        set
    }
}

/// How a run went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MacroRun {
    pub performed: usize,
    /// The step that could not run, and its command; None when every step ran.
    pub stopped_at: Option<(usize, CommandId)>,
    /// False only when something other than new edits touched the history.
    pub one_undo_step: bool,
}

/// Run `steps` through `invoke` (one command; whether it could) and stop at the first that could
/// not: the later ones were written expecting it to have happened. What the run committed to
/// `graph` becomes ONE undo step, merged afterwards so every step reconciles as it lands.
pub fn run_macro(
    graph: &mut BoxGraph,
    steps: &[CommandId],
    invoke: &mut dyn FnMut(&mut BoxGraph, CommandId) -> bool,
) -> MacroRun {
    let mark = graph.history_mark();
    let mut run = MacroRun {
        performed: 0,
        stopped_at: None,
        one_undo_step: true,
    };
    for (i, s) in steps.iter().enumerate() {
        if !invoke(graph, *s) {
            run.stopped_at = Some((i, *s));
            break;
        }
        run.performed += 1;
    }
    // Merged even when it stopped: what it did is still one thing the user did.
    run.one_undo_step = graph.merge_history_since(mark);
    run
}

/// Records a macro from the commands as they are invoked, by whatever reached them. A command that
/// is disabled or that a macro may not hold is not recorded; nor are a running macro's own steps
/// (the macro was, when it was invoked).
#[derive(Debug, Default)]
pub struct MacroRecorder {
    recording: bool,
    run_depth: u32,
    recorded: Vec<CommandId>,
}

impl MacroRecorder {
    pub fn start(&mut self) {
        self.recorded.clear();
        self.recording = true;
    }
    /// Stops, and hands over what was recorded.
    pub fn stop(&mut self) -> Vec<CommandId> {
        self.recording = false;
        std::mem::take(&mut self.recorded)
    }
    pub fn is_recording(&self) -> bool {
        self.recording
    }
    pub fn num_steps(&self) -> usize {
        self.recorded.len()
    }
    /// Around a macro's run, so its steps are not recorded one by one.
    pub fn begin_run(&mut self) {
        self.run_depth += 1;
    }
    pub fn end_run(&mut self) {
        self.run_depth = self.run_depth.saturating_sub(1);
    }
    /// A command was invoked (before it runs); true when it was recorded.
    pub fn on_invoked(&mut self, id: CommandId, enabled: bool) -> bool {
        if !self.recording || self.run_depth > 0 || !enabled || !is_allowed_in_macro(id) {
            return false;
        }
        self.recorded.push(id);
        true
    }
}

/// What running macro `id` will do, decided before a step runs: the steps to run, and where and
/// why the run stops (C++ `runMacroCommand`). A step a macro may not hold, or a command this version
/// does not have (`known`), stops it there -- the later steps were written expecting it to have
/// happened. A macro longer than `MAX_EXPANDED_STEPS` with its macros in it is not run at all: a
/// run cut at an arbitrary point does something nobody wrote. A step that cannot run when its turn
/// comes (`command_state`) is found while the steps run: `stopped_at`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacroPlan {
    pub run: Vec<CommandId>,
    /// (index of the step, its command, why), when it stops.
    pub stop: Option<(usize, CommandId, &'static str)>,
    pub too_long: bool,
}

impl MacroPlan {
    /// The run stopped at its step `i`, which could not run when its turn came: the steps before
    /// it ran, and it is "not available now".
    pub fn stopped_at(mut self, i: usize) -> MacroPlan {
        if let Some(&id) = self.run.get(i) {
            self.run.truncate(i);
            self.stop = Some((i, id, "not available now"));
        }
        self
    }
}

impl MacroSet {
    pub fn plan(&self, id: CommandId, known: &dyn Fn(CommandId) -> bool) -> MacroPlan {
        let (steps, cut) = self.expand(id);
        if cut {
            return MacroPlan {
                run: Vec::new(),
                stop: None,
                too_long: true,
            };
        }
        let stop = steps.iter().enumerate().find_map(|(i, s)| {
            if !is_allowed_in_macro(*s) {
                Some((i, *s, "not allowed in a macro"))
            } else if !known(*s) {
                Some((i, *s, "a command this version does not have"))
            } else {
                None
            }
        });
        let run = match stop {
            Some((i, ..)) => steps[..i].to_vec(),
            None => steps,
        };
        MacroPlan {
            run,
            stop,
            too_long: false,
        }
    }
}

/// The status line a plan that did not run whole leaves, C++'s words: None when it ran whole.
pub fn macro_plan_message(
    name: &str,
    plan: &MacroPlan,
    steps: usize,
    step_name: &dyn Fn(CommandId) -> Option<String>,
) -> Option<String> {
    if plan.too_long {
        return Some(format!(
            "\"{name}\" was not run: with the macros in it, it is longer than {MAX_EXPANDED_STEPS} steps"
        ));
    }
    let (i, id, why) = plan.stop?;
    let what = step_name(id).unwrap_or_else(|| format!("command {}", id.0));
    Some(format!(
        "\"{name}\" stopped at step {} of {steps}, {what}: {why}",
        i + 1
    ))
}
