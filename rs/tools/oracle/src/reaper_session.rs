//! What the REAPER reader makes of a project, as JSON: the session it read, and the graph the session
//! import builds from it.

use zonus_box::{Object, Value};
use zonus_model::import::session::{Clip, ImportedSession, MidiClip, Track};

fn list<T>(items: &[T], each: impl Fn(&T) -> Value) -> Value {
    Value::from(items.iter().map(each).collect::<Vec<_>>())
}

fn opt(v: Option<f64>) -> Value {
    v.map_or(Value::Void, Value::from)
}

fn colour(c: u32) -> Value {
    Value::from(i64::from(c))
}

fn clip_of(c: &Clip) -> Value {
    Object::new()
        .with("name", c.name.as_str())
        .with("sourceFile", c.source_file.as_str())
        .with("position", c.position)
        .with("length", c.length)
        .with("offset", c.offset)
        .with("gain", c.gain)
        .with("phaseInvert", c.phase_invert)
        .with("muted", c.muted)
        .with("loopEnabled", c.loop_enabled)
        .with("reversed", c.reversed)
        .with("fadeIn", c.fade_in)
        .with("fadeOut", c.fade_out)
        .with("fadeInCurve", c.fade_in_curve as i32)
        .with("fadeOutCurve", c.fade_out_curve as i32)
        .with("stretchRatio", c.stretch_ratio)
        .with("transpose", c.transpose)
        .with("colour", colour(c.colour))
        .with("lane", c.lane)
        .with("channelMode", c.channel_mode)
        .with("channelIndex", c.channel_index)
        .with("downmixFirstPairOnly", c.downmix_first_pair_only)
        .into()
}

fn midi_clip_of(m: &MidiClip) -> Value {
    Object::new()
        .with("name", m.name.as_str())
        .with("startBeat", m.start_beat)
        .with("lengthBeats", m.length_beats)
        .with("windowOffsetBeats", m.window_offset_beats)
        .with("loopLengthBeats", m.loop_length_beats)
        .with(
            "notes",
            list(&m.notes, |n| {
                Object::new()
                    .with("startBeat", n.start_beat)
                    .with("lengthBeats", n.length_beats)
                    .with("note", n.note)
                    .with("velocity", n.velocity)
                    .with("channel", n.channel)
                    .into()
            }),
        )
        .with(
            "events",
            list(&m.events, |e| {
                Object::new()
                    .with("startBeat", e.start_beat)
                    .with("kind", e.kind as i32)
                    .with("channel", e.channel)
                    .with("a", e.a)
                    .with("b", e.b)
                    .into()
            }),
        )
        .into()
}

fn track_of(t: &Track) -> Value {
    let comp = t.comp.as_ref().map_or(Value::Void, |c| {
        Object::new()
            .with("numLanes", c.num_lanes)
            .with("active", c.active)
            .with(
                "variants",
                list(&c.variants, |v| {
                    Object::new()
                        .with("name", v.name.as_str())
                        .with(
                            "segments",
                            list(&v.segments, |s| {
                                Object::new()
                                    .with("start", s.start)
                                    .with("end", s.end)
                                    .with("lane", s.lane)
                                    .with("fadeIn", s.fade_in)
                                    .with("fadeOut", s.fade_out)
                                    .into()
                            }),
                        )
                        .into()
                }),
            )
            .into()
    });
    Object::new()
        .with("name", t.name.as_str())
        .with("gain", t.gain)
        .with("pan", t.pan)
        .with("muted", t.muted)
        .with("soloed", t.soloed)
        .with("soloSafe", t.solo_safe)
        .with("phaseInvert", t.phase_invert)
        .with("masterSend", t.master_send)
        .with("parent", t.parent)
        .with("channels", t.channels)
        .with("parentChannel", t.parent_channel)
        .with("parentCount", t.parent_count)
        .with("heightPx", t.height_px)
        .with("folderCollapse", t.folder_collapse)
        .with("colour", colour(t.colour))
        .with(
            "sends",
            list(&t.sends, |s| {
                Object::new()
                    .with("targetTrack", s.target_track)
                    .with("gain", s.gain)
                    .with("pan", s.pan)
                    .with("tap", s.tap)
                    .with("muted", s.muted)
                    .with("phaseInvert", s.phase_invert)
                    .with("srcFirst", s.src_first)
                    .with("srcCount", s.src_count)
                    .with("dstFirst", s.dst_first)
                    .into()
            }),
        )
        .with(
            "hwSends",
            list(&t.hw_sends, |s| {
                Object::new()
                    .with("bus", s.bus.as_str())
                    .with("gain", s.gain)
                    .with("pan", s.pan)
                    .with("tap", s.tap)
                    .with("muted", s.muted)
                    .with("phaseInvert", s.phase_invert)
                    .with("srcFirst", s.src_first)
                    .with("srcCount", s.src_count)
                    .into()
            }),
        )
        .with("clips", list(&t.clips, clip_of))
        .with("midiClips", list(&t.midi_clips, midi_clip_of))
        .with("comp", comp)
        .with(
            "envelopes",
            list(&t.envelopes, |e| {
                Object::new()
                    .with("key", e.key.as_str())
                    .with("enabled", e.enabled)
                    .with(
                        "points",
                        list(&e.points, |p| {
                            Object::new()
                                .with("time", p.time)
                                .with("value", p.value)
                                .with("shape", p.shape)
                                .with("tension", p.tension)
                                .into()
                        }),
                    )
                    .into()
            }),
        )
        .into()
}

/// The session in the shape `ZONUS_DUMP_SESSION` writes it.
pub fn session_value(s: &ImportedSession, source: &str) -> Value {
    let m = &s.metronome;
    Object::new()
        .with("format", "zonus-oracle-session-1")
        .with("source", source)
        .with("name", s.name.as_str())
        .with("sampleRate", s.sample_rate)
        .with("masterGain", s.master_gain)
        .with("masterPan", s.master_pan)
        .with("masterMuted", s.master_muted)
        .with("masterChannels", s.master_channels)
        .with("masterOutputBus", s.master_output_bus.as_str())
        .with(
            "metronome",
            Object::new()
                .with("downbeatLevel", opt(m.downbeat_level.map(f64::from)))
                .with("beatLevel", opt(m.beat_level.map(f64::from)))
                .with("downbeatHz", opt(m.downbeat_hz))
                .with("beatHz", opt(m.beat_hz))
                .with("toneMs", opt(m.tone_ms.map(f64::from))),
        )
        .with(
            "tempoPoints",
            list(&s.tempo_points, |p| {
                Object::new()
                    .with("beat", p.beat)
                    .with("bpm", p.bpm)
                    .with("ramp", p.ramp)
                    .into()
            }),
        )
        .with(
            "meterPoints",
            list(&s.meter_points, |p| {
                Object::new()
                    .with("bar", p.bar)
                    .with("num", p.sig.numerator)
                    .with("den", p.sig.denominator)
                    .into()
            }),
        )
        .with(
            "markers",
            list(&s.markers, |k| {
                Object::new()
                    .with("start", k.start)
                    .with("length", k.length)
                    .with("name", k.name.as_str())
                    .with("colour", colour(k.colour))
                    .into()
            }),
        )
        .with(
            "outputBuses",
            list(&s.output_buses, |b| {
                Object::new()
                    .with("name", b.name.as_str())
                    .with("width", b.width)
                    .into()
            }),
        )
        .with("tracks", list(&s.tracks, track_of))
        .with("report", list(&s.report, |l| Value::from(l.as_str())))
        .into()
}

/// `oracle reaper-session`: the session read from `rpp`.
pub fn write_file(rpp: &str, out: &str) -> Result<bool, String> {
    let path = std::path::Path::new(rpp);
    let session = zonus_model::import::reaper::read_file(path)?;
    let source = zonus_model::paths::normalise(
        &std::path::absolute(path)
            .map_err(|e| e.to_string())?
            .to_string_lossy(),
    );
    let text = zonus_box::json::to_string(
        &session_value(&session, &source),
        zonus_box::json::Spacing::Pretty,
    );
    std::fs::write(out, text).map_err(|e| format!("{out}: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use zonus_box::json::{self, Spacing};

    use super::*;

    /// `text` with the folder of the REAPER project, and the one above it that a `../` in the project
    /// leads to, replaced by fixed words, so that a recording does not depend on where the checkout or
    /// the corpus is.
    fn without_folder(text: &str, file: &std::path::Path) -> Value {
        let folder = file.parent().unwrap();
        let above = folder.parent().unwrap().to_string_lossy();
        let text = text.replace(&*folder.to_string_lossy(), "RPP");
        json::parse(&text.replace(&*above, "RPP/..")).unwrap()
    }

    /// The REAPER projects written for the tests (`rpp/`) and those of the corpus are read into the recorded sessions
    /// (`recorded/sessions/`), and those become the recorded graphs (`recorded/imports/`).
    #[test]
    fn every_reaper_project_reads_as_recorded() {
        let Some(corpus) = crate::session::oracle_root() else {
            println!("SKIPPED: no oracle corpus");
            return;
        };
        let own = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("rpp");
        let (mut read, mut failures) = (0, Vec::new());
        let entries = [own, corpus.join("rpp")]
            .into_iter()
            .flat_map(|folder| std::fs::read_dir(folder).unwrap());
        for entry in entries {
            let file = entry.unwrap().path();
            if file
                .extension()
                .is_none_or(|x| !x.eq_ignore_ascii_case("rpp"))
            {
                continue;
            }
            read += 1;
            let name = file.file_stem().unwrap().to_string_lossy().into_owned();
            let session = zonus_model::import::reaper::read_file(&file)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let source = file.to_string_lossy();
            let text = json::to_string(&session_value(&session, &source), Spacing::Pretty);
            let now = without_folder(&text, &file);
            failures.extend(crate::recorded::difference(
                &corpus, "sessions", &name, &now,
            ));

            let build = zonus_model::import::session_import::to_graph(&session, 48000.0);
            let mut project = zonus_model::project::Project::new();
            assert!(project.load_graph_from_value(&build.graph), "{name}: loads");
            let dump = crate::dump::dump_of(&project, "import", None, false);
            let now = without_folder(&crate::dump::canonical_text(&dump), &file);
            let now = crate::canonical::canonicalize(&now);
            failures.extend(crate::recorded::difference(&corpus, "imports", &name, &now));
        }
        assert!(read > 3, "the REAPER projects are missing");
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
