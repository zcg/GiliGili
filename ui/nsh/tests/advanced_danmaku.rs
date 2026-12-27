mod common;
use common::*;
use nsh_core::prelude::{Size, px};

#[test]
fn phone_hides_advanced_danmaku_block_toggle() -> Result<(), String> {
    let (_root, mut ui) = guest_with_device(false, false, true, true, Some(412))?;
    ui.set_viewport(Size {
        width: px(320.),
        height: px(640.),
    })
    .map_err(|e| e.to_string())?;
    ui.wait_for("id:nav-mine")?;
    ui.press("id:nav-mine")?;
    ui.press("id:mine-settings")?;
    ui.press("id:settings-viewing")?;
    ui.press("id:settings-cat-2")?;
    ui.wait_for("id:settings-danmaku")?;
    assert!(ui.screen().id("id:settings-dm-advanced").is_err());
    Ok(())
}
