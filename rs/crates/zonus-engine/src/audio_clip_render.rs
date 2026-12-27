//! The audio-thread half of `AudioClip` (`AudioClip::renderRange` / `renderFade`): add the clip's
//! contribution into a block. No allocation, no locks; `&mut self` because a real-time stretch is a
//! stream with state, and the borrow is what keeps it to one renderer.

use zonus_model::timeline::FadeCurve;

use crate::audio_clip::{AudioClip, ChannelMode, fade_gain};
use crate::buffer::AudioBuffer;
use crate::clip_stretch_player::MAX_CHANNELS;
use crate::types::SampleCount;

/// The channel mode as a mapping from destination channels to source channels.
#[derive(Clone, Copy)]
pub(crate) struct ChannelMap {
    mode: ChannelMode,
    first: i32,
}

impl ChannelMap {
    /// The source channel feeding destination `dest_ch`, in every mode but a downmix (which reads
    /// them all). `src_channels` is the width of what is read: the source or the stretch scratch.
    pub(crate) fn source_channel(self, dest_ch: i32, src_channels: i32) -> i32 {
        let last = (src_channels - 1).max(0);
        match self.mode {
            ChannelMode::Single => self.first.min(last),
            ChannelMode::Pair => (self.first + dest_ch.min(1)).min(last),
            // mono fans out; extra destinations take the last
            ChannelMode::Normal | ChannelMode::Downmix => dest_ch.min(last),
        }
    }

    /// One sample of destination `dest_ch` read through the mode: every per-sample path goes
    /// through here, so a mode is one decision and not one per path.
    fn sample(self, dest_ch: i32, src_channels: i32, read: impl Fn(usize) -> f32) -> f32 {
        if self.mode != ChannelMode::Downmix {
            return read(self.source_channel(dest_ch, src_channels) as usize);
        }
        let mut sum = 0.0f32;
        for sc in 0..src_channels.max(0) as usize {
            sum += read(sc);
        }
        if src_channels > 0 {
            sum / src_channels as f32
        } else {
            0.0
        }
    }
}

/// The edge-fade envelope with the clip gain folded in, computed once per block. Both the
/// per-sample path and the real-time one apply this, so there is one answer to where a fade starts.
#[derive(Clone, Copy)]
struct Envelope {
    gain: f32,
    fi_from: SampleCount,
    fi_len: SampleCount,
    fi_curve: FadeCurve,
    fo_start: SampleCount,
    fo_to: SampleCount,
    fo_len: SampleCount,
    fo_curve: FadeCurve,
}

impl Envelope {
    fn at(&self, s: SampleCount) -> f32 {
        let mut env = self.gain;
        if self.fi_len > 0 && s >= self.fi_from && s < self.fi_from + self.fi_len {
            env *= fade_gain(
                self.fi_curve,
                (s - self.fi_from) as f64 / self.fi_len as f64,
            );
        }
        if self.fo_len > 0 && s >= self.fo_start && s < self.fo_to {
            env *= fade_gain(self.fo_curve, (self.fo_to - s) as f64 / self.fo_len as f64);
        }
        env
    }
}

impl AudioClip {
    pub(crate) fn channel_map(&self) -> ChannelMap {
        ChannelMap {
            mode: self.channel_mode,
            first: self.mode_channel,
        }
    }

    /// Add this clip into `dest` for the block at timeline `timeline_start`, `num_samples` long.
    pub fn render_into(
        &mut self,
        dest: &mut AudioBuffer,
        timeline_start: SampleCount,
        num_samples: usize,
    ) {
        self.render_range(
            dest,
            timeline_start,
            num_samples,
            SampleCount::MIN,
            SampleCount::MAX,
            SampleCount::MIN,
            SampleCount::MAX,
        );
    }

    /// As `render_into`, clamped to the timeline range `clamp_from .. clamp_to` (a comp renders only
    /// a take's segment). The fade region anchors the edge fades: in from
    /// `max(clip start, fade_region_start)`, out to `min(clip end, fade_region_end)`, so a take
    /// fades at the visible comp window rather than its off-window edge. A plain clip passes
    /// the full range for both.
    #[allow(clippy::too_many_arguments)]
    pub fn render_range(
        &mut self,
        dest: &mut AudioBuffer,
        timeline_start: SampleCount,
        num_samples: usize,
        clamp_from: SampleCount,
        clamp_to: SampleCount,
        fade_region_start: SampleCount,
        fade_region_end: SampleCount,
    ) {
        if self.muted {
            return;
        }
        let clip_start = self.start_sample;
        let vis_len = self.visible_length;
        let clip_end = clip_start + vis_len;
        let block_end = timeline_start + num_samples as SampleCount;
        let from = timeline_start.max(clip_start).max(clamp_from);
        let to = block_end.min(clip_end).min(clamp_to);
        if to <= from {
            return;
        }

        let src_channels = self.source.channels() as i32;
        let dest_channels =
            AudioClip::destination_reach(self.output_channels(), dest.num_channels() as i32);
        let map = self.channel_map();
        // Polarity folds a sign into the gain, so the fast path stays eligible.
        let g = if self.phase_invert {
            -self.played_gain()
        } else {
            self.played_gain()
        };

        let fi_from = clip_start.max(fade_region_start);
        let fo_to = clip_end.min(fade_region_end);
        let vis_span = (fo_to - fi_from).max(0);
        let fo_len = self.fade_out_len.min(vis_span);
        let env = Envelope {
            gain: g,
            fi_from,
            fi_len: self.fade_in_len.min(vis_span),
            fi_curve: self.fade_in_curve,
            fo_start: fo_to - fo_len,
            fo_to,
            fo_len,
            fo_curve: self.fade_out_curve,
        };

        // Real-time stretch: the audio does not exist as a buffer, so it is streamed for this block.
        // A streamed source goes through here too. A reversed clip reads the original back to front
        // through the mirrored schedule, the stretcher still running forwards: its window read
        // backwards is the mirrored reading's window read forwards, from the stretched length less
        // the window's end. A looped one wraps its position into the cycle, the block cut at the
        // wrap; a wrap is a locate the player primes for (silence, until the render lands).
        let lc = self.loop_cycle();
        let cycle = lc.unit.max(1);
        // Where a pass reads from: the loop's part, else the window.
        let head = if self.looped {
            lc.head
        } else {
            self.source_offset
        };
        if let Some(rt) = self.rt.as_deref_mut() {
            let rt_channels = rt.scratch.num_channels();
            if rt_channels == 0 || rt.scratch.num_samples() < (to - from) as usize {
                return; // not prepared for this block size
            }
            let use_ch = rt_channels.min(MAX_CHANNELS);
            // What one pass reads: the visible window, or one cycle of a loop.
            let span = if self.looped { cycle } else { vis_len };
            let mut s = from;
            while s < to {
                let (p, end) = if self.looped {
                    let into = lc.position(s - clip_start);
                    (into, to.min(s + (cycle - into).max(1)))
                } else {
                    (s - clip_start, to)
                };
                let n = (end - s) as usize;
                let (out_pos, original) = if self.reversed {
                    (rt.out_len - (head + span) + p, &*rt.reversed)
                } else {
                    (p + head, &*self.original)
                };
                let player = &mut rt.player;
                // Fewer than asked: the stream ran dry, and the rest stays silent rather than
                // repeating what came before.
                let got = rt
                    .scratch
                    .with_slices_mut(use_ch, 0, n, |v| player.read(original, out_pos, v, n));
                let dest_off = (s - timeline_start) as usize;
                let scratch = &rt.scratch;
                for i in 0..got {
                    let e = env.at(s + i as SampleCount);
                    for ch in 0..dest_channels {
                        let v = map.sample(ch, use_ch as i32, |sc| scratch.sample(sc, i));
                        dest.add_sample(ch as usize, dest_off + i, v * e);
                    }
                }
                s = end;
            }
            return;
        }

        // Fast path: no fades, not reversed, not looped: a block add at constant gain.
        if self.fade_in_len <= 0 && self.fade_out_len <= 0 && !self.reversed && !self.looped {
            let n = (to - from) as usize;
            let dest_off = (from - timeline_start) as usize;
            let src_off = from - clip_start + self.source_offset; // skip the hidden head
            let source = &*self.source;
            // From RAM when the window is there (every clip not streamed); a streamed source is
            // copied a sample at a time from its read-ahead.
            let add_channel = |dest: &mut AudioBuffer, ch: usize, sc: usize, gain: f32| {
                let ram = source
                    .ram()
                    .filter(|_| src_off >= 0)
                    .and_then(|r| r.get(sc))
                    .and_then(|c| c.get(src_off as usize..src_off as usize + n));
                match ram {
                    Some(s) => dest.mix_in(ch, dest_off, s, gain),
                    _ => {
                        for i in 0..n {
                            let v = source.sample(sc, src_off + i as SampleCount);
                            dest.add_sample(ch, dest_off + i, v * gain);
                        }
                    }
                }
            };
            for ch in 0..dest_channels {
                if self.channel_mode == ChannelMode::Downmix {
                    // every source channel at 1/N
                    for sc in 0..src_channels.max(0) as usize {
                        add_channel(dest, ch as usize, sc, g / src_channels as f32);
                    }
                } else {
                    let sc = map.source_channel(ch, src_channels) as usize;
                    add_channel(dest, ch as usize, sc, g);
                }
            }
            return;
        }

        // Faded, reversed or looped: per sample over `from .. to` (at most a block). A reversed
        // clip reads the window back to front; a looped one wraps into one source cycle.
        for s in from..to {
            let e = env.at(s);
            let mut p = s - clip_start;
            if self.looped {
                p = lc.position(p);
            }
            let di = (s - timeline_start) as usize;
            let si = if self.reversed {
                head + if self.looped { cycle } else { vis_len } - 1 - p
            } else {
                head + p
            };
            for ch in 0..dest_channels {
                let v = map.sample(ch, src_channels, |sc| self.source.sample(sc, si));
                dest.add_sample(ch as usize, di, v * e);
            }
        }
    }

    /// Render over `fade_from .. fade_to` with a fade of `curve` across that span: a comp
    /// crossfade. The out-going side reads the rising curve backwards.
    #[allow(clippy::too_many_arguments)]
    pub fn render_fade(
        &mut self,
        dest: &mut AudioBuffer,
        timeline_start: SampleCount,
        num_samples: usize,
        fade_from: SampleCount,
        fade_to: SampleCount,
        fade_in: bool,
        curve: FadeCurve,
    ) {
        let clip_start = self.start_sample;
        let clip_end = clip_start + self.visible_length;
        let block_end = timeline_start + num_samples as SampleCount;
        let from = timeline_start.max(clip_start).max(fade_from);
        let to = block_end.min(clip_end).min(fade_to);
        let span = (fade_to - fade_from) as f64;
        if to <= from || span <= 0.0 {
            return;
        }
        let src_channels = self.source.channels() as i32;
        let dest_channels =
            AudioClip::destination_reach(self.output_channels(), dest.num_channels() as i32);
        let map = self.channel_map();
        let sign_gain = if self.phase_invert {
            -self.played_gain()
        } else {
            self.played_gain()
        };
        for s in from..to {
            let u = (s - fade_from) as f64 / span;
            let g = sign_gain * fade_gain(curve, if fade_in { u } else { 1.0 - u });
            let di = (s - timeline_start) as usize;
            let si = s - clip_start + self.source_offset;
            for ch in 0..dest_channels {
                let v = map.sample(ch, src_channels, |sc| self.source.sample(sc, si));
                dest.add_sample(ch as usize, di, v * g);
            }
        }
    }
}
