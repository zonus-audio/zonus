//! What a MIDI clip PLAYS (the playback half of the C++ `engine/MidiClip`): its notes as they
//! sound, placed by the window, the loop and the reverse, their velocity scaled by the gain and the
//! fades; and its other events the same way. The one answer for the render, for a saved MIDI file
//! and for Glue, so neither can drift from what is heard.

use crate::midi_clip::{ClipEvent, EventType, MidiClip, Note};

/// The shape of a fade at `u` in 0..1, rising (`fadeGain`), by the curve's stored number.
pub fn fade_gain(curve: i32, u: f64) -> f32 {
    let u = u.clamp(0.0, 1.0);
    (match curve {
        1 => (u * std::f64::consts::FRAC_PI_2).sin(),
        2 => 0.5 - 0.5 * (u * std::f64::consts::PI).cos(),
        3 => u * u,
        4 => u.sqrt(),
        _ => u,
    }) as f32
}

/// The stream of state an event belongs to (a CC on a channel, a key's pressure, a channel's bend,
/// pressure or program), below `EVENT_STREAMS`.
pub const EVENT_STREAMS: usize = 16 * 128 * 2 + 16 * 3;

pub fn stream_of(e: &ClipEvent) -> usize {
    let ch = (e.channel.clamp(1, 16) - 1) as usize;
    let a = e.a.clamp(0, 127) as usize;
    match e.kind {
        EventType::Controller => ch * 128 + a,
        EventType::PolyPressure => 16 * 128 + ch * 128 + a,
        EventType::PitchBend => 16 * 128 * 2 + ch,
        EventType::ChannelPressure => 16 * 128 * 2 + 16 + ch,
        EventType::ProgramChange => 16 * 128 * 2 + 32 + ch,
    }
}

impl MidiClip {
    /// The velocity multiplier at a tick within the window: the gain, shaped by the fade the tick
    /// falls in, 0..4.
    pub fn velocity_scale_at(&self, tick: i64) -> f32 {
        let mut g = self.gain;
        if self.fade_in_ticks > 0 && tick < self.window_offset_tick + self.fade_in_ticks {
            g *= fade_gain(
                self.fade_in_curve,
                (tick - self.window_offset_tick) as f64 / self.fade_in_ticks as f64,
            );
        }
        if self.fade_out_ticks > 0 && tick > self.window_end_tick() - self.fade_out_ticks {
            g *= fade_gain(
                self.fade_out_curve,
                (self.window_end_tick() - tick) as f64 / self.fade_out_ticks as f64,
            );
        }
        g.clamp(0.0, 4.0)
    }

    /// Every note the clip sounds, in window ticks, the loop expanded then the reverse applied: a
    /// note whose start is outside the unit does not play, one running past it is cut.
    pub fn for_each_sounding_note(&self, mut f: impl FnMut(i64, i64, &Note)) {
        let (w0, w1) = (self.window_offset_tick, self.window_end_tick());
        let unit = if self.loop_length_ticks > 0 {
            self.loop_length_ticks
        } else {
            w1 - w0
        };
        if unit <= 0 {
            return;
        }
        let mut base = w0;
        while base < w1 {
            let cycle_end = (base + unit).min(w1);
            for n in self.notes() {
                if !MidiClip::note_sounds(n, w0, w0 + unit) {
                    continue;
                }
                let offset = base - w0;
                let mut s = n.start_tick + offset;
                let mut e = (n.end_tick().min(w0 + unit) + offset).min(cycle_end);
                if e <= s || s >= w1 {
                    continue;
                }
                if self.reversed {
                    let ms = w0 + (w1 - e);
                    e = w0 + (w1 - s);
                    s = ms;
                }
                f(s, e, n);
            }
            if self.loop_length_ticks <= 0 {
                break;
            }
            base += unit;
        }
    }

    /// Every event as the clip plays it, at a window tick. Reversed, a held state plays backwards:
    /// a value holds from the mirror of the next event of its own stream.
    pub fn for_each_sounding_event(&self, mut f: impl FnMut(i64, &ClipEvent)) {
        let (w0, w1) = (self.window_offset_tick, self.window_end_tick());
        let unit = if self.loop_length_ticks > 0 {
            self.loop_length_ticks
        } else {
            w1 - w0
        };
        let events = self.events();
        if unit <= 0 || events.is_empty() {
            return;
        }
        let first = events.partition_point(|e| e.tick < w0);
        let last = first + events[first..].partition_point(|e| e.tick < w0 + unit);
        let unit_events = &events[first..last];
        let cycles = if self.loop_length_ticks > 0 {
            (w1 - w0 + unit - 1) / unit
        } else {
            1
        };
        if !self.reversed {
            for c in 0..cycles {
                for e in unit_events {
                    let t = e.tick + c * unit;
                    if t < w1 {
                        f(t, e);
                    }
                }
            }
            return;
        }
        let mut next = vec![w1; EVENT_STREAMS];
        for c in (0..cycles).rev() {
            for e in unit_events.iter().rev() {
                let t = e.tick + c * unit;
                if t >= w1 {
                    continue;
                }
                let n = &mut next[stream_of(e)];
                f(w0 + (w1 - *n), e);
                *n = t;
            }
        }
    }

    /// What the clip plays, in TIMELINE ticks: `on_note (start, end, note, velocity)` with the
    /// velocity scaled at the tick the note sounds (never below 1), `on_event (tick, event)`. It
    /// ignores `muted`: saving a muted clip by name still writes what it holds.
    pub fn for_each_scheduled(
        &self,
        mut on_note: impl FnMut(i64, i64, &Note, i32),
        mut on_event: impl FnMut(i64, &ClipEvent),
    ) {
        let shift = self.timeline_start_tick - self.window_offset_tick;
        self.for_each_sounding_note(|s, e, n| {
            let v = ((f64::from(n.velocity) * f64::from(self.velocity_scale_at(s))).round() as i32)
                .clamp(1, 127);
            on_note(s + shift, e + shift, n, v);
        });
        self.for_each_sounding_event(|t, ev| on_event(t + shift, ev));
    }

    /// Clips consolidated into one as they play together (the MIDI side of Glue): their span from
    /// the leftmost start to the rightmost end, each clip's loop, reverse, gain and fades baked into
    /// the notes and events it schedules, a muted clip's span left silent, the gaps empty. The
    /// result plays at unity gain, with no fades, loop or reverse, under the leftmost clip's name
    /// and colour. `None` for fewer than two clips.
    pub fn glued(clips: &[MidiClip]) -> Option<MidiClip> {
        if clips.len() < 2 {
            return None;
        }
        let leftmost = clips.iter().min_by_key(|c| c.timeline_start_tick)?;
        let start = leftmost.timeline_start_tick;
        let end = clips
            .iter()
            .map(|c| c.timeline_start_tick + c.window_length_ticks)
            .max()?;
        let mut out = MidiClip::default();
        out.name = leftmost.name.clone();
        out.colour = leftmost.colour;
        out.timeline_start_tick = start;
        out.window_length_ticks = end - start;
        for c in clips.iter().filter(|c| !c.muted) {
            let mut notes = Vec::new();
            let mut events = Vec::new();
            c.for_each_scheduled(
                |s, e, n, velocity| {
                    notes.push(Note {
                        start_tick: s - start,
                        length_ticks: e - s,
                        velocity,
                        ..*n
                    });
                },
                |t, ev| {
                    events.push(ClipEvent {
                        tick: t - start,
                        ..*ev
                    });
                },
            );
            notes.into_iter().for_each(|n| out.add_note(n));
            events.into_iter().for_each(|e| out.add_event(e));
        }
        Some(out)
    }
}
