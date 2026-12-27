//! What every device editor of ours is built from, whatever its layout: opening an app in the
//! host's parent view, a knob for a parameter in its range and travel with the read-out its unit
//! calls for, and what a knob's action does to the device (a gesture's bounds and its values).
//! Shared by the classic devices' editors (`zonus-devices`) and the Z-FX ones.

use zonus_device_sdk::{EditorContext, EditorHandle, Parent};
use zonus_ui::{Knob, Size, ValueAction, ValueRange};
use zonus_ui_baseview::{Editor, EditorApp};

/// Opens `make`'s app in the host's `parent` view, `size` logical pixels.
pub fn open_editor<A: EditorApp>(
    parent: Parent,
    size: (u32, u32),
    make: impl FnOnce() -> A + Send + 'static,
) -> Result<Box<dyn EditorHandle>, String> {
    let parent = native_parent(parent)?;
    let editor = Editor::open(&parent, Size::new(size.0 as f32, size.1 as f32), make)?;
    Ok(Box::new(Open(editor)))
}

fn native_parent(parent: Parent) -> Result<zonus_ui_baseview::Parent, String> {
    // SAFETY: the host's parent view lives until it destroys the editor, which drops the window.
    unsafe {
        match parent {
            #[cfg(target_os = "macos")]
            Parent::Cocoa(view) => zonus_ui_baseview::Parent::from_ns_view(view),
            #[cfg(target_os = "windows")]
            Parent::Win32(hwnd) => zonus_ui_baseview::Parent::from_hwnd(hwnd),
            #[cfg(all(unix, not(target_os = "macos")))]
            Parent::X11(window) => Some(zonus_ui_baseview::Parent::from_x11(window)),
            _ => None,
        }
    }
    .ok_or_else(|| format!("no parent view of this kind here: {parent:?}"))
}

struct Open(Editor);

impl EditorHandle for Open {
    fn resize(&mut self, width: u32, height: u32) {
        self.0.resize(Size::new(width as f32, height as f32));
    }

    fn show(&mut self) {
        self.0.show();
    }

    fn hide(&mut self) {
        self.0.hide();
    }
}

fn whole(v: f64) -> String {
    format!("{}", v.round() as i64)
}

fn two_decimals(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn hertz(v: f64) -> String {
    if v >= 1000.0 {
        format!("{:.1} kHz", v / 1000.0)
    } else if v >= 100.0 {
        format!("{v:.0} Hz")
    } else {
        format!("{v:.1} Hz")
    }
}

fn milliseconds(v: f64) -> String {
    if v >= 1000.0 {
        format!("{:.2} s", v / 1000.0)
    } else {
        format!("{v:.0} ms")
    }
}

fn seconds(v: f64) -> String {
    format!("{v:.2} s")
}

fn semitones(v: f64) -> String {
    format!("{v:.2} st")
}

fn octaves(v: f64) -> String {
    format!("{v:+.2} oct")
}

fn cents(v: f64) -> String {
    format!("{v:.1} ct")
}

fn times(v: f64) -> String {
    format!("x{v:.2}")
}

/// The read-out a parameter's unit calls for: whole numbers for whole-number ranges, the unit
/// after a float.
pub fn format_for(spec: &zonus_device_sdk::ParamSpec) -> fn(f64) -> String {
    match spec.unit {
        "Hz" => hertz,
        "ms" => milliseconds,
        "s" => seconds,
        "st" => semitones,
        "oct" => octaves,
        "ct" => cents,
        "x" => times,
        _ if spec.step >= 1.0 || spec.kind != zonus_device_sdk::ParamKind::Float => whole,
        _ => two_decimals,
    }
}

/// A knob for parameter `index` of `context`, at its value now, in its range and travel, with the
/// read-out its unit calls for.
pub fn knob_for(context: &EditorContext, index: usize, caption: &str) -> Knob {
    let p = context.params()[index];
    let mut range = ValueRange::new(p.min, p.max, p.default);
    // A travel given by its exponent (`with_skew`) has a centre too: the value half way along.
    if let Some(mid) = p
        .skew_centre
        .or((p.skew() != 1.0).then(|| p.from_norm(0.5)))
    {
        range = range.with_mid(mid);
    }
    // The caption is short; the tooltip says which parameter it is.
    Knob::new(caption, range, context.value(index))
        .with_format(format_for(&p))
        .with_tooltip(p.name)
}

/// What a knob's action does to the device: a gesture's bounds and its values.
pub fn apply_action(context: &EditorContext, index: usize, action: &ValueAction) {
    match action {
        ValueAction::Touch(true) => context.begin(index),
        ValueAction::Touch(false) => context.end(index),
        ValueAction::Changed(v) | ValueAction::Committed(v) => context.set(index, *v),
    }
}
