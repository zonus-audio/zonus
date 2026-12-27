//! Settings > Appearance's UI scale, Settings > Playback and Settings > Editing (the C++
//! `AppearanceTab`, `PlaybackTab`, `EditingTab`), without their widgets: the choices as C++ offers
//! them, as rows; one edit held to its range and written to the settings (the app applies the same
//! edit to `ui.json` as it is now); and what the playhead does after a stop.

use zonus_engine::transport::PostStop;

use crate::ui_settings::UiSettings;

/// The UI scale's presets: C++'s range (`kMinUiScale`..`kMaxUiScale`) in 25 % steps.
pub const UI_SCALES: [f64; 6] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
pub const UI_SCALE_HINT: &str = "Scales the whole app (all windows + text). Applies immediately.";

/// A stored scale as C++ applies it (`sanitizeUiScale`): held to 75..200 %, and a scale that is
/// not above zero (a corrupt or legacy file) is 100 %.
pub fn sanitize_ui_scale(scale: f64) -> f64 {
    if scale > 0.0 {
        scale.clamp(UI_SCALES[0], UI_SCALES[UI_SCALES.len() - 1])
    } else {
        1.0
    }
}

pub fn ui_scale_labels() -> Vec<String> {
    UI_SCALES
        .iter()
        .map(|s| format!("{}%", (s * 100.0).round() as i32))
        .collect()
}

/// The preset nearest `scale`, so a hand-edited value still lands on one.
pub fn nearest_ui_scale(scale: f64) -> usize {
    (0..UI_SCALES.len())
        .min_by(|a, b| {
            (UI_SCALES[*a] - scale)
                .abs()
                .total_cmp(&(UI_SCALES[*b] - scale).abs())
        })
        .unwrap_or(1)
}

pub const AUTOSCROLL: [&str; 2] = ["Smooth (continuous)", "Page jump"];
/// `post_stop_mode` 0, 1, 2.
pub const POST_STOP: [&str; 3] = [
    "Return to where playback started",
    "Stay where stopped",
    "Return to start (0)",
];
/// `split_selection` 0..3.
pub const SPLIT_SELECTION: [&str; 4] = ["Left part", "Right part", "Both parts", "None"];
/// `record_comp_mode` 0..2.
pub const RECORD_COMP: [&str; 3] = [
    "Same loop region",
    "When a comp is selected",
    "Region overlap",
];

/// The media read-ahead in milliseconds: from, to, step.
pub const READ_AHEAD: (i32, i32, i32) = (100, 8000, 50);

/// What a read-ahead costs, in the unit the memory is spent in: four windows per media file.
pub fn read_ahead_cost(ms: i32) -> String {
    let mb = 4.0 * (f64::from(ms) / 1000.0 * 48000.0) * 2.0 * 4.0 / (1024.0 * 1024.0);
    format!(
        "{mb:.2} MB per media file at 48 kHz stereo  (four windows each)  \u{2014}  takes effect on the next open"
    )
}

/// The transport's stop as `post_stop_mode` says (C++ `postStopFromMode`).
pub fn post_stop(mode: i32) -> PostStop {
    match mode {
        1 => PostStop::Stay,
        2 => PostStop::ReturnToOrigin,
        _ => PostStop::ReturnToStart,
    }
}

/// One row of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Button {
        label: String,
    },
    Choice {
        label: String,
        items: Vec<String>,
        selected: usize,
    },
    /// A whole number in a range, with what it costs under it.
    Number {
        label: String,
        value: i32,
        range: (i32, i32, i32),
        unit: &'static str,
        note: String,
    },
}

fn choice(label: &str, items: &[&str], selected: i32) -> Row {
    Row::Choice {
        label: label.into(),
        items: items.iter().map(|s| s.to_string()).collect(),
        selected: usize::try_from(selected).unwrap_or(0).min(items.len() - 1),
    }
}

/// Settings > Playback's rows: auto-scroll, after stop, media read-ahead.
pub fn playback_rows(s: &UiSettings) -> Vec<Row> {
    vec![
        choice("Playhead auto-scroll", &AUTOSCROLL, s.autoscroll_mode),
        choice("After stop", &POST_STOP, s.post_stop_mode),
        Row::Number {
            label: "Media read-ahead".into(),
            value: s.stream_read_ahead_ms,
            range: READ_AHEAD,
            unit: "ms",
            note: read_ahead_cost(s.stream_read_ahead_ms),
        },
    ]
}

/// Settings > Editing's rows: the selection after a split, recording into a comp.
pub fn editing_rows(s: &UiSettings) -> Vec<Row> {
    vec![
        choice("Selection after split", &SPLIT_SELECTION, s.split_selection),
        choice("Record into comp", &RECORD_COMP, s.record_comp_mode),
    ]
}

/// What a row was given: a choice's item, or a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowValue {
    Pressed,
    Choice(usize),
    Number(i32),
}

/// The edit row `row` of Settings > Playback means.
pub fn playback_edit(row: usize, v: RowValue) -> Option<SettingEdit> {
    match (row, v) {
        (0, RowValue::Choice(i)) => Some(SettingEdit::Autoscroll(i)),
        (1, RowValue::Choice(i)) => Some(SettingEdit::PostStop(i)),
        (2, RowValue::Number(ms)) => Some(SettingEdit::ReadAhead(ms)),
        _ => None,
    }
}

/// The edit row `row` of Settings > Editing means.
pub fn editing_edit(row: usize, v: RowValue) -> Option<SettingEdit> {
    match (row, v) {
        (0, RowValue::Choice(i)) => Some(SettingEdit::SplitSelection(i)),
        (1, RowValue::Choice(i)) => Some(SettingEdit::RecordComp(i)),
        _ => None,
    }
}

/// One edit on these pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingEdit {
    /// An index into `UI_SCALES`.
    UiScale(usize),
    Autoscroll(usize),
    PostStop(usize),
    /// Milliseconds, held to `READ_AHEAD`.
    ReadAhead(i32),
    SplitSelection(usize),
    RecordComp(usize),
    /// Let FX Tails Ring After Stop (a command; no row shows it).
    FxTails(bool),
}

/// `edit` written to `s`; false when it changed nothing or names no choice.
pub fn apply(s: &mut UiSettings, edit: &SettingEdit) -> bool {
    fn set<T: PartialEq>(field: &mut T, v: T) -> bool {
        let changed = *field != v;
        *field = v;
        changed
    }
    let pick = |i: usize, n: usize| (i < n).then_some(i as i32);
    match *edit {
        SettingEdit::UiScale(i) => UI_SCALES.get(i).is_some_and(|v| set(&mut s.ui_scale, *v)),
        SettingEdit::Autoscroll(i) => {
            pick(i, AUTOSCROLL.len()).is_some_and(|v| set(&mut s.autoscroll_mode, v))
        }
        SettingEdit::PostStop(i) => {
            pick(i, POST_STOP.len()).is_some_and(|v| set(&mut s.post_stop_mode, v))
        }
        SettingEdit::ReadAhead(ms) => {
            let (lo, hi, step) = READ_AHEAD;
            let v = ((ms.clamp(lo, hi) - lo + step / 2) / step * step + lo).min(hi);
            set(&mut s.stream_read_ahead_ms, v)
        }
        SettingEdit::SplitSelection(i) => {
            pick(i, SPLIT_SELECTION.len()).is_some_and(|v| set(&mut s.split_selection, v))
        }
        SettingEdit::RecordComp(i) => {
            pick(i, RECORD_COMP.len()).is_some_and(|v| set(&mut s.record_comp_mode, v))
        }
        SettingEdit::FxTails(on) => set(&mut s.fx_tails_after_stop, on),
    }
}
