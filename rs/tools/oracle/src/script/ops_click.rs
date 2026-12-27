//! The `click` ops of the script runner: filling MIDI clips with click, and click tracks.

use zonus_box::Value;
use zonus_model::click_notes::{NUM_SOUNDING_ACCENTS, Pattern, PatternTable, Rate, Voice};
use zonus_model::timeline::TimeSignature;

use super::*;

/// `voice` {notes, velocities, channel, lengthBeats}; the default where absent.
fn voice_of(op: &Value) -> Voice {
    let mut v = Voice::default();
    let vo = op.get("voice");
    for i in 0..NUM_SOUNDING_ACCENTS {
        if let Some(n) = vo.get("notes").as_array().and_then(|a| a.get(i)) {
            v.notes[i] = n.to_int();
        }
        if let Some(n) = vo.get("velocities").as_array().and_then(|a| a.get(i)) {
            v.velocities[i] = n.to_int();
        }
    }
    if vo.has_property("channel") {
        v.channel = vo.get("channel").to_int();
    }
    if vo.has_property("lengthBeats") {
        v.length_beats = vo.get("lengthBeats").to_double();
    }
    v
}

fn rate_of(op: &Value) -> Rate {
    let or_one = |k| {
        if op.has_property(k) { int(op, k) } else { 1 }
    };
    Rate {
        subdivision: or_one("subdivision"),
        stride: or_one("stride"),
    }
}

/// `patterns` {"7/8": "DBDBDBB"}, or none when absent.
fn patterns_of(op: &Value) -> Option<PatternTable> {
    let o = op.get("patterns");
    if !op.has_property("patterns") {
        return None;
    }
    let mut t = PatternTable::default();
    for (sig, text) in o.as_object().into_iter().flat_map(|o| o.iter()) {
        let mut parts = sig.split('/').map(|p| p.trim().parse::<i32>().unwrap_or(0));
        let sig = TimeSignature {
            numerator: parts.next().unwrap_or(0),
            denominator: parts.next().unwrap_or(0),
        };
        t.set(sig, &Pattern::parse(&text.to_text()));
    }
    Some(t)
}

impl Runner {
    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_click(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        match name {
            "fillMidiClipsWithClick" => {
                let clips = self.box_list(op, "clips")?;
                let patterns = patterns_of(op);
                self.p.fill_midi_clips_with_click(
                    &clips,
                    &voice_of(op),
                    rate_of(op),
                    patterns.as_ref(),
                    flag(op, "addPlayer"),
                );
            }
            "addClickTrack" => {
                let patterns = patterns_of(op);
                let id = self.p.add_click_track(
                    i64_(op, "endTick"),
                    &voice_of(op),
                    rate_of(op),
                    patterns.as_ref(),
                );
                self.bind(op, id);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
