//! `ui.json`'s `mainWindowState`: where the main window was left. The form is the one
//! `ui.json` has always had -- "x y w h", the content's top left and size in logical screen pixels, after
//! "fs " when the window was maximized or full screen.

/// A main window's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub full_screen: bool,
}

impl WindowState {
    /// `text` read; None for an empty one, or one that names no size. Anything after the four
    /// numbers -- the `frame l t r b` older versions added on Linux -- is left alone.
    pub fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace().peekable();
        let full_screen = words.next_if(|w| w.eq_ignore_ascii_case("fs")).is_some();
        let mut n = [0i32; 4];
        for v in &mut n {
            *v = words.next()?.parse::<f64>().ok()?.round() as i32;
        }
        let [x, y, w, h] = n;
        (w > 0 && h > 0).then_some(Self {
            x,
            y,
            w,
            h,
            full_screen,
        })
    }

    pub fn to_text(&self) -> String {
        let fs = if self.full_screen { "fs " } else { "" };
        format!("{fs}{} {} {} {}", self.x, self.y, self.w, self.h)
    }
}
