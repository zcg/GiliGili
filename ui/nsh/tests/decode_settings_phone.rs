mod common;

use common::*;
use nsh_core::prelude::{Size, px};

#[test]
fn phone_hides_manual_decode_and_super_resolution_settings() -> Result<(), String> {
    let (_root, mut ui) = guest_with_device(false, false, false, false, Some(360))?;
    ui.set_viewport(Size {
        width: px(360.),
        height: px(740.),
    })?;
    ui.wait_for("text:我的")?;
    ui.press("text:我的")?;
    ui.wait_for("id:mine-settings")?;
    ui.press("id:mine-settings")?;
    ui.wait_for("id:settings-quality")?;
    assert!(ui.screen().id("id:settings-hardware-decode").is_err());
    assert!(ui.screen().id("id:settings-super-resolution").is_err());
    Ok(())
}
