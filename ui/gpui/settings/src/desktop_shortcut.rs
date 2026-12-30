use gpui_kit::{AnyElement, App, Task, component::Disableable, prelude::*};

#[cfg(unix)]
use platform::desktop::launchers as shortcut;
#[cfg(windows)]
use platform::desktop::shortcut;

use super::Section;
use crate::{local_data, ui::settings::settings_switch};

#[cfg(windows)]
pub(super) const TITLE: &str = "桌面图标";
#[cfg(unix)]
pub(super) const TITLE: &str = "终端命令";
#[cfg(windows)]
const HELP: &str = "";
#[cfg(target_os = "macos")]
const HELP: &str = "在 ~/.local/bin 创建 gili 和 giligili。若终端找不到命令，请在 ~/.zshrc 中加入 export PATH=\"$HOME/.local/bin:$PATH\"，再打开新终端。";
#[cfg(target_os = "linux")]
const HELP: &str =
    "在 ~/.local/bin 创建 gili 和 giligili。请将此目录加入 PATH。移动 AppImage 后重新开启即可修复。";

enum Status {
    Hidden,
    Ready(bool),
    Pending { checked: Option<bool>, _task: Task<()> },
    Failed { change: Option<bool>, message: String },
}

impl gpui_kit::Global for Status {}

pub(super) fn search_matches(query: &str) -> bool {
    #[cfg(unix)]
    let labels = ["giligili", "命令行", "path", "terminal"];
    #[cfg(windows)]
    let labels = [
        "添加到桌面",
        "从桌面移除",
        "桌面快捷方式",
        "添加桌面图标",
        "移除桌面图标",
    ];
    labels.iter().any(|label| label.contains(query))
}

pub(super) fn row(cx: &App) -> Option<super::SettingRow> {
    let row = |control: AnyElement| super::SettingRow::new(TITLE, control).help(HELP);
    let (present, busy) = match cx.try_global::<Status>() {
        None | Some(Status::Hidden) => return None,
        Some(Status::Ready(present)) => (*present, false),
        Some(Status::Pending { checked, .. }) => ((*checked)?, true),
        Some(Status::Failed { message, .. }) => {
            let retry = crate::controls::secondary_button("retry-desktop-shortcut")
                .label("重试")
                .on_click(move |_, _, cx| {
                    if let Some(Status::Failed { change, .. }) = cx.try_global::<Status>() {
                        refresh(*change, cx);
                    }
                });
            return Some(row(retry.into_any_element()).status(Some(message.clone().into_any_element())));
        }
    };
    let control = settings_switch("desktop-shortcut", TITLE, present, cx)
        .disabled(busy)
        .on_change(move |&checked, _, cx| {
            if let Some(Status::Ready(present)) = cx.try_global::<Status>()
                && checked != *present
            {
                refresh(Some(checked), cx);
            }
        });
    Some(row(control.into_any_element()))
}

fn refresh(change: Option<bool>, cx: &mut App) {
    let operation = match change {
        Some(true) => "启用",
        Some(false) => "停用",
        None => "读取",
    };
    let data = local_data(cx);
    let task = cx.spawn(async move |cx| {
        let result = cx
            .background_executor()
            .spawn(async move {
                #[cfg(unix)]
                if !shortcut::available() {
                    return Ok(None);
                }
                match change {
                    Some(enabled) => shortcut::set_present(enabled).map(Some),
                    None => shortcut::present().map(Some),
                }
            })
            .await;
        let status = match result {
            Ok(None) => Status::Hidden,
            Ok(Some(present)) => Status::Ready(present),
            Err(error) => {
                let operation = format!("无法{operation}{TITLE}");
                data.record_error(&operation, &error.to_string());
                Status::Failed { change, message: format!("{operation}。{error}") }
            }
        };
        cx.update(|cx| {
            cx.set_global(status);
            cx.refresh_windows();
        });
    });
    let checked = match cx.try_global::<Status>() {
        Some(Status::Ready(present)) => Some(*present),
        _ => change.map(|enabled| !enabled),
    };
    cx.set_global(Status::Pending { checked, _task: task });
    cx.refresh_windows();
}

pub(super) fn refresh_on_entry(section: Section, cx: &mut App) {
    match cx.try_global::<Status>() {
        None => refresh(None, cx),
        Some(Status::Hidden | Status::Ready(_) | Status::Failed { .. })
            if section == Section::General =>
        {
            refresh(None, cx)
        }
        _ => {}
    }
}
