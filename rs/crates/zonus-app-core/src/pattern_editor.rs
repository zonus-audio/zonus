//! Accent patterns, one row per time signature (the C++ `MetronomePatternEditor`, MT-9): a cell
//! per FELT beat, clicked to cycle downbeat -> accent -> beat -> off, and a Reset. It edits whatever
//! [`PatternSource`] it is given -- the user's patterns in Settings, the project's overrides in
//! Project Settings -- and knows nothing about where they live; a click answers with the pattern to
//! store, and the caller stores it where its source keeps them.

use zonus_model::click_notes::{Pattern, PatternTable};
use zonus_model::metronome_patterns::pattern_signatures;

/// What a row is made of, for the views.
pub use zonus_model::click_notes::Accent;
pub use zonus_model::timeline::TimeSignature;

/// Where the patterns an editor shows come from.
pub trait PatternSource {
    /// What the row for `sig` shows and plays.
    fn pattern_for(&self, sig: TimeSignature) -> Pattern;
    /// Whether `sig` has something of this source's own, i.e. whether Reset does anything.
    fn is_set(&self, sig: TimeSignature) -> bool;
    /// Signatures this source already holds something for, so they are listed.
    fn held(&self) -> Vec<TimeSignature>;
    /// A few words after a row ("this project overrides"), or nothing.
    fn note(&self, sig: TimeSignature) -> String;
}

/// The user's own patterns, `overridden` saying which signatures the open project plays its own
/// for (editing those here changes nothing heard in this song, so the row says so).
pub struct UserPatterns<'a> {
    pub table: &'a PatternTable,
    pub overridden: Vec<TimeSignature>,
}

impl PatternSource for UserPatterns<'_> {
    fn pattern_for(&self, sig: TimeSignature) -> Pattern {
        self.table.pattern_for(sig)
    }
    fn is_set(&self, sig: TimeSignature) -> bool {
        self.table.find(sig).is_some()
    }
    fn held(&self) -> Vec<TimeSignature> {
        self.table.entries().iter().map(|(s, _)| *s).collect()
    }
    fn note(&self, sig: TimeSignature) -> String {
        if self.overridden.contains(&sig.normalised()) {
            "this project overrides".into()
        } else {
            String::new()
        }
    }
}

/// One signature's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternRow {
    pub sig: TimeSignature,
    /// "7/8".
    pub name: String,
    pub cells: Vec<Accent>,
    pub reset_enabled: bool,
    pub note: String,
}

/// The numerators and denominators "Add a time signature" offers.
pub const NUMERATORS: std::ops::RangeInclusive<i32> = 1..=32;
pub const DENOMINATORS: [i32; 4] = [2, 4, 8, 16];

/// The editor's own state: the project's signatures it lists unasked, and those added this sitting
/// (listing one changes nothing about the click; the pattern is stored on the first change).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternEditor {
    pub project_signatures: Vec<TimeSignature>,
    pub added: Vec<TimeSignature>,
    /// What "Add" adds: 7/8 to start with, as C++.
    pub add_numerator: i32,
    pub add_denominator: i32,
}

impl PatternEditor {
    pub fn new(project_signatures: Vec<TimeSignature>) -> Self {
        Self {
            project_signatures,
            added: Vec::new(),
            add_numerator: 7,
            add_denominator: 8,
        }
    }

    /// The rows: 4/4, the project's signatures, the source's, any added, each once, in score order.
    pub fn rows(&self, source: &dyn PatternSource) -> Vec<PatternRow> {
        let mut listed = self.project_signatures.clone();
        listed.extend(source.held());
        pattern_signatures(&listed, &PatternTable::default(), &self.added)
            .into_iter()
            .map(|sig| {
                let p = source.pattern_for(sig).fitted_to(sig.beats_per_bar());
                PatternRow {
                    sig,
                    name: format!("{}/{}", sig.numerator, sig.denominator),
                    cells: (0..p.len() as i32).map(|i| p.at(i)).collect(),
                    reset_enabled: source.is_set(sig),
                    note: source.note(sig),
                }
            })
            .collect()
    }

    /// A click on `sig`'s beat `beat`: the pattern to store.
    pub fn cycled(&self, source: &dyn PatternSource, sig: TimeSignature, beat: i32) -> Pattern {
        source
            .pattern_for(sig)
            .with_cycled(beat, sig.beats_per_bar())
    }

    /// "Add": the chosen signature listed.
    pub fn add(&mut self) {
        let sig = TimeSignature {
            numerator: self
                .add_numerator
                .clamp(*NUMERATORS.start(), *NUMERATORS.end()),
            denominator: self.add_denominator,
        };
        if !self.added.contains(&sig) {
            self.added.push(sig);
        }
    }
}
