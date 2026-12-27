//! A rectangle in whole pixels, for layouts that cut an area into parts. Nothing cut off is larger
//! than what is there. App-core has no toolkit; the views convert.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.right() && py < self.bottom()
    }

    pub fn cut_top(&mut self, amount: i32) -> Rect {
        let r = Rect::new(self.x, self.y, self.w, amount.min(self.h));
        self.y += r.h;
        self.h -= r.h;
        r
    }
    pub fn cut_bottom(&mut self, amount: i32) -> Rect {
        let amount = amount.min(self.h);
        let r = Rect::new(self.x, self.y + self.h - amount, self.w, amount);
        self.h -= amount;
        r
    }
    pub fn cut_left(&mut self, amount: i32) -> Rect {
        let r = Rect::new(self.x, self.y, amount.min(self.w), self.h);
        self.x += r.w;
        self.w -= r.w;
        r
    }
    pub fn cut_right(&mut self, amount: i32) -> Rect {
        let amount = amount.min(self.w);
        let r = Rect::new(self.x + self.w - amount, self.y, amount, self.h);
        self.w -= amount;
        r
    }

    pub fn expanded(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(
            self.x - dx,
            self.y - dy,
            (self.w + dx * 2).max(0),
            (self.h + dy * 2).max(0),
        )
    }
    pub fn reduced(&self, dx: i32, dy: i32) -> Rect {
        self.expanded(-dx, -dy)
    }
    pub fn with_width(&self, w: i32) -> Rect {
        Rect::new(self.x, self.y, w.max(0), self.h)
    }
    pub fn with_height(&self, h: i32) -> Rect {
        Rect::new(self.x, self.y, self.w, h.max(0))
    }
    pub fn with_left(&self, left: i32) -> Rect {
        Rect::new(left, self.y, (self.x + self.w - left).max(0), self.h)
    }
    pub fn with_top(&self, top: i32) -> Rect {
        Rect::new(self.x, top, self.w, (self.y + self.h - top).max(0))
    }
    pub fn without_left(&self, n: i32) -> Rect {
        self.with_left(self.x + n)
    }
    pub fn without_right(&self, n: i32) -> Rect {
        self.with_width(self.w - n)
    }
    pub fn without_top(&self, n: i32) -> Rect {
        self.with_top(self.y + n)
    }
    pub fn without_bottom(&self, n: i32) -> Rect {
        self.with_height(self.h - n)
    }
}
