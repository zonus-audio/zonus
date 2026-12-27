//! The `clips` ops of the script runner: clips.

use zonus_box::Value;
use zonus_model::project::{ClipInput, ImportDestination, ImportedFile};

use super::*;

impl Runner {
    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_clips(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        match name {
            // --- clips ---
            "addClip" => {
                let t = self.track(op, "track")?;
                let input = ClipInput {
                    name: text(op, "name"),
                    start: i64_(op, "start"),
                    offset: i64_(op, "offset"),
                    length: i64_(op, "length"),
                    gain: if op.has_property("gain") {
                        num(op, "gain") as f32
                    } else {
                        1.0
                    },
                    source_rate: num(op, "sourceRate").max(0.0),
                    media: ram_media_name(),
                };
                let id = self.p.add_clip(t, &input, &text(op, "sourceFile"));
                if !id.is_nil() {
                    // The clip holds a buffer of offset + length samples (at least one).
                    let n = (input.offset + input.length).max(1);
                    self.p.note_media_length(&input.media, Some(n));
                }
                self.bind(op, id);
            }
            "importClipBatch" => {
                let mut files = Vec::new();
                for v in op.get("items").as_array().unwrap_or(&[]) {
                    let length = i64::from(v.get("length").to_int().max(1));
                    let media = ram_media_name();
                    self.p.note_media_length(&media, Some(length));
                    files.push(ImportedFile {
                        name: v.get("name").to_text(),
                        length,
                        source_file: v.get("sourceFile").to_text(),
                        source_rate: v.get("sourceRate").to_double(),
                        media,
                    });
                }
                let dest = match int(op, "dest") {
                    1 => ImportDestination::CompTakes,
                    2 => ImportDestination::Sequential,
                    _ => ImportDestination::NewTracks,
                };
                let target = if op.has_property("target") {
                    self.track(op, "target")?
                } else {
                    zonus_box::Uuid::nil()
                };
                let made = self
                    .p
                    .import_clip_batch(dest, target, i64_(op, "start"), &files);
                if let Some(&first) = made.clips.first() {
                    self.bind(op, first);
                }
            }
            "moveClip" => self
                .p
                .move_clip(self.box_arg(op, "clip")?, i64_(op, "start")),
            "moveClips" => {
                let cs = self.box_list(op, "clips")?;
                self.p
                    .move_clips(&cs, i64_(op, "delta"), i64_(op, "laneDelta"), &[]);
            }
            "trimClip" => {
                let c = self.box_arg(op, "clip")?;
                self.p
                    .trim_clip(c, i64_(op, "start"), i64_(op, "offset"), i64_(op, "length"));
            }
            "rollClipBoundary" => {
                let (l, r) = (self.box_arg(op, "left")?, self.box_arg(op, "right")?);
                self.p.roll_clip_boundary(l, r, i64_(op, "at"));
            }
            "setClipGain" => self
                .p
                .set_clip_gain(self.box_arg(op, "clip")?, num(op, "value") as f32),
            "setClipName" => self
                .p
                .set_clip_name(self.box_arg(op, "clip")?, &text(op, "name")),
            "setClipReversed" => self
                .p
                .set_clip_reversed(self.box_arg(op, "clip")?, flag(op, "value")),
            "setClipPhaseInvert" => self
                .p
                .set_clip_phase_invert(self.box_arg(op, "clip")?, flag(op, "value")),
            // Switching a loop OFF clamps the window to the source, which needs the runtime
            // clip; the Rust model leaves that to the engine (P2), so scripts only switch it on.
            "setClipLooped" => self
                .p
                .set_clip_looped(self.box_arg(op, "clip")?, flag(op, "value")),
            "setClipMuted" => self
                .p
                .set_clip_muted(self.box_arg(op, "clip")?, flag(op, "value")),
            "setClipColour" => self
                .p
                .set_clip_colour(self.box_arg(op, "clip")?, i64_(op, "argb") as u32),
            "setClipRating" => self
                .p
                .set_clip_rating(self.box_arg(op, "clip")?, int(op, "value")),
            "setClipChannelMode" => {
                let c = self.box_arg(op, "clip")?;
                self.p
                    .set_clip_channel_mode(c, int(op, "mode"), int(op, "channel"));
            }
            "setClipFadeIn" => {
                let c = self.box_arg(op, "clip")?;
                self.p
                    .set_clip_fade_in(c, i64_(op, "length"), int(op, "curve"));
            }
            "setClipFadeOut" => {
                let c = self.box_arg(op, "clip")?;
                self.p
                    .set_clip_fade_out(c, i64_(op, "length"), int(op, "curve"));
            }
            "removeFades" => self.p.remove_fades(self.box_arg(op, "box")?),
            "splitClip" => {
                let id = self.p.split_clip(self.box_arg(op, "clip")?, i64_(op, "at"));
                self.bind(op, id);
            }
            "removeClips" => {
                let cs = self.box_list(op, "clips")?;
                self.p.remove_clips(&cs, int(op, "ripple"));
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
