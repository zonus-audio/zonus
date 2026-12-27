//! The drag -> live value -> one commit dance, in one place (the C++ `ui::ParamGesture`): dragging
//! updates the LIVE value (heard at once, not undoable), releasing COMMITS the final value to the
//! box graph as one undo step. A control declares its live setter and its commit setter; this says
//! which runs when, and the view carries the steps out in order.

/// What the view does next, in this order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GestureStep {
    /// The control is held (true) or let go (false): the boundary an automation write pass needs,
    /// since a fader held still while the transport rolls is still being touched.
    Touch(bool),
    /// Write the runtime value in place.
    Live(f32),
    /// One undoable model write.
    Commit(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamGesture {
    pub min: f64,
    pub max: f64,
    pub default: f64,
    held: bool,
}

impl ParamGesture {
    pub fn new(min: f64, max: f64, default: f64) -> Self {
        Self {
            min,
            max,
            default,
            held: false,
        }
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    fn clamp(&self, v: f64) -> f32 {
        v.clamp(self.min, self.max) as f32
    }

    pub fn grab(&mut self) -> Vec<GestureStep> {
        self.held = true;
        vec![GestureStep::Touch(true)]
    }

    /// Any change of the control's value, held or not: live only.
    pub fn changed(&self, value: f64) -> Vec<GestureStep> {
        vec![GestureStep::Live(self.clamp(value))]
    }

    /// The touch closes BEFORE the commit: the write pass writes its own points, then the box takes
    /// the value the hand left it at.
    pub fn release(&mut self, value: f64) -> Vec<GestureStep> {
        self.held = false;
        vec![
            GestureStep::Touch(false),
            GestureStep::Commit(self.clamp(value)),
        ]
    }

    /// A double-click: the default, as a whole gesture of its own.
    pub fn reset(&mut self) -> Vec<GestureStep> {
        let mut steps = self.grab();
        steps.extend(self.changed(self.default));
        steps.extend(self.release(self.default));
        steps
    }

    /// A model value pushed back into the control unless the user is dragging it, so undo, redo and
    /// outside changes show without fighting an active gesture.
    pub fn sync_if_idle(&self, model_value: f64) -> Option<f64> {
        (!self.held).then_some(model_value)
    }
}
