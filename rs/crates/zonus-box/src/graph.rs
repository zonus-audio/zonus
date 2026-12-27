//! `BoxGraph`: owns the boxes and makes every edit transactional and undoable.
//!
//! One mechanism, the operation log, backs undo/redo, serialization and (from P2) the engine
//! mirror: every runtime object is built from the graph.
//! Edits not wrapped in a transaction become their own one-op transaction.
//!
//! **Boxes keep their identity across the log, as C++'s `shared_ptr<Box>` did.** A create or delete
//! op holds *the* box, not a copy: while the box is in the graph, later edits change what the op
//! holds, and undoing a delete puts back the very box with everything it held. The boxes live in an
//! arena of slots shared by the id map and the ops, so the graph stays `Send` and a box is
//! borrowed, never locked. A slot no op and no id points at any more is reused.
//!
//! **Notifications are queued, not called back.** C++ fired `onChanged` and `onChangedDetailed`
//! from inside the edit; a Rust callback stored in the graph could not take the graph mutably,
//! and the C++ listeners do write to it (the project's reconcile). So each committed transaction,
//! undo, redo, load or view-state set queues a [`Notification`], and the owner drains them with
//! [`BoxGraph::take_notifications`] and reacts with full access. The list a notification carries is
//! what C++'s `getLastChanges()` answered during delivery.

use std::collections::BTreeMap;
use std::sync::Arc;

use uuid::Uuid;

use crate::value::Value;

static VOID: Value = Value::Void;

/// A node of the graph: a stable id, a type name, and named properties.
///
/// Properties are kept sorted by key (C++ held them in a `std::map`), which is the order a save
/// writes them in.
#[derive(Clone, Debug)]
pub struct BoxData {
    id: Uuid,
    box_type: Arc<str>,
    props: BTreeMap<Arc<str>, Value>,
}

impl BoxData {
    pub(crate) fn new(id: Uuid, box_type: Arc<str>) -> Self {
        Self {
            id,
            box_type,
            props: BTreeMap::new(),
        }
    }

    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn box_type(&self) -> &str {
        &self.box_type
    }

    /// Whether the box holds `key` with a value. A key holding Void reads as absent: files C++
    /// wrote carry one as `null` (its undo of a first set left it so), and an "absent means
    /// default" reader would otherwise read the default's opposite. `properties`, the file and
    /// the fingerprint still keep it.
    pub fn has(&self, key: &str) -> bool {
        self.get_ref(key).is_some()
    }

    /// The property, or `Void` when the box has no such key.
    pub fn get(&self, key: &str) -> Value {
        self.props.get(key).cloned().unwrap_or_default()
    }

    /// The property by reference, `None` when absent or holding Void (see `has`).
    pub fn get_ref(&self, key: &str) -> Option<&Value> {
        self.props.get(key).filter(|v| !v.is_void())
    }

    /// Every property, in key order.
    pub fn properties(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.props.iter().map(|(k, v)| (&**k, v))
    }

    pub(crate) fn set_raw(&mut self, key: Arc<str>, value: Value) {
        self.props.insert(key, value);
    }

    pub(crate) fn remove_raw(&mut self, key: &str) {
        self.props.remove(key);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Slot(pub(crate) u32);

#[derive(Clone, Debug)]
pub(crate) enum Op {
    Create(Slot),
    Delete(Slot),
    Set {
        box_id: Uuid,
        key: Arc<str>,
        /// The value the key held, `None` when the box had no such key: undo then removes it, so
        /// the document comes back byte for byte (a key restored as `null` would not).
        old: Option<Value>,
        /// The value it was given, `None` when the key was removed. Only a history read from a file
        /// can hold a removal: nothing in the graph's own interface removes a property.
        new: Option<Value>,
    },
}

/// What a single change was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Create,
    Delete,
    Set,
    /// Everything changed (a load): rebind from scratch.
    Reset,
}

/// One change inside a notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    /// Nil for `Reset`.
    pub box_id: Uuid,
    /// The property, for `Set`; empty otherwise.
    pub key: Arc<str>,
}

impl Change {
    pub fn new(kind: ChangeKind, box_id: Uuid, key: &str) -> Self {
        Self {
            kind,
            box_id,
            key: key.into(),
        }
    }

    pub fn reset() -> Self {
        Self::new(ChangeKind::Reset, Uuid::nil(), "")
    }
}

/// What one committed transaction, undo, redo, load or view-state set announces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// The changes, in the order they were applied. A single `Reset` means everything.
    pub changes: Vec<Change>,
    /// False only for view state: C++ fired the coarse `onChanged` for everything else, and
    /// view state reaches granular listeners only.
    pub coarse: bool,
}

/// A read-only view of the original edit stored in a history step.
pub enum HistoryEdit<'a> {
    Add(&'a BoxData),
    Remove(&'a BoxData),
    Set {
        box_id: Uuid,
        key: &'a str,
        old: &'a Value,
        new: &'a Value,
    },
}

/// A point in the undo history, for [`BoxGraph::merge_history_since`]. The depth alone is not
/// enough: an undo followed by a new edit leaves the stack as deep as before with a different step
/// on top, so the mark also carries a count of everything that took steps OFF the stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct HistoryMark {
    pub depth: usize,
    pub epoch: u64,
}

/// What an open transaction needs to be taken back whole (`rollback_transaction`): its ops are in
/// `current`; this is the rest, the view properties set meanwhile and the counters.
#[derive(Debug, Default)]
struct Opened {
    /// Each view property set since the transaction opened: how many ops came before it, and what
    /// the key held (`None` when the box had no such key).
    views: Vec<(usize, Uuid, Arc<str>, Option<Value>)>,
    view_revision: u64,
    outbox: usize,
}

#[derive(Debug, Default)]
pub struct BoxGraph {
    pub(crate) slots: Vec<Option<BoxData>>,
    free: Vec<u32>,
    pub(crate) boxes: BTreeMap<Uuid, Slot>,
    pub(crate) current: Vec<Op>,
    // Nesting depth, not a flag: transactions compose, so a step built out of methods that each
    // open their own is still ONE undo entry. See `begin_transaction`.
    depth: u32,
    opened: Opened,
    pub(crate) undo_stack: Vec<Vec<Op>>,
    pub(crate) redo_stack: Vec<Vec<Op>>,
    // Bumped by everything that changes the undo stack other than a new commit; see HistoryMark.
    pub(crate) epoch: u64,
    outbox: Vec<Notification>,
    // Counts the coarse notifications ever queued: every commit, undo, redo and load.
    syncs: u64,
    // Counts the view properties ever changed: a saved project changed by no undo step (C++ marks
    // the project dirty on any detailed change).
    view_revision: u64,
}

impl BoxGraph {
    pub fn new() -> Self {
        Self::default()
    }

    // --- boxes -----------------------------------------------------------------------------

    /// Creates a box with a fresh random id. Undoable.
    pub fn create_box(&mut self, box_type: &str) -> Uuid {
        self.create_box_with_id(box_type, Uuid::new_v4())
    }

    /// Creates a box with the given id. An existing box with that id is replaced, as in C++.
    pub fn create_box_with_id(&mut self, box_type: &str, id: Uuid) -> Uuid {
        let slot = self.alloc(BoxData::new(id, box_type.into()));
        self.boxes.insert(id, slot);
        self.push_op(Op::Create(slot));
        id
    }

    pub fn get_box(&self, id: Uuid) -> Option<&BoxData> {
        self.boxes.get(&id).map(|s| self.slot(*s))
    }

    pub fn contains(&self, id: Uuid) -> bool {
        self.boxes.contains_key(&id)
    }

    /// Every box, in id order. For the passes that have to touch all of them regardless of type
    /// (rescaling every stored time when the sample rate changes); not for anything that could ask
    /// the model a narrower question.
    pub fn all_boxes(&self) -> impl Iterator<Item = &BoxData> {
        self.boxes.values().map(|s| self.slot(*s))
    }

    pub fn num_boxes(&self) -> usize {
        self.boxes.len()
    }

    /// The boxes of one type, in id order.
    pub fn boxes_of_type<'a>(
        &'a self,
        box_type: &'a str,
    ) -> impl Iterator<Item = &'a BoxData> + 'a {
        self.all_boxes().filter(move |b| b.box_type() == box_type)
    }

    /// Deletes a box. Undoable; undo puts back the same box with everything it held.
    pub fn delete_box(&mut self, id: Uuid) {
        if let Some(slot) = self.boxes.remove(&id) {
            self.push_op(Op::Delete(slot));
        }
    }

    /// Sets a property, recording an undoable change. False, and nothing recorded, when the box
    /// does not exist or already holds this value.
    ///
    /// A set that changes nothing is not an edit: no undo step, no redo stack cleared, no
    /// notification. A fader released where it was, or a save writing back what is already there,
    /// used to land in the history as an entry that undo then "undid" without anything visibly
    /// changing. Same TYPE as well as value: 1 and 1.0 are
    /// different things to write.
    ///
    /// (C++ could also set a property on a deleted box through a stale pointer; there is no such
    /// thing to hold here.)
    pub fn set(&mut self, id: Uuid, key: &str, value: impl Into<Value>) -> bool {
        let value = value.into();
        let Some(&slot) = self.boxes.get(&id) else {
            return false;
        };
        let data = self.slot_mut(slot);
        let old = match data.props.get(key) {
            Some(existing) if *existing == value => return false,
            Some(existing) => Some(existing.clone()),
            None => None,
        };
        let key: Arc<str> = key.into();
        // Applied BEFORE recording, as in C++, where recording fired the notification.
        data.set_raw(key.clone(), value.clone());
        self.push_op(Op::Set {
            box_id: id,
            key,
            old,
            new: Some(value),
        });
        true
    }

    /// Sets a property as **view state**: saved with the graph and announced to granular
    /// listeners, but NOT recorded on the undo stack and NOT a coarse change. For selection, zoom
    /// and scroll, which must not land on the undo stack or trigger structural rebuilds.
    pub fn set_view_property(&mut self, id: Uuid, key: &str, value: impl Into<Value>) {
        let value = value.into();
        let Some(&slot) = self.boxes.get(&id) else {
            return;
        };
        let data = self.slot_mut(slot);
        let old = data.props.get(key).cloned();
        if old.as_ref() == Some(&value) {
            return; // nothing changed, so nothing to announce
        }
        data.set_raw(key.into(), value);
        if self.depth > 0 {
            let at = self.current.len();
            self.opened.views.push((at, id, key.into(), old));
        }
        self.view_revision += 1;
        self.outbox.push(Notification {
            changes: vec![Change::new(ChangeKind::Set, id, key)],
            coarse: false,
        });
    }

    // --- transactions ----------------------------------------------------------------------

    /// Opens a transaction. Counted, not a flag: every "one undo step" method in the project
    /// opens its own, so building a bigger step out of them (reset time and pitch, or one menu
    /// action applied to every selected clip) used to have the first inner commit close the outer
    /// step and discard whatever came before it. Silently: the edits all happen, only the history
    /// is wrong.
    pub fn begin_transaction(&mut self) {
        if self.depth == 0 {
            self.current.clear();
            self.opened = Opened {
                views: Vec::new(),
                view_revision: self.view_revision,
                outbox: self.outbox.len(),
            };
        }
        self.depth += 1;
    }

    /// Closes a transaction. An inner commit leaves the outer one open; an unbalanced commit is
    /// ignored rather than closing a step nobody opened.
    pub fn commit_transaction(&mut self) {
        if self.depth == 0 {
            return;
        }
        self.depth -= 1;
        if self.depth > 0 {
            return;
        }
        self.opened.views.clear();
        if self.current.is_empty() {
            return;
        }
        let ops = std::mem::take(&mut self.current);
        self.push_step(ops);
    }

    /// Closes the open transaction, however deep, and takes back everything done since it opened,
    /// view properties included: the document is byte for byte what it was, no step is recorded,
    /// the redo stack stays and nothing is announced. For a run of edits that turns out not to be
    /// possible halfway.
    pub fn rollback_transaction(&mut self) {
        if self.depth == 0 {
            return;
        }
        self.depth = 0;
        let ops = std::mem::take(&mut self.current);
        let mut views = std::mem::take(&mut self.opened.views);
        for i in (0..=ops.len()).rev() {
            while let Some((_, id, key, old)) = views.pop_if(|(at, ..)| *at >= i) {
                self.restore(id, key, old);
            }
            if i > 0 {
                self.apply_inverse(&ops[i - 1]);
            }
        }
        self.view_revision = self.opened.view_revision;
        self.outbox.truncate(self.opened.outbox);
        self.refresh_derived();
        self.collect_slots();
    }

    /// Makes every cache keyed by [`Self::sync_count`] read the graph again. Inside an open
    /// transaction those are stale by design; a run of independent edits in one transaction calls
    /// this between them, so each sees what the ones before it did.
    pub fn refresh_derived(&mut self) {
        self.syncs += 1;
    }

    /// Runs `f` inside one transaction.
    pub fn transaction<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        self.begin_transaction();
        let r = f(self);
        self.commit_transaction();
        r
    }

    /// How many edits the open transaction holds so far; none with no transaction open. What
    /// [`Self::history_mark`] cannot tell of an edit that is part of a longer one.
    pub fn open_edits(&self) -> usize {
        self.current.len()
    }

    pub fn is_in_transaction(&self) -> bool {
        self.depth > 0
    }

    // --- undo / redo -----------------------------------------------------------------------

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// The steps there are to undo and to redo.
    pub fn history_steps(&self) -> (usize, usize) {
        (self.undo_stack.len(), self.redo_stack.len())
    }

    /// Each committed step in the chosen stack, next to act on first. Its edits describe the
    /// original forward action, including those restored from the saved project history.
    pub fn history_edits(
        &self,
        redo: bool,
    ) -> impl Iterator<Item = impl Iterator<Item = HistoryEdit<'_>>> {
        let stack = if redo {
            &self.redo_stack
        } else {
            &self.undo_stack
        };
        stack.iter().rev().map(|ops| {
            ops.iter().map(|op| match op {
                Op::Create(slot) => HistoryEdit::Add(self.slot(*slot)),
                Op::Delete(slot) => HistoryEdit::Remove(self.slot(*slot)),
                Op::Set {
                    box_id,
                    key,
                    old,
                    new,
                } => HistoryEdit::Set {
                    box_id: *box_id,
                    key,
                    old: old.as_ref().unwrap_or(&VOID),
                    new: new.as_ref().unwrap_or(&VOID),
                },
            })
        })
    }

    pub fn undo(&mut self) {
        let Some(group) = self.undo_stack.pop() else {
            return;
        };
        self.epoch += 1;
        for op in group.iter().rev() {
            self.apply_inverse(op);
        }
        self.queue(&group, true);
        self.redo_stack.push(group);
    }

    pub fn redo(&mut self) {
        let Some(group) = self.redo_stack.pop() else {
            return;
        };
        // A step that is back, not a new one: a mark taken before it must not fold it in.
        self.epoch += 1;
        for op in &group {
            self.apply_forward(op);
        }
        self.queue(&group, false);
        self.undo_stack.push(group);
    }

    /// Drops the undo and redo history (after a one-time load-time migration, so it is not
    /// undoable).
    pub fn clear_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.current.clear();
        self.epoch += 1;
        self.collect_slots();
    }

    /// How many view properties have changed since the graph was made: a persisted value that is
    /// no undo step -- a loop region, a lane's height, a plug-in's state -- still changes what a
    /// save writes, so a session compares this as it compares `history_mark`.
    pub fn view_revision(&self) -> u64 {
        self.view_revision
    }

    pub fn history_mark(&self) -> HistoryMark {
        HistoryMark {
            depth: self.undo_stack.len(),
            epoch: self.epoch,
        }
    }

    /// Folds every undo step committed since `mark` into ONE, so a run of separate edits undoes as
    /// a single step: a macro, whose commands each commit their own transaction.
    ///
    /// After the fact rather than one transaction around the run, because an open transaction
    /// holds its notification back until it closes: nothing reconciles in between, and a later
    /// command would act on a runtime that has not seen the earlier ones (Add Track, then Arm
    /// Selected Track). Merged afterwards, every step has reconciled as it landed.
    ///
    /// False, and nothing changed, if a transaction is open or anything but new commits touched
    /// the history since the mark (an undo, a redo, a cleared or replaced history). Fewer than two
    /// steps since the mark is already one step: true, nothing to do. Nothing is notified: the
    /// document is unchanged, only how its past is grouped.
    pub fn merge_history_since(&mut self, mark: HistoryMark) -> bool {
        if self.depth > 0 || mark.epoch != self.epoch || mark.depth > self.undo_stack.len() {
            return false;
        }
        if self.undo_stack.len() - mark.depth < 2 {
            return true;
        }
        // Oldest first, as the steps were committed: undo walks a group backwards, so the merged
        // group undoes in exactly the order the separate undos would have.
        let merged: Vec<Op> = self.undo_stack.drain(mark.depth..).flatten().collect();
        self.undo_stack.push(merged);
        true
    }

    /// Every value `key` has anywhere an undo or a redo can bring back: in a recorded set, or on a
    /// box a recorded create or delete holds. What a save keeps a file for: a clip the user
    /// deleted is still the history's to restore.
    pub fn for_each_history_value(&self, key: &str, mut f: impl FnMut(&Value)) {
        for op in self.undo_stack.iter().chain(&self.redo_stack).flatten() {
            match op {
                Op::Set {
                    key: k, old, new, ..
                } if &**k == key => {
                    old.iter().chain(new).for_each(&mut f);
                }
                Op::Set { .. } => {}
                Op::Create(s) | Op::Delete(s) => {
                    if let Some(v) = self.slot(*s).get_ref(key) {
                        f(v);
                    }
                }
            }
        }
    }

    // --- notifications ---------------------------------------------------------------------

    /// The notifications queued since the last call, oldest first.
    pub fn take_notifications(&mut self) -> Vec<Notification> {
        std::mem::take(&mut self.outbox)
    }

    pub fn has_notifications(&self) -> bool {
        !self.outbox.is_empty()
    }

    /// How many coarse changes (commits, undos, redos, loads) the graph has announced, plus the
    /// calls of [`Self::refresh_derived`]. What C++ ran `syncFromGraph` on: a cache derived from the graph (the tempo map) is current while this
    /// number has not moved, and stale inside an open transaction exactly as the C++ one was.
    pub fn sync_count(&self) -> u64 {
        self.syncs
    }

    pub(crate) fn queue_reset(&mut self) {
        self.syncs += 1;
        self.outbox.push(Notification {
            changes: vec![Change::reset()],
            coarse: true,
        });
    }

    fn queue(&mut self, ops: &[Op], inverse: bool) {
        let changes = ops
            .iter()
            .map(|op| match op {
                Op::Create(s) => {
                    let kind = if inverse {
                        ChangeKind::Delete
                    } else {
                        ChangeKind::Create
                    };
                    Change::new(kind, self.slot(*s).id, "")
                }
                Op::Delete(s) => {
                    let kind = if inverse {
                        ChangeKind::Create
                    } else {
                        ChangeKind::Delete
                    };
                    Change::new(kind, self.slot(*s).id, "")
                }
                Op::Set { box_id, key, .. } => Change {
                    kind: ChangeKind::Set,
                    box_id: *box_id,
                    key: key.clone(),
                },
            })
            .collect();
        self.syncs += 1;
        self.outbox.push(Notification {
            changes,
            coarse: true,
        });
    }

    // --- internals -------------------------------------------------------------------------

    fn push_op(&mut self, op: Op) {
        if self.depth > 0 {
            self.current.push(op);
        } else {
            self.push_step(vec![op]);
        }
    }

    fn push_step(&mut self, ops: Vec<Op>) {
        self.queue(&ops, false);
        self.undo_stack.push(ops);
        if !self.redo_stack.is_empty() {
            self.redo_stack.clear();
            self.collect_slots();
        }
    }

    fn apply_forward(&mut self, op: &Op) {
        match op {
            Op::Create(s) => {
                let id = self.slot(*s).id;
                self.boxes.insert(id, *s);
            }
            Op::Delete(s) => {
                let id = self.slot(*s).id;
                self.boxes.remove(&id);
            }
            Op::Set {
                box_id, key, new, ..
            } => {
                self.restore(*box_id, key.clone(), new.clone());
            }
        }
    }

    fn apply_inverse(&mut self, op: &Op) {
        match op {
            Op::Create(s) => {
                let id = self.slot(*s).id;
                self.boxes.remove(&id);
            }
            Op::Delete(s) => {
                let id = self.slot(*s).id;
                self.boxes.insert(id, *s);
            }
            // Undoing the first set of a key removes the key again. (C++ left it holding `null`;
            // the fingerprint sees the difference between a missing key and a null one, which made
            // an undo not byte for byte. A key a file carries as `null` is a recorded `Some(Void)`
            // and goes back as `null`.)
            Op::Set {
                box_id, key, old, ..
            } => {
                self.restore(*box_id, key.clone(), old.clone());
            }
        }
    }

    /// Gives a key the value it held at some point, or takes the key away when it had none.
    fn restore(&mut self, id: Uuid, key: Arc<str>, old: Option<Value>) {
        if let Some(&s) = self.boxes.get(&id) {
            let data = self.slot_mut(s);
            match old {
                Some(old) => data.set_raw(key, old),
                None => data.remove_raw(&key),
            }
        }
    }

    /// How many boxes the arena holds, live or kept by the log. For tests of slot reuse.
    #[doc(hidden)]
    pub fn live_slot_count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    pub(crate) fn slot(&self, s: Slot) -> &BoxData {
        self.slots[s.0 as usize]
            .as_ref()
            .expect("a slot referenced by the graph or its log is live")
    }

    fn slot_mut(&mut self, s: Slot) -> &mut BoxData {
        self.slots[s.0 as usize]
            .as_mut()
            .expect("a slot referenced by the graph or its log is live")
    }

    pub(crate) fn alloc(&mut self, data: BoxData) -> Slot {
        match self.free.pop() {
            Some(i) => {
                self.slots[i as usize] = Some(data);
                Slot(i)
            }
            None => {
                self.slots.push(Some(data));
                Slot((self.slots.len() - 1) as u32)
            }
        }
    }

    /// Frees every slot that neither the id map nor any op refers to. Run whenever ops are
    /// discarded wholesale (a cleared redo stack, a cleared or replaced history, a load).
    pub(crate) fn collect_slots(&mut self) {
        let mut live = vec![false; self.slots.len()];
        for s in self.boxes.values() {
            live[s.0 as usize] = true;
        }
        let stacks = self.undo_stack.iter().chain(&self.redo_stack).flatten();
        for op in stacks.chain(&self.current) {
            if let Op::Create(s) | Op::Delete(s) = op {
                live[s.0 as usize] = true;
            }
        }
        self.free.clear();
        for (i, alive) in live.into_iter().enumerate() {
            if !alive {
                self.slots[i] = None;
                self.free.push(i as u32);
            }
        }
    }

    /// Replaces everything with nothing: no boxes, no history, no open transaction.
    pub(crate) fn reset_contents(&mut self) {
        self.boxes.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.current.clear();
        self.depth = 0;
        self.epoch += 1;
        self.collect_slots();
    }

    pub(crate) fn install_history(&mut self, undo: Vec<Vec<Op>>, redo: Vec<Vec<Op>>) {
        self.undo_stack = undo;
        self.redo_stack = redo;
        self.current.clear();
        self.depth = 0;
        self.epoch += 1;
        self.collect_slots();
    }
}
