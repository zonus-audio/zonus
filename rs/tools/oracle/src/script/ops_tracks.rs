//! The `tracks` ops of the script runner: tracks and the project-wide settings.

use zonus_box::Value;
use zonus_model::plugin::PluginRef;
use zonus_model::schema::key;

use super::*;

impl Runner {
    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_tracks(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        match name {
            // --- tracks ---
            "addTrack" => {
                let parent = self.box_arg(op, "parent")?;
                let id = self.p.add_track(&text(op, "name"), parent);
                self.bind(op, id);
            }
            "addVcaTrack" => {
                let id = self.p.add_vca_track(&text(op, "name"));
                self.bind(op, id);
            }
            "addInstrumentTrack" => {
                let id = self.p.add_instrument_track(
                    &PluginRef::from_value(op.get("plugin")).unwrap_or_default(),
                );
                self.bind(op, id);
            }
            "ensureMasterTrack" => {
                self.p.ensure_master_track();
                if let Some(m) = self.p.master_track() {
                    self.bind(op, m);
                }
            }
            "setTrackName" => self
                .p
                .set_track_name(self.track(op, "track")?, &text(op, "name")),
            "setTrackGain" => self
                .p
                .set_track_gain(self.track(op, "track")?, num(op, "value") as f32),
            "setTrackPan" => self
                .p
                .set_track_pan(self.track(op, "track")?, num(op, "value") as f32),
            "setTrackWidth" => self
                .p
                .set_track_width(self.track(op, "track")?, num(op, "value") as f32),
            "setTrackMuted" => self
                .p
                .set_track_muted(self.track(op, "track")?, flag(op, "value")),
            "setTrackSoloed" => self
                .p
                .set_track_soloed(self.track(op, "track")?, flag(op, "value")),
            "setTrackSoloSafe" => self
                .p
                .set_track_solo_safe(self.track(op, "track")?, flag(op, "value")),
            "setTrackSoloExclusive" => self.p.set_track_solo_exclusive(self.track(op, "track")?),
            "setTrackArmed" => self
                .p
                .set_track_armed(self.track(op, "track")?, flag(op, "value")),
            "setTrackMonitoring" => self
                .p
                .set_track_monitoring(self.track(op, "track")?, flag(op, "value")),
            "setTrackPhaseInvert" => self
                .p
                .set_track_phase_invert(self.track(op, "track")?, flag(op, "value")),
            "setTrackFrozen" => self
                .p
                .set_track_frozen(self.track(op, "track")?, flag(op, "value")),
            "setTrackColour" => self
                .p
                .set_track_colour(self.track(op, "track")?, i64_(op, "argb") as u32),
            "setTracksColour" => {
                let ts = self.tracks(op, "tracks")?;
                self.p.set_tracks_colour(&ts, i64_(op, "argb") as u32);
            }
            "setTrackChannels" => self
                .p
                .set_track_channels(self.track(op, "track")?, int(op, "channels")),
            "setTrackParent" => {
                let parent = self.box_arg(op, "parent")?;
                self.p.set_track_parent(self.track(op, "track")?, parent);
            }
            "setMasterSend" => self
                .p
                .set_master_send(self.track(op, "track")?, flag(op, "value")),
            "setTrackMidiSource" => self
                .p
                .set_track_midi_source(self.track(op, "track")?, &text(op, "name")),
            "setTrackParentMapping" => {
                let t = self.track(op, "track")?;
                self.p.set_track_parent_mapping(
                    t,
                    int(op, "src"),
                    int(op, "count"),
                    int(op, "dst"),
                    flag(op, "feed"),
                );
            }
            "assignToVca" => {
                let vca = self.box_arg(op, "vca")?;
                self.p.assign_to_vca(self.track(op, "track")?, vca);
            }
            "removeFromVca" => {
                let vca = self.box_arg(op, "vca")?;
                self.p.remove_from_vca(self.track(op, "track")?, vca);
            }
            "removeFromAllVcas" => self.p.remove_from_all_vcas(self.track(op, "track")?),
            "coalesceVca" => self.p.coalesce_vca(self.track(op, "vca")?),
            "moveTrack" => self
                .p
                .move_track(self.track(op, "track")?, i64_(op, "index")),
            "moveTrackTo" => {
                let parent = self.box_arg(op, "parent")?;
                self.p
                    .move_track_to(self.track(op, "track")?, i64_(op, "index"), parent);
            }
            "removeTrack" => self.p.remove_track(self.track(op, "track")?),
            "duplicateTrack" => {
                let t = self.track(op, "track")?;
                let id = self.p.duplicate_track(t);
                self.bind(op, id);
            }
            "removeTracks" => {
                let ts = self.tracks(op, "tracks")?;
                self.p.remove_tracks(&ts);
            }
            // --- project-wide ---
            "setPanLaw" => self.p.set_pan_law(int(op, "value")),
            "setCompXfadeMs" => self.p.set_comp_xfade_ms(num(op, "value")),
            "setCompXfadeCurve" => self.p.set_comp_xfade_curve(int(op, "value")),
            "setSampleRate" => self.p.set_sample_rate(num(op, "value")),
            "setRecordBitDepth" => self.p.set_record_bit_depth(int(op, "value")),
            "setMasterOutputBusName" => self.p.set_master_output_bus_name(&text(op, "name")),
            "registerMediaSource" => self
                .p
                .register_media_source(&text(op, "file"), num(op, "rate")),
            "removeMediaSource" => self.p.remove_media_source(&text(op, "file")),
            "relinkMedia" => {
                // C++ imports a silent file named `file` at `rate`; only its name and rate reach
                // the document, and the graph half is what the model does.
                let old = if op.has_property("clip") {
                    let c = self.box_arg(op, "clip")?;
                    self.p
                        .graph()
                        .get_box(c)
                        .map(|b| b.get(key::MEDIA).to_text())
                        .unwrap_or_default()
                } else {
                    text(op, "media")
                };
                self.p
                    .relink_media(&old, &text(op, "file"), num(op, "rate"));
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
