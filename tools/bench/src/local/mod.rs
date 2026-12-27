use serde::{Deserialize, Serialize};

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
