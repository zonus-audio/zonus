//! The playing devices' main-thread turn: CLAP's `request_callback` and timers run,
//! what each device said is collected, and its own editor's parameter moves are written to its box
//! by the model's capture (`Project::capture_device_edits`: a gesture one undo step, a hosted
//! burst one).

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_plugin_api::Notification;

use crate::live_callback::EngineHandle;

impl EngineHandle {
    /// Every playing device's main-thread turn, its editor's parameter moves captured into
    /// `project`, and every notification each said since, by device box -- for the app to route
    /// the rest (`EditorResized` to the device's window, `StateDirty` to the document's dirty
    /// mark). Restart requests reactivate the affected devices and rebuild graph compensation
    /// before processing resumes. A rebuild or the GUI can temporarily hold the device set.
    /// The app calls this on its idle ticks on the message thread.
    pub fn pump_devices(&mut self, project: &mut Project) -> Vec<(Uuid, Notification)> {
        let mut out = Vec::new();
        let mut edits = Vec::new();
        let mut latency_needs_rebuild = false;
        if let Some(mut set) = self.devices_mut() {
            for d in set.iter_mut() {
                let (notes, moved) = d.pump();
                latency_needs_rebuild |= d.latency_needs_rebuild();
                if !moved.is_empty() {
                    edits.push((d.device_box, moved));
                }
                out.extend(notes.into_iter().map(|n| (d.device_box, n)));
            }
        }
        for (device, moved) in edits {
            project.capture_device_edits(device, &moved);
        }
        self.pending_device_restarts
            .extend(out.iter().filter_map(|(id, note)| {
                matches!(note, Notification::RestartRequested).then_some(*id)
            }));
        let update = if !self.pending_device_restarts.is_empty() {
            self.apply_device_restarts(project)
        } else if latency_needs_rebuild {
            // A device can also reactivate during panic, independently of a restart request.
            self.rebuild(project).map(|_| ())
        } else {
            Ok(())
        };
        if let Err(error) = update {
            eprintln!("zonus: device latency update pending: {error}");
        }
        out
    }

    fn apply_device_restarts(&mut self, project: &mut Project) -> Result<(), String> {
        self.with_devices_paused(|handle| {
            {
                let mut sets = handle
                    .device_sets
                    .try_borrow_mut()
                    .map_err(|_| "The device set is in use.")?;
                let Some((_, devices)) = sets.last_mut() else {
                    return Ok(());
                };
                // SAFETY: the callback acknowledged the pause and will enter no device until
                // the new graph has been queued and the pause is released.
                unsafe { devices.reactivate(|id| handle.pending_device_restarts.contains(&id)) };
            }
            handle.rebuild(project)?;
            Ok(())
        })?;
        self.pending_device_restarts.clear();
        Ok(())
    }
}
