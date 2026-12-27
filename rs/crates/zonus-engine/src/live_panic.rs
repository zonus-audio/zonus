//! Panic (C++ `AudioEngine::panic`, ⇧Esc): stop, and silence everything that may still be
//! sounding -- every chain's tails, the de-clicker's ramp, the audition, and the external synths
//! the app cannot silence by resetting its own state.

use crate::live_callback::{Command, EngineHandle};

impl EngineHandle {
    /// Stops the transport and the audition, sends all notes off to every open MIDI output, and
    /// has the audio thread put every track's DSP and FX tails back to silence and reset the
    /// output de-clicker at its next block (the same reset an offline render does at both ends).
    /// Err only when the command queue is full; the rest is done by then. Message thread.
    pub fn panic(&mut self) -> Result<(), String> {
        self.transport().stop();
        self.preview_state().stop();
        self.panic_midi_outputs();
        self.send(Command::ResetState)?;
        self.reactivate_devices();
        Ok(())
    }

    /// Every playing device deactivated and activated again to silence it: a `reset` clears the engine's own buffers but not what a plug-in keeps -- the Zonus
    /// devices do nothing on a reset, and a VST3, an LV2 or a JSFX plug-in is not reset at all --
    /// so a reverb or a delay rang on after a panic (the person's report, 2026-10-26). The callback
    /// is told to process no device and says when it has stopped; only then are the processors
    /// replaced, and the callback is let go again. Without a running callback (no device, a stopped
    /// stream) nothing plays and nothing is touched. Message thread; waits at most `WAIT`.
    fn reactivate_devices(&mut self) {
        let _ = self.with_devices_paused(|handle| {
            let mut sets = handle.device_sets.borrow_mut();
            if let Some((_, playing)) = sets.last_mut() {
                // SAFETY: the callback acknowledged the pause and enters no devices until this
                // closure returns.
                let failed = unsafe { playing.reactivate(|_| true) };
                if failed > 0 {
                    eprintln!("zonus: {failed} device(s) play silence until the next rebuild");
                }
            }
            Ok(())
        });
    }

    /// The callback has left render-ahead and will enter no devices until the operation returns.
    pub(crate) fn with_devices_paused(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        const WAIT: std::time::Duration = std::time::Duration::from_millis(500);
        let id = self.next_pause;
        self.next_pause += 1;
        self.send(Command::PauseDevices(true, id))?;
        let deadline = std::time::Instant::now() + WAIT;
        while self.paused_ack != Some(id) && std::time::Instant::now() < deadline {
            self.collect();
            if self.paused_ack != Some(id) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        let result = if self.paused_ack == Some(id) {
            operation(self)
        } else {
            Err("The audio callback did not acknowledge the device pause.".into())
        };
        let resume = self.send(Command::PauseDevices(false, id));
        result.and(resume)
    }
}
