//! Multicast, filtered delivery of graph changes.
//!
//! A view registers interest in one (box, property), a whole box, a reset, or any change, and is
//! called back only when a matching change is dispatched, instead of rebuilding on every coarse
//! change. Registration returns a [`Subscription`] that unregisters when dropped.
//!
//! Reset semantics: a project load announces a single `Reset`. Property and box listeners do NOT
//! fire on it (the box may no longer exist); the owner listens with `on_reset` and rebuilds its
//! bindings against the new graph there.
//!
//! Single-threaded: fed from [`crate::BoxGraph::take_notifications`] on the thread that owns the
//! graph, and subscribed to and dispatched from that same thread.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use uuid::Uuid;

use crate::graph::{Change, ChangeKind};

type Callback = Rc<RefCell<dyn FnMut()>>;

enum Filter {
    Property(Uuid, Arc<str>),
    Box(Uuid),
    Reset,
    Any,
}

struct Entry {
    filter: Filter,
    cb: Callback,
}

#[derive(Default)]
struct Registry {
    entries: BTreeMap<u32, Entry>,
    next_id: u32,
}

#[derive(Default)]
pub struct ChangeDispatcher {
    registry: Rc<RefCell<Registry>>,
}

/// Delivery stops when this is dropped or `reset`, or when the dispatcher is gone.
#[must_use = "dropping a subscription unsubscribes it at once"]
#[derive(Default)]
pub struct Subscription {
    owner: Weak<RefCell<Registry>>,
    id: u32,
}

impl Subscription {
    pub fn reset(&mut self) {
        if let Some(registry) = self.owner.upgrade() {
            registry.borrow_mut().entries.remove(&self.id);
        }
        self.owner = Weak::new();
        self.id = 0;
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.reset();
    }
}

impl ChangeDispatcher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fires when property `key` of `box_id` is set.
    pub fn on_property(&self, box_id: Uuid, key: &str, cb: impl FnMut() + 'static) -> Subscription {
        self.add(Filter::Property(box_id, key.into()), cb)
    }

    /// Fires when `box_id` is created, deleted, or any of its properties is set.
    pub fn on_box(&self, box_id: Uuid, cb: impl FnMut() + 'static) -> Subscription {
        self.add(Filter::Box(box_id), cb)
    }

    /// Fires on a project load or full reset (rebind here).
    pub fn on_reset(&self, cb: impl FnMut() + 'static) -> Subscription {
        self.add(Filter::Reset, cb)
    }

    /// Fires on any dispatched change.
    pub fn on_any(&self, cb: impl FnMut() + 'static) -> Subscription {
        self.add(Filter::Any, cb)
    }

    pub fn num_listeners(&self) -> usize {
        self.registry.borrow().entries.len()
    }

    /// Calls every listener the changes match, once each. A callback may subscribe or unsubscribe
    /// while this runs: the ids are taken first, and one removed meanwhile is skipped.
    pub fn dispatch(&self, changes: &[Change]) {
        let ids: Vec<u32> = self.registry.borrow().entries.keys().copied().collect();
        for id in ids {
            let cb = {
                let registry = self.registry.borrow();
                match registry.entries.get(&id) {
                    Some(e) if matches(&e.filter, changes) => Some(e.cb.clone()),
                    _ => None,
                }
            };
            if let Some(cb) = cb {
                (cb.borrow_mut())();
            }
        }
    }

    fn add(&self, filter: Filter, cb: impl FnMut() + 'static) -> Subscription {
        let mut registry = self.registry.borrow_mut();
        registry.next_id += 1;
        let id = registry.next_id;
        let cb: Callback = Rc::new(RefCell::new(cb));
        registry.entries.insert(id, Entry { filter, cb });
        Subscription {
            owner: Rc::downgrade(&self.registry),
            id,
        }
    }
}

fn matches(filter: &Filter, changes: &[Change]) -> bool {
    changes.iter().any(|c| match filter {
        Filter::Any => true,
        Filter::Reset => c.kind == ChangeKind::Reset,
        Filter::Box(b) => c.kind != ChangeKind::Reset && c.box_id == *b,
        Filter::Property(b, k) => c.kind == ChangeKind::Set && c.box_id == *b && c.key == *k,
    })
}
