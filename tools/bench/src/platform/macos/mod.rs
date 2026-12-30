mod app;
pub mod capture;
pub mod chrome;
pub mod commands;
mod environment;
mod footprint;
pub mod geometry;
pub mod native;
pub mod observation;
pub mod presets;
mod processes;
mod windows;

pub use environment::{active_displays, doctor};
pub use processes::Session;
pub(crate) use processes::{identity, read_usage};
pub use windows::{prepare_home, verify_baseline_display};

pub struct Macos;
