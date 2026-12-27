mod common;
use common::*;
use nsh_core::prelude::{Size, point, px};
use nsh_testing::{DragOptions, Screen};

fn selected(screen: &Screen, id: &str) -> bool {
    screen.accessibility_state(id).is_ok_and(|a| a.selected)
}

fn visible(screen: &Screen, id: &str) -> bool {
    screen
        .layout(id)
        .ok()
        .flatten()
        .is_some_and(|l| !l.hidden && !l.clipped)
}

#[test]
fn phone_live_following_supports_portrait_landscape_keyboard_and_guest_prompt() -> Result<(), String>
{
    let (_private, mut ui) = guest_with_device(false, false, true, true, Some(412))?;
    ui.set_viewport(Size {
        width: px(390.),
        height: px(844.),
    })?;
    ui.wait_for("id:home-tab-live")?;
    ui.press("id:home-tab-live")?;
    ui.wait_for("id:live-tab-following")?;
    ui.wait_for("id:live-tab-hot")?;
    ui.wait_for("id:areas-open")?;
    assert!(selected(ui.screen(), "id:home-tab-live"));
    assert!(selected(ui.screen(), "id:live-tab-hot"));
    assert!(!selected(ui.screen(), "id:live-tab-following"));
    assert!(!selected(ui.screen(), "id:areas-open"));

    ui.set_viewport(Size {
        width: px(320.),
        height: px(660.),
    })?;
    for id in ["id:live-tab-following", "id:live-tab-hot", "id:areas-open"] {
        assert!(visible(ui.screen(), id), "{id}");
    }

    ui.press("id:live-tab-following")?;
    ui.wait_for("id:library-sign-in")?;
    assert!(ui.shows("登录后查看关注的直播"));
    assert!(ui.shows("登录主账号"));
    assert!(selected(ui.screen(), "id:live-tab-following"));
    assert!(!selected(ui.screen(), "id:live-tab-hot"));

    ui.press("text:登录主账号")?;
    ui.wait_for("id:login-send")?;
    ui.back()?;
    ui.wait_for("id:library-sign-in")?;
    assert!(selected(ui.screen(), "id:live-tab-following"));

    ui.press("id:areas-open")?;
    ui.wait_for("text:直播分区")?;
    ui.back()?;
    ui.wait_for("id:library-sign-in")?;
    assert!(selected(ui.screen(), "id:live-tab-following"));

    for action in ["up", "right", "ok", "left"] {
        key(&mut ui, action)?;
    }
    assert!(selected(ui.screen(), "id:live-tab-following"));
    assert!(selected(ui.screen(), "id:home-tab-live"));

    ui.set_viewport(Size {
        width: px(844.),
        height: px(390.),
    })?;
    ui.wait_for("id:side-rail")?;
    assert!(ui.screen().id("id:bottom-nav").is_err());
    assert!(selected(ui.screen(), "id:live-tab-following"));
    assert!(ui.shows("登录后查看关注的直播"));
    for id in ["id:live-tab-following", "id:live-tab-hot", "id:areas-open"] {
        assert!(visible(ui.screen(), id), "landscape {id}");
    }
    ui.press("id:areas-open")?;
    ui.wait_for("text:直播分区")?;
    ui.back()?;
    ui.wait_for("id:library-sign-in")?;
    assert!(selected(ui.screen(), "id:live-tab-following"));

    ui.set_viewport(Size {
        width: px(390.),
        height: px(844.),
    })?;
    ui.wait_for("id:bottom-nav")?;
    assert!(selected(ui.screen(), "id:live-tab-following"));

    ui.press("id:live-tab-hot")?;
    ui.press("id:live-tab-following")?;
    ui.wait_for("id:library-sign-in")?;
    assert!(selected(ui.screen(), "id:live-tab-following"));

    ui.drag(
        "id:videos",
        point(px(-156.), px(12.)),
        DragOptions::default(),
    )?;
    assert!(selected(ui.screen(), "id:home-tab-0"));

    ui.press("id:home-tab-live")?;
    ui.wait_for("id:live-tab-hot")?;
    ui.back()?;
    assert!(selected(ui.screen(), "id:home-tab-0"));
    Ok(())
}
