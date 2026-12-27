use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProjectFileRequest {
    /// Create an untitled project. Save the current project first if it has unsaved changes.
    NewProject,
    /// Save the open project as a folder bundle without opening a chooser.
    SaveProject {
        /// Absolute path of the project folder itself. Use a new or empty folder, or the current
        /// project's own folder to update it. The parent directory must exist.
        folder: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub enum ProjectFileResponse {
    NewProject { name: String },
    SaveProject { folder: String },
}
