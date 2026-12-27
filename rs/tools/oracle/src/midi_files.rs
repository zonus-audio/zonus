//! The MIDI file reader and writer over the files of `<corpus>/midi/` (`make-midi-files.py` built
//! them): each reads into the song recorded beside it, and that song, written and read again, is
//! the same song.

use zonus_box::{Object, Value};
use zonus_model::smf::Song;

fn list<T>(items: &[T], each: impl Fn(&T) -> Value) -> Value {
    Value::from(items.iter().map(each).collect::<Vec<_>>())
}

/// The song in the shape of the recorded ones.
pub fn song_value(read: &Result<Song, String>) -> Value {
    let s = match read {
        Err(e) => {
            return Object::new()
                .with("format", "zonus-oracle-midi-1")
                .with("ok", false)
                .with("error", e.as_str())
                .into();
        }
        Ok(s) => s,
    };
    Object::new()
        .with("format", "zonus-oracle-midi-1")
        .with("ok", true)
        .with("name", s.name.as_str())
        .with("type", s.file_type)
        .with(
            "tracks",
            list(&s.tracks, |t| {
                Object::new()
                    .with("name", t.name.as_str())
                    .with("endTick", t.end_tick)
                    .with(
                        "notes",
                        list(&t.notes, |n| {
                            Object::new()
                                .with("start", n.start_tick)
                                .with("length", n.length_ticks)
                                .with("note", n.note_number)
                                .with("velocity", n.velocity)
                                .with("channel", n.channel)
                                .into()
                        }),
                    )
                    .with(
                        "events",
                        list(&t.events, |e| {
                            Object::new()
                                .with("tick", e.tick)
                                .with("type", e.kind as i32)
                                .with("channel", e.channel)
                                .with("a", e.a)
                                .with("b", e.b)
                                .into()
                        }),
                    )
                    .into()
            }),
        )
        .with(
            "tempo",
            list(&s.tempo, |t| {
                Object::new().with("tick", t.tick).with("bpm", t.bpm).into()
            }),
        )
        .with(
            "meter",
            list(&s.meter, |m| {
                Object::new()
                    .with("tick", m.tick)
                    .with("num", m.sig.numerator)
                    .with("den", m.sig.denominator)
                    .into()
            }),
        )
        .with(
            "markers",
            list(&s.markers, |m| {
                Object::new()
                    .with("tick", m.tick)
                    .with("name", m.name.as_str())
                    .into()
            }),
        )
        .with("report", list(&s.report, |l| Value::from(l.as_str())))
        .into()
}

/// `oracle midi-song`: what the reader reads.
pub fn write_file(input: &str, out: &str) -> Result<bool, String> {
    let bytes = std::fs::read(input).map_err(|e| format!("{input}: {e}"))?;
    let read = zonus_model::smf::read(&bytes);
    let text = zonus_box::json::to_string(&song_value(&read), zonus_box::json::Spacing::Pretty);
    std::fs::write(out, text).map_err(|e| format!("{out}: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use zonus_box::json::{self, Spacing};

    use super::*;
    use zonus_model::smf;

    #[test]
    fn every_midi_file_reads_as_recorded_and_survives_writing() {
        let Some(dir) = crate::session::oracle_root()
            .map(|r| r.join("midi"))
            .filter(|d| d.is_dir())
        else {
            println!("SKIPPED: no MIDI files");
            return;
        };
        let mut inputs: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|x| x == "mid")
                    && !p.to_string_lossy().ends_with(".out.mid")
            })
            .collect();
        inputs.sort();
        let (mut seen, mut lost) = (0, Vec::new());
        for input in inputs {
            let name = input.file_stem().unwrap().to_string_lossy().into_owned();
            let Ok(recorded) = std::fs::read_to_string(dir.join(format!("{name}.json"))) else {
                continue;
            };
            seen += 1;
            let read = smf::read(&std::fs::read(&input).unwrap());
            let ours = json::parse(&json::to_string(&song_value(&read), Spacing::Pretty)).unwrap();
            let recorded = json::parse(&recorded).unwrap();
            let diff = crate::graph::first_difference(&recorded, &ours);
            if let Some(d) = diff {
                println!("{name}: {d:?}");
                lost.push(name.clone());
            }
            let written = match &read {
                Ok(song) => {
                    let written = smf::write(song);
                    let mut again = smf::read(&written).unwrap();
                    // What the first read left out is not in the song to be written, and a song is
                    // always written as type 1.
                    again.report.clone_from(&song.report);
                    again.file_type = song.file_type;
                    let diff = crate::graph::first_difference(
                        &song_value(&Ok(song.clone())),
                        &song_value(&Ok(again)),
                    );
                    if let Some(d) = diff {
                        println!("{name}: written and read again: {d:?}");
                        lost.push(name.clone());
                    }
                    format!(", written ({} bytes)", written.len())
                }
                Err(e) => format!(" (refused: {e})"),
            };
            println!("{name:24} read{written}");
        }
        assert!(seen > 0, "no recorded songs beside the files");
        assert!(lost.is_empty(), "{lost:?}");
    }
}
