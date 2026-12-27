//! Auto mode's choice between every string and one note (C++ `TunerAutoSwitch`): into poly at two
//! heard strings, out of it only after none has been heard for `LEAVE_SECONDS`, since a strum's high
//! strings die first. A pure state machine advanced by each block's length.

pub const ENTER_STRINGS: usize = 2;
pub const LEAVE_SECONDS: f64 = 0.5;

#[derive(Clone, Copy, Debug, Default)]
pub struct AutoSwitch {
    poly: bool,
    quiet_for: f64,
}

impl AutoSwitch {
    /// One block: the strings poly hears and the block's length. Whether poly is the one to show.
    pub fn update(&mut self, heard: usize, seconds: f64) -> bool {
        if heard >= ENTER_STRINGS {
            self.poly = true;
            self.quiet_for = 0.0;
        } else if self.poly {
            self.quiet_for = if heard > 0 {
                0.0
            } else {
                self.quiet_for + seconds
            };
            if self.quiet_for >= LEAVE_SECONDS {
                self.poly = false;
                self.quiet_for = 0.0;
            }
        }
        self.poly
    }

    pub fn shows_poly(&self) -> bool {
        self.poly
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
