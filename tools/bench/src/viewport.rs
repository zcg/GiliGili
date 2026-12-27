use crate::local::WindowBounds;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
}

impl fmt::Display for Pixels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}×{} px", self.width, self.height)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Display {
    pub id: u32,
    pub index: usize,
    pub name: String,
    pub main: bool,
    pub physical_px: Option<Pixels>,
    pub backing_px: Pixels,
    pub bounds_pt: WindowBounds,
    pub work_area_pt: WindowBounds,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fullscreen_safe_area_pt: Option<WindowBounds>,
    pub scale: f64,
    pub refresh_hz: Option<f64>,
    pub max_refresh_hz: Option<f64>,
}
