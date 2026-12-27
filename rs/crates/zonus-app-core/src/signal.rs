//! A change announcement: a view subscribes and is
//! called back when the state it reads changes, instead of polling it. Single-threaded, on the
//! message thread, like `zonus_box::ChangeDispatcher`; a subscription unsubscribes when dropped.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};

type Callback = Rc<RefCell<dyn FnMut()>>;

#[derive(Default)]
struct Registry {
    entries: BTreeMap<u32, Callback>,
    next: u32,
}

#[derive(Default)]
pub struct Signal {
    registry: Rc<RefCell<Registry>>,
}

/// Delivery stops when this is dropped, or when the signal is gone.
#[must_use = "dropping a subscription unsubscribes it at once"]
#[derive(Default)]
pub struct Subscription {
    owner: Weak<RefCell<Registry>>,
    id: u32,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(r) = self.owner.upgrade() {
            r.borrow_mut().entries.remove(&self.id);
        }
    }
}

impl Signal {
    pub fn subscribe(&self, f: impl FnMut() + 'static) -> Subscription {
        let mut r = self.registry.borrow_mut();
        let id = r.next;
        r.next += 1;
        r.entries.insert(id, Rc::new(RefCell::new(f)));
        Subscription {
            owner: Rc::downgrade(&self.registry),
            id,
        }
    }

    /// Call every subscriber. A subscriber may subscribe or unsubscribe while it is called; it is
    /// the set as it was when the announcement began that hears it.
    pub fn emit(&self) {
        let cbs: Vec<Callback> = self.registry.borrow().entries.values().cloned().collect();
        for cb in cbs {
            if let Ok(mut f) = cb.try_borrow_mut() {
                f();
            }
        }
    }

    pub fn subscribers(&self) -> usize {
        self.registry.borrow().entries.len()
    }
}

impl std::fmt::Debug for Signal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Signal({} subscribers)", self.subscribers())
    }
}
