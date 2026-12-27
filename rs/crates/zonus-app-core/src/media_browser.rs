//! The Browser's Project Media tab (C++ `MediaBrowser`): the pool of every source the project
//! refers to, with how many clips use each and whether its file is gone; a row's menu reveals it,
//! selects the clips using it, or removes it when nothing does; a double click imports it again.

use std::path::PathBuf;

use zonus_box::Uuid;
use zonus_model::project::{MediaPoolRow, Project};

use crate::menu_rows::{MenuRow, item_if};

/// What a row's menu asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaChoice {
    Reveal(PathBuf),
    /// The clips using the source, to select.
    SelectClips(Vec<Uuid>),
    /// Removed from the project (one undo step).
    Remove,
}

const REVEAL: u32 = 0xF350_0001;
const SELECT: u32 = 0xF350_0002;
const REMOVE: u32 = 0xF350_0003;

#[derive(Default)]
pub struct MediaBrowser {
    rows: Vec<MediaPoolRow>,
    selected: Option<usize>,
}

impl MediaBrowser {
    /// The pool read again from `project` (on a change, and when the tab is shown).
    pub fn refresh(&mut self, project: &Project) {
        let keep = self.selected_row().map(|r| r.source_file.clone());
        self.rows = project.media_pool();
        self.selected = keep.and_then(|k| self.rows.iter().position(|r| r.source_file == k));
    }

    pub fn rows(&self) -> &[MediaPoolRow] {
        &self.rows
    }

    pub fn empty_hint(&self) -> Option<&'static str> {
        self.rows
            .is_empty()
            .then_some("No media in this project yet.")
    }

    /// What a row says on its right: "missing", or how many clips use it.
    pub fn badge(row: &MediaPoolRow) -> String {
        if row.missing {
            "missing".into()
        } else {
            format!("{}\u{d7}", row.usage_count)
        }
    }

    pub fn select(&mut self, row: usize) {
        if row < self.rows.len() {
            self.selected = Some(row);
        }
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    fn selected_row(&self) -> Option<&MediaPoolRow> {
        self.rows.get(self.selected?)
    }

    /// The selected source's file, to audition or to drag.
    pub fn audition_path(&self) -> Option<PathBuf> {
        let r = self.selected_row()?;
        (!r.source_file.is_empty()).then(|| PathBuf::from(&r.source_file))
    }

    /// What a drag carries: the source's file, if it is still there.
    pub fn drag_path(&self) -> Option<PathBuf> {
        self.audition_path().filter(|p| p.is_file())
    }

    /// A double click on `row`: its source imported again.
    pub fn activate(&mut self, row: usize) -> Option<PathBuf> {
        self.select(row);
        self.audition_path()
    }

    /// `row`'s menu: what can be done with it is enabled.
    pub fn row_menu(&self, row: usize) -> Vec<MenuRow> {
        let Some(r) = self.rows.get(row) else {
            return Vec::new();
        };
        vec![
            item_if(
                REVEAL,
                "Reveal in Finder",
                PathBuf::from(&r.source_file).exists(),
            ),
            item_if(SELECT, "Select clips using this", r.usage_count > 0),
            item_if(REMOVE, "Remove if unused", r.usage_count == 0),
        ]
    }

    /// What item `id` of `row`'s menu asks for.
    pub fn row_choice(&self, project: &Project, row: usize, id: u32) -> Option<MediaChoice> {
        let r = self.rows.get(row)?;
        match id {
            REVEAL => Some(MediaChoice::Reveal(PathBuf::from(&r.source_file))),
            SELECT => Some(MediaChoice::SelectClips(
                project.clips_using_source(&r.source_file),
            )),
            REMOVE => Some(MediaChoice::Remove),
            _ => None,
        }
    }

    /// `row`'s source removed from the project when nothing uses it.
    pub fn remove(&mut self, project: &mut Project, row: usize) -> bool {
        let Some(r) = self.rows.get(row) else {
            return false;
        };
        if r.usage_count > 0 {
            return false;
        }
        project.remove_media_source(&r.source_file.clone());
        self.refresh(project);
        true
    }
}
