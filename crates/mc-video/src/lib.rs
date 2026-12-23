//! Videos and sounds, through ffmpeg.
pub mod command;
pub mod encoders;
pub mod ffmpeg;
pub mod job;
pub mod moving;
pub mod preview;
pub mod probe;
pub mod proc;
pub mod smart;
pub mod sound;

pub use encoders::{Encoders, Family};
pub use probe::{Info, Tools, probe};
pub use proc::{Control, Fail};
