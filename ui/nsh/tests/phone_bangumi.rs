mod common;

use common::*;
use nsh_core::prelude::{Size, px};

#[test]
fn phone_portrait_and_shortwide_browse_bangumi_and_film_follows_by_status() -> Result<(), String> {
    let (_root, mut ui) = guest_with_device(false, false, true, true, Some(320))?;
    ui.set_viewport(Size {
        width: px(320.),
        height: px(740.),
    })?;
    expect(&mut ui, "id:home-tab-5")?;

    for (tab, follow_label, index_label, sign_in_prompt, last_index) in [
        (
            "id:home-tab-5",
            "我的追番",
            "分类索引",
            "登录后查看我的追番",
            3,
        ),
        (
            "id:home-tab-6",
            "我的追剧",
            "影视索引",
            "登录后查看我的追剧",
            2,
        ),
    ] {
        ui.press(tab)?;
        ui.wait_for("id:channel-bar")?;
        ui.wait_for("id:channel-option-1")?;
        assert!(ui.shows("精选") && ui.shows(follow_label) && ui.shows(index_label));
        assert!(
            ui.screen()
                .accessibility_state("id:channel-option-0")?
                .selected
        );
        assert!(ui.screen().id("id:follow-status-bar").is_err());

        for i in 0..=last_index {
            let id = format!("id:channel-option-{i}");
            let cell = ui.screen().layout(&id)?.ok_or(id)?;
            assert!(!cell.hidden);
        }

        ui.set_viewport(Size {
            width: px(390.),
            height: px(844.),
        })?;
        ui.wait_for("id:channel-option-1")?;
        for i in 0..=last_index {
            let id = format!("id:channel-option-{i}");
            let cell = ui.screen().layout(&id)?.ok_or(id)?;
            assert!(!cell.hidden && !cell.clipped);
        }
        ui.set_viewport(Size {
            width: px(320.),
            height: px(740.),
        })?;
        ui.wait_for("id:channel-option-1")?;

        ui.press("id:channel-option-1")?;
        ui.wait_for("id:follow-status-bar")?;
        assert!(
            ui.screen()
                .accessibility_state("id:channel-option-1")?
                .selected
        );
        for (i, label) in ["全部", "想看", "在看", "已看"].into_iter().enumerate() {
            let id = format!("id:follow-{i}");
            ui.wait_for(&id)?;
            assert!(ui.shows(label));
        }
        assert!(ui.screen().accessibility_state("id:follow-0")?.selected);
        ui.wait_for("id:library-sign-in")?;
        assert!(ui.shows(sign_in_prompt) && ui.shows("登录主账号"));

        ui.press("id:follow-1")?;
        assert!(ui.screen().accessibility_state("id:follow-1")?.selected);
        assert!(ui.screen().id("id:choices").is_err());

        ui.press("id:follow-2")?;
        assert!(ui.screen().accessibility_state("id:follow-2")?.selected);

        ui.press("id:follow-3")?;
        assert!(ui.screen().accessibility_state("id:follow-3")?.selected);

        key(&mut ui, "menu")?;
        assert!(ui.screen().id("id:choices").is_err());

        ui.set_viewport(Size {
            width: px(844.),
            height: px(390.),
        })?;
        ui.wait_for("id:follow-status-bar")?;
        let channel_h = ui
            .screen()
            .layout("id:channel-bar")?
            .unwrap()
            .bounds
            .size
            .height
            .0;
        let status_h = ui
            .screen()
            .layout("id:follow-status-bar")?
            .unwrap()
            .bounds
            .size
            .height
            .0;
        assert!((channel_h - 44.).abs() < 2.);
        assert!((status_h - 38.).abs() < 2.);
        assert!(ui.screen().accessibility_state("id:follow-3")?.selected);
        assert!(ui.shows(sign_in_prompt));

        ui.back()?;
        ui.wait_for("id:channel-option-0")?;
        assert!(
            ui.screen()
                .accessibility_state("id:channel-option-0")?
                .selected
        );
        assert!(ui.screen().id("id:follow-status-bar").is_err());

        ui.set_viewport(Size {
            width: px(320.),
            height: px(740.),
        })?;
    }
    Ok(())
}
