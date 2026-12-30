use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WindowSize {
    pub width_pt: u32,
    pub height_pt: u32,
}

impl WindowSize {
    pub const DEFAULT: Self = Self { width_pt: 1280, height_pt: 800 };

    pub fn bounds(self) -> WindowBounds {
        WindowBounds {
            x_pt: 64.0,
            y_pt: 96.0,
            width_pt: f64::from(self.width_pt),
            height_pt: f64::from(self.height_pt),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct WindowBounds {
    pub x_pt: f64,
    pub y_pt: f64,
    pub width_pt: f64,
    pub height_pt: f64,
}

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
