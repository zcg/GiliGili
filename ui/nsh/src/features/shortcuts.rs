use super::*;
use crate::picker::{choice_header, choice_panel};
use mobile_client::preferences::keyboard;
use ui_model::shortcuts::{self, SecondaryModifier, Shortcut, ShortcutSpec};
use ui_nsh_widgets::{
    sheet::sheet_key,
    shortcuts::{Group, guide},
};

fn label((action, name, _): ShortcutSpec) -> &'static str {
    if action == Shortcut::Lock {
        "锁定或解锁全屏控件"
    } else {
        name
    }
}

fn secondary_modifier() -> SecondaryModifier {
    if try_os() == Some(nsh_core::platform::Os::Ios) {
        SecondaryModifier::Command
    } else {
        SecondaryModifier::Control
    }
}

fn modifier() -> &'static str {
    match secondary_modifier() {
        SecondaryModifier::Command => "Cmd",
        SecondaryModifier::Control => "Ctrl",
    }
}

fn display(key: &str) -> String {
    match key {
        "space" => "空格".into(),
        "right" => "→".into(),
        "left" => "←".into(),
        "shift-right" => "Shift + →".into(),
        _ => key
            .to_ascii_uppercase()
            .replace("SECONDARY-", &format!("{} + ", modifier()))
            .replace("CTRL-", "Ctrl + ")
            .replace("CMD-", "Cmd + ")
            .replace("SHIFT-", "Shift + "),
    }
}

fn available(shell: Shell, action: Shortcut) -> bool {
    match action {
        Shortcut::Theater
        | Shortcut::PlayerSidebar
        | Shortcut::ToggleSidebar
        | Shortcut::ComposeDanmaku
        | Shortcut::Like
        | Shortcut::Coin
        | Shortcut::Favorite
        | Shortcut::ToggleOwnerFollow
        | Shortcut::WatchLater => shell.policy_untracked().is_tablet(),
        Shortcut::Pip => shell.pip,
        Shortcut::AudioOnly => shell.online_audio,
        Shortcut::CopyTimeLink => shell.clipboard,
        _ => keyboard::spec(action).is_some(),
    }
}

pub(super) fn help(shell: Shell, close: impl Fn() + Copy + 'static) -> View {
    use shortcuts::app;
    let add = |group: &mut Group, spec: ShortcutSpec| {
        group.add(
            label(spec),
            spec.2.iter().map(|key| vec![display(key)]).collect(),
        );
    };
    let mut navigation = Group::new("应用与导航");
    for spec in [app::FIND, app::OPEN, app::REFRESH, app::SETTINGS, app::HELP] {
        add(&mut navigation, spec);
    }
    if available(shell, Shortcut::ToggleSidebar) {
        add(&mut navigation, app::TOGGLE_SIDEBAR);
    }
    let (primary, range) = if shell.family == UiFamily::LargeScreen {
        ("切换前五个侧栏入口", "1–5")
    } else {
        ("切换首页、动态和我的", "1–3")
    };
    navigation.add(primary, vec![vec![format!("{} + {range}", modifier())]]);
    navigation.add("打开投稿菜单", vec![vec!["长按 Enter".into()]]);
    navigation.add("逐层返回", vec![vec!["Esc".into()], vec!["Alt + ←".into()]]);
    navigation.add("播放位置", vec![vec!["0–9".into()]]);
    let mut groups = vec![navigation];
    for &(heading, specs) in shortcuts::PLAYER_GROUPS {
        let mut group = Group::new(heading);
        for &spec in specs {
            if matches!(
                spec.0,
                Shortcut::PlayPause | Shortcut::SeekBackward | Shortcut::SeekForward
            ) || available(shell, spec.0)
            {
                add(&mut group, keyboard::spec(spec.0).unwrap_or(spec));
            }
        }
        groups.push(group);
    }
    let focus = signal(0usize);
    let count = groups.iter().map(|g| g.rows.len()).sum();
    on_host_event("giligili.key", move |e| {
        if let Some(key) = e.as_str() {
            shell.note_key_event(key);
            sheet_key(key, focus, count, close, |_| close());
        }
    });
    on_back_press(move || {
        close();
        true
    });
    let ctx = shell.ui_ctx;
    let dismiss = move || {
        shell.note_touch_input();
        close();
    };
    choice_panel(
        ctx,
        "keys-help",
        move || count,
        choice_header(ctx, "键盘快捷键", dismiss),
        scroll()
            .flex_1()
            .on_scroll_drag_start(move |_: &Point<Points>| shell.note_touch_input())
            .child(view().p(px(12.)).child(guide(
                ctx,
                groups,
                move |i| shell.keys.get() && focus.get() == i,
                dismiss,
            ))),
        dismiss,
    )
}
