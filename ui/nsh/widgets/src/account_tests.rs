use crate::{
    login::*,
    shortcuts::*,
    test_support::{has_text as shows, press},
    tokens::ControlStyle,
};
use nsh_core::{ApproxTextEngine, Core, element::Root, prelude::*};

#[test]
fn qr_runs_preserve_quiet_zone_and_scale() -> Result<(), &'static str> {
    let mut pixels = vec![255; 58 * 58 * 4];
    for y in 8..10 {
        for x in 8..14 {
            let i = (y * 58 + x) * 4;
            pixels[i..i + 3].fill(0);
        }
    }
    let matrix = Matrix::from_rgba(58, 58, &pixels).ok_or("matrix")?;
    assert_eq!(matrix.modules(), 29);
    assert_eq!(matrix.size(204.), 203.);
    assert!(matrix.markup().contains("M4 4h3v1H4Z"));
    assert!(Matrix::from_rgba(58, 58, &pixels[1..]).is_none());
    Ok(())
}

#[test]
fn shortcuts_group_alternatives_without_splitting_chords() {
    let mut group = Group::new("播放");
    group.add("跳过", vec![vec!["Shift".into(), "→".into()]]);
    group.add("跳过", vec![vec!["S".into()]]);
    assert_eq!(group.rows.len(), 1);
    assert_eq!(group.rows[0].1, [vec!["Shift", "→"], vec!["S"]]);
}

#[component]
fn Challenge() -> impl IntoElement {
    let state = signal(Qr::Loading);
    let style = computed(ControlStyle::default);
    view()
        .child(qr_panel(
            style,
            move || state.get(),
            || 200.,
            || false,
            move || state.set(Qr::Loading),
        ))
        .child(
            view()
                .label("scan")
                .on_press(move || state.set(Qr::Scanned)),
        )
        .child(
            view()
                .label("expire")
                .on_press(move || state.set(Qr::Expired)),
        )
        .child(
            view()
                .label("fail")
                .on_press(move || state.set(Qr::Error("请求失败".into()))),
        )
}

#[test]
fn qr_confirmation_expiry_error_and_refresh_are_visible() -> Result<(), &'static str> {
    let mut core = Core::new(
        ApproxTextEngine,
        Size {
            width: px(360.),
            height: px(500.),
        },
    );
    core.mount_root(&Root::of::<Challenge>());
    let batch = core.commit().ok_or("render")?;
    assert!(shows(&batch, "正在生成登录二维码…"));
    for (event, message) in [
        ("scan", "已扫码，请在手机确认登录。"),
        ("expire", "二维码已过期，请重新生成。"),
        ("刷新二维码", "正在生成登录二维码…"),
        ("fail", "请求失败"),
    ] {
        assert!(shows(&press(&mut core, &batch, event)?, message));
    }
    Ok(())
}

#[test]
fn family_rows_omit_role_slots_and_switch_guest_and_members() {
    use crate::account::{Command, Manager, Profile, Role};
    use std::num::NonZeroU64;

    let alice = NonZeroU64::new(101).unwrap();
    let bob = NonZeroU64::new(202).unwrap();
    let manager = Manager {
        profiles: vec![
            Profile::new(alice, "Alice".into()),
            Profile::new(bob, "Bob".into()),
        ],
        roles: vec![
            Role {
                key: 0u8,
                label: "主账号",
                selected: Some(alice),
            },
            Role {
                key: 1u8,
                label: "观看记录",
                selected: Some(alice),
            },
        ],
    };
    let rows = manager.family_rows(None, true);
    assert!(!rows.iter().any(|r| matches!(r.command, Command::Scope(_))));
    assert!(matches!(rows[0].command, Command::Login));
    assert!(matches!(rows[1].command, Command::Select(None)));
    assert!(
        rows.iter()
            .any(|r| r.command == Command::Select(Some(alice)))
    );
    assert!(rows.iter().any(|r| r.command == Command::Select(Some(bob))));
    assert!(rows.iter().any(|r| r.command == Command::Remove(alice)));
}
