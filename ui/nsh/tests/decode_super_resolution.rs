mod common;

use common::*;
use media_core::playback::HardwareDecode;
use mobile_client::preferences::{Preferences, SuperResolutionMode};

#[test]
fn tablet_exposes_decode_and_super_resolution_settings_and_persists_choices() -> Result<(), String>
{
    let (_root, mut ui) = guest_with_device(false, false, false, true, Some(800))?;
    ui.wait_for("id:rail-settings")?;
    ui.press("id:rail-settings")?;
    ui.wait_for("id:settings-viewing")?;
    ui.press("id:settings-viewing")?;
    wait_selected(&mut ui, "id:settings-hardware-decode-option-0")?;
    wait_selected(&mut ui, "id:settings-super-resolution-option-0")?;

    ui.press("id:settings-hardware-decode-option-2")?;
    wait_selected(&mut ui, "id:settings-hardware-decode-option-2")?;
    ui.press("id:settings-super-resolution-option-2")?;
    wait_selected(&mut ui, "id:settings-super-resolution-option-2")?;

    let saved = Preferences::load().map_err(|_| "load prefs")?;
    assert_eq!(saved.hardware_decode, HardwareDecode::Off);
    assert_eq!(saved.super_resolution, SuperResolutionMode::Quality);

    ui.press("id:settings-search")?;
    ui.type_text("id:settings-query", "Anime4K")?;
    ui.wait_for("id:find-settings-super-resolution")?;
    ui.press("id:find-settings-super-resolution")?;
    ui.press("id:settings-super-resolution-option-1")?;
    wait_selected(&mut ui, "id:settings-super-resolution-option-1")?;
    assert_eq!(
        Preferences::load()
            .map_err(|_| "load updated sr")?
            .super_resolution,
        SuperResolutionMode::Performance
    );
    Ok(())
}
