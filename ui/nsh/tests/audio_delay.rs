mod common;
use common::*;
use mobile_client::preferences::Preferences;
use nsh_core::prelude::{Size, px};
use std::time::Duration;

#[test]
fn tv_settings_audio_delay_persists_across_restarts_and_is_hidden_on_phone_and_tablet()
-> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    {
        let mut ui = guest_in(dir.path(), true, false, false, false, None)?;
        ui.wait_for("id:rail-settings")?;
        ui.press("id:rail-settings")?;
        ui.wait_for("id:settings-audio-delay")?;
        assert!(ui.shows("0 ms（同步）"));

        ui.press("id:settings-search")?;
        ui.wait_for("id:settings-query")?;
        ui.type_text("id:settings-query", "回音壁")?;
        ui.wait_for("id:find-settings-audio-delay")?;
        key(&mut ui, "back")?;

        ui.press("id:settings-audio-delay")?;
        ui.wait_for("id:choice-panel")?;
        for _ in 0..4 {
            key(&mut ui, "up")?;
        }
        key(&mut ui, "ok")?;
        ui.wait_for("text:已保存")?;
        ui.wait_until("audio delay persisted", Duration::from_secs(3), |_| {
            Preferences::load().is_ok_and(|p| p.audio_delay_ms == -100)
        })?;
        assert!(ui.shows("-100 ms"));
    }

    {
        let mut restarted = guest_in(dir.path(), true, false, false, false, None)?;
        restarted.wait_for("id:rail-settings")?;
        restarted.press("id:rail-settings")?;
        restarted.wait_for("id:settings-audio-delay")?;
        assert!(restarted.shows("-100 ms"));
        assert_eq!(
            Preferences::load().map_err(|_| "load")?.audio_delay_ms,
            -100
        );
    }

    {
        let mut tablet = guest_in(dir.path(), false, false, false, false, Some(800))?;
        tablet.wait_for("id:rail-settings")?;
        tablet.press("id:rail-settings")?;
        tablet.wait_for("id:settings-autoplay")?;
        assert!(tablet.screen().id("id:settings-audio-delay").is_err());
        tablet.press("id:settings-search")?;
        tablet.wait_for("id:settings-query")?;
        tablet.type_text("id:settings-query", "音画同步")?;
        tablet.wait_for("text:没有匹配的设置")?;
        assert!(tablet.screen().id("id:find-settings-audio-delay").is_err());
    }

    {
        let mut phone = guest_in(dir.path(), false, false, false, false, Some(412))?;
        phone.set_viewport(Size {
            width: px(412.),
            height: px(800.),
        })?;
        phone.wait_for("id:nav-mine")?;
        phone.press("id:nav-mine")?;
        phone.wait_for("id:mine-settings")?;
        phone.press("id:mine-settings")?;
        phone.wait_for("id:settings-autoplay")?;
        assert!(phone.screen().id("id:settings-audio-delay").is_err());
    }

    Ok(())
}
