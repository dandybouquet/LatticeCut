//! LatticeCut core: the device-independent half of the app.
//!
//! - [`project`] — pieces, groups and attachments; layouts placing copies on mats
//! - [`import`] — SVG import and color-based mat assignment
//! - [`job`] — device-independent cut jobs for one mat
//! - [`file`] — reading and writing `.lcut` projects (JSON) and config (TOML)
//! - [`settings`] — app settings, material presets and the cut-settings cascade
//! - [`geometry`] — transforms
//! - [`color`] — RGB colors
//!
//! Units are inches throughout, with the y axis pointing down. Nothing in this
//! crate may refer to a specific machine; that belongs in a driver plugin.

pub mod alignment;
pub mod color;
pub mod file;
pub mod geometry;
pub mod import;
pub mod job;
mod mask;
pub mod project;
pub mod settings;

pub use color::Color;
pub use file::FileError;
pub use geometry::Transform;
pub use import::{
    import_svg, import_svg_in, import_svg_with, ImportError, ImportReport, ImportedSvg, LabelRules,
};
pub use job::{build_job, JobError};
pub use project::{
    new_id, Action, Group, Instance, Layout, Mat, MatSymmetry, Node, Piece, PieceImage, Project,
};
pub use settings::{
    AppSettings, ConfigDir, CutSettings, CutSettingsOverride, ImportRegexes, ImportSettings,
    MaterialLibrary, MaterialPreset, PrintOffsets, SavedDevice, DEFAULT_MARGIN, DEFAULT_PAPER,
};
