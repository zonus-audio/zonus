//! Bringing other formats in: REAPER projects (`rpp` the syntax, `reaper` the reader) and Logic Pro
//! projects (`logic`) into an `ImportedSession` (`session`), and any session into a project
//! (`session_import`).

pub mod logic;
pub mod reaper;
pub mod rpp;
pub mod session;
pub mod session_import;
