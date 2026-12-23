//! MediaCompressor's rules, without ffmpeg, pictures or windows: everything here is plain data in, plain data out.
pub mod config;
pub mod eta;
pub mod job;
pub mod kinds;
pub mod names;
pub mod profiles;
pub mod target;
pub mod text;

/// Folder name of the settings and the data (the same as 1.x's).
pub const APP_ID: &str = "MediaCompressor";
/// Versions before 1.0 used this folder name; their settings are taken over once.
pub const LEGACY_APP_ID: &str = "MedyaSikistirici";
