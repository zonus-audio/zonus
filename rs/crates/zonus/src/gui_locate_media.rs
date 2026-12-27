//! Media a project came back without (C++ `MainComponent::reportMissingMedia` and
//! `locateMissingMedia`): said once, with the clips that reference it counted, and Locate... asks for
//! each file in turn -- one chooser per file, never a folder matched by name, which could relink the
//! wrong take without asking.
//!
//! A relink reads the picked file into the project's media under the name the boxes already carry,
//! so nothing that copies or undoes them has to know a relink happened, and the model's
//! `relink_media` says, in one undo step, that their audio came from the picked file (C++
//! `Project::relinkMedia`: the import first, so a file that will not load leaves the project as it
//! was).

use std::path::Path;

use zonus_app_core::import_flow::AUDIO_EXTENSIONS;
use zonus_ui_winit::{Alert, AlertLevel, FileDialog};

use super::{Host, ZonusApp};

impl ZonusApp {
    /// A project that came back without some of its audio says so, once, and offers to find it;
    /// `then` follows whatever is answered (the missing devices' report).
    pub(crate) fn report_missing_media(
        &mut self,
        host: &mut dyn Host,
        then: fn(&mut ZonusApp, &mut dyn Host),
    ) {
        let p = &self.session.project;
        let missing = p.missing_media();
        let Some(w) = self.main_window().filter(|_| !missing.is_empty()) else {
            return then(self, host);
        };
        let (n, clips) = (missing.len(), p.missing_media_clip_count());
        let text = format!(
            "{}\n\n{clips} clip{} reference them. They are drawn as placeholders in the \
             arrangement, and nothing has been deleted; the project is intact apart from the audio \
             itself.",
            missing.join("\n"),
            if clips == 1 { "" } else { "s" }
        );
        let title = format!("{n} media file{} not found", if n == 1 { "" } else { "s" });
        let alert = Alert::new(AlertLevel::Warning, title, text)
            .button("Locate...")
            .button("Later");
        if host.alert(w, &alert) == Some(0) {
            self.locate_missing_media(host, 0);
        }
        then(self, host);
    }

    /// Missing file `index` and those after it, each asked for in turn. Whatever happens to one --
    /// relinked, refused, or cancelled -- the next is asked for: asking again about the same file
    /// would be a loop the person cannot leave.
    fn locate_missing_media(&mut self, host: &mut dyn Host, mut index: usize) {
        while let Some(wanted) = self.session.project.missing_media().get(index).cloned() {
            let Some(w) = self.main_window() else {
                return;
            };
            let dialog = FileDialog::new()
                .title(format!("Locate \"{wanted}\""))
                .filter("Audio files", &AUDIO_EXTENSIONS);
            let picked = host.pick_files(w, &dialog).into_iter().next();
            let relinked = picked.is_some_and(|f| self.relink_missing(host, &wanted, &f) > 0);
            // A relinked file leaves the list, so the next one is at the same index.
            if !relinked {
                index += 1;
            }
        }
    }

    /// `picked`'s audio read into the project's media as `wanted`, and the boxes that name it told
    /// where it came from; how many were relinked. Nothing changes when it cannot be read.
    pub(crate) fn relink_missing(
        &mut self,
        host: &mut dyn Host,
        wanted: &str,
        picked: &Path,
    ) -> i32 {
        if !picked.is_file() {
            return 0;
        }
        let (media, peaks) = self.import_folders();
        let read_ahead = zonus_media::source::ReadAhead::start();
        let mut target = zonus_media::import::StreamTarget::new(media.clone(), &read_ahead);
        target.peaks_dir = Some(peaks);
        let rate = self.audio.rate();
        let Ok(imported) =
            zonus_media::import::import_file(picked, rate, Some(&target), &mut |_| {})
        else {
            return 0;
        };
        // Under the name the boxes carry, which no file in the folder had: it was missing.
        let Some(read) = imported.file.media else {
            return 0;
        };
        let to = media.join(wanted);
        if read != to && std::fs::rename(&read, &to).is_err() {
            let _ = std::fs::remove_file(&read);
            return 0;
        }
        let name = picked
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let relinked = (self.session.project).relink_media(wanted, &name, imported.source_rate);
        if relinked > 0 {
            // The clips have audio now: everything that shows them is drawn again.
            if let Err(e) = self.adopt_engine() {
                eprintln!("zonus: {e}");
            }
            self.refresh_arrangement(host.ui());
            self.show_title(host);
        }
        relinked
    }
}
