mod app;
pub mod native;
pub mod observation;
pub mod commands;
pub mod capture;
mod environment;
mod footprint;
mod processes;
mod windows;

pub use environment::{active_displays, doctor};
pub use processes::Session;
pub(crate) use processes::{identity, read_usage};
pub use windows::{prepare_home, verify_baseline_display};

pub struct Macos;
