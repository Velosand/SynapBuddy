//! Portable document and workspace model. No UI, platform, or account state.

pub mod markdown;
mod notebook;
pub mod rich;
pub use notebook::{Note, Notebook, NotebookError};
