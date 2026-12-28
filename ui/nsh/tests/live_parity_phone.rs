mod common;
use common::*;
use nsh_core::prelude::px;
use std::time::Duration;

#[test]
fn phone_live_exposes_interaction_bar_and_audio_only_toggle() -> Result<(), &'static str> {
    let (_private, mut ui) = guest_with_device(false, false, true, false, Some(390))?;
    ui.set_viewport(nsh_core::prelude::Size {
        width: px(390.),
        height: px(844.),
    })
    .map_err(|_| "viewport")?;
    expect(&mut ui, "id:rail-home")?;
    ui.answer_dialogs_myself();
    ui.send_url_scheme("https://live.bilibili.com/42");
    ui.wait_until("live offer", Duration::from_secs(5), |s| {
        !s.dialogs().is_empty()
    })
    .map_err(|_| "live link dialog")?;
    ui.answer_dialog(nsh_testing::DialogAnswer::Press("打开".into()))
        .map_err(|_| "accept live link")?;
    expect(&mut ui, "id:live-room")?;

    expect(&mut ui, "id:live-interaction-bar")?;
    expect(&mut ui, "id:live-like")?;
    expect(&mut ui, "id:live-medals-open")?;
    expect(&mut ui, "id:live-shields-open")?;
    ui.press("id:live-listen").map_err(|_| "listen")?;
    expect(&mut ui, "id:live-audio-only")?;
    expect(&mut ui, "id:live-input")?;
    ui.press("id:live-listen").map_err(|_| "watch")?;
    ui.wait_until("video restored", Duration::from_secs(3), |s| {
        s.id("id:live-audio-only").is_err()
    })
    .map_err(|_| "quick listen did not close")?;

    ui.press("id:live-more").map_err(|_| "more")?;
    expect(&mut ui, "id:live-more-audio-only")?;
    ui.press("id:live-more-audio-only")
        .map_err(|_| "enable audio only")?;
    expect(&mut ui, "id:live-audio-only")?;
    expect(&mut ui, "id:live-restore-video")?;
    ui.press("id:live-restore-video")
        .map_err(|_| "restore video")?;
    ui.wait_until("phone video restored", Duration::from_secs(3), |s| {
        s.id("id:live-audio-only").is_err()
    })
    .map_err(|_| "phone audio only did not close")?;
    Ok(())
}
