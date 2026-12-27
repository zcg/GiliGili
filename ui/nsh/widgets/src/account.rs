use crate::{
    controls::grouped_row,
    focus::focus_chrome,
    icons::{self, icon},
    sheet::option_row,
    tokens::{self, ControlContext},
};
use nsh_core::prelude::*;
use std::num::NonZeroU64;

pub type Identity = Option<NonZeroU64>;
const GUEST: &str = "游客模式";

#[derive(Clone, PartialEq)]
pub struct Profile {
    pub uid: NonZeroU64,
    pub name: String,
    pub status: Option<String>,
}

impl Profile {
    pub fn new(uid: NonZeroU64, name: String) -> Self {
        Self {
            uid,
            name,
            status: None,
        }
    }

    pub fn with_status(mut self, status: Option<String>) -> Self {
        self.status = status;
        self
    }
}

#[derive(Clone, PartialEq)]
pub struct Role<P> {
    pub key: P,
    pub label: &'static str,
    pub selected: Identity,
}

#[derive(Clone, PartialEq)]
pub struct Manager<P> {
    pub profiles: Vec<Profile>,
    pub roles: Vec<Role<P>>,
}

fn note(value: impl IntoReactive<SharedString>) -> impl IntoElement {
    text(value).text_size(px(12.)).text_color(tokens::MUTED)
}

fn avatar(size: f32) -> View {
    view()
        .size(px(size))
        .flex_none()
        .rounded(px(size / 2.))
        .overflow_hidden()
        .items_center()
        .justify_center()
        .bg(tokens::SELECTION)
        .child(icon(icons::PROFILE, size * 0.7, || tokens::MUTED.rgba()))
}

fn choice(
    ctx: Memo<impl ControlContext>,
    name: String,
    uid: NonZeroU64,
    selected: bool,
    focused: impl Fn() -> bool + Copy + 'static,
    enabled: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    let row = view()
        .w_full()
        .flex_row()
        .items_center()
        .min_h(move || px(ctx.get().controls().sheet_row_height))
        .py(px(4.))
        .gap(px(8.))
        .px(px(8.))
        .role(AccessibilityRole::Button)
        .focusable(true)
        .label(name.clone())
        .disabled(move || !enabled())
        .accessibility_state(move || AccessibilityState {
            selected,
            disabled: !enabled(),
            ..Default::default()
        })
        .on_press(move || {
            if enabled() {
                press()
            }
        })
        .child(avatar(26.))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .child(
                    text(name)
                        .number_of_lines(1)
                        .text_color(tokens::INK)
                        .text_size(move || px(ctx.get().controls().typography.body)),
                )
                .child(note(format!("UID {uid}"))),
        )
        .children(selected.then(|| icon(icons::DONE, 16., || tokens::ACCENT.rgba())));
    focus_chrome(row, ctx, focused, move || selected, tokens::radius::SM)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Command<P> {
    Login,
    AuthorizeDevice,
    Scope(Option<P>),
    Select(Identity),
    CheckSession(NonZeroU64),
    Remove(NonZeroU64),
    ConfirmLocalRemove(NonZeroU64),
    ConfirmCloudLogout(NonZeroU64),
}

#[derive(Clone)]
pub struct Row<P> {
    pub command: Command<P>,
    label: String,
    detail: String,
    selected: bool,
}

impl<P: Copy + Eq + 'static> Manager<P> {
    fn label(&self, uid: Identity) -> String {
        match uid {
            None => GUEST.to_owned(),
            Some(uid) => self
                .profiles
                .iter()
                .find(|p| p.uid == uid)
                .map_or_else(|| format!("UID {uid}"), |p| p.name.clone()),
        }
    }

    pub fn rows(
        &self,
        scope: Option<P>,
        remove: Identity,
        large: bool,
        loaded: bool,
        target: Option<&str>,
        can_authorize: bool,
    ) -> Vec<Row<P>> {
        let empty = loaded && self.profiles.is_empty();
        let mut rows = vec![Row {
            label: if empty {
                "登录哔哩哔哩"
            } else {
                "添加账号"
            }
            .into(),
            detail: match (large, empty) {
                (true, true) => "添加账号后可分场景指定账号，首次登录用于所有用途".into(),
                (_, true) => "首次登录用于所有用途".into(),
                _ => target.map_or_else(String::new, |label| format!("登录后用于「{label}」")),
            },
            command: Command::Login,
            selected: false,
        }];
        if can_authorize && loaded && !empty {
            rows.push(Row {
                label: "扫码授权其他设备".into(),
                detail: "扫描桌面端、TV 或网页的登录二维码".into(),
                command: Command::AuthorizeDevice,
                selected: false,
            });
        }
        if large && empty {
            return rows;
        }
        rows.push(Row {
            label: "所有用途".into(),
            detail: String::new(),
            command: Command::Scope(None),
            selected: scope.is_none(),
        });
        for role in &self.roles {
            rows.push(Row {
                label: role.label.into(),
                detail: if loaded {
                    self.label(role.selected)
                } else {
                    "正在读取".into()
                },
                command: Command::Scope(Some(role.key)),
                selected: scope == Some(role.key),
            });
        }
        let selected = |uid: Identity| {
            loaded
                && match scope {
                    Some(key) => self.roles.iter().any(|r| r.key == key && r.selected == uid),
                    None => !self.roles.is_empty() && self.roles.iter().all(|r| r.selected == uid),
                }
        };
        rows.push(Row {
            label: GUEST.into(),
            detail: "仅切换所选用途，保留已登录账号".into(),
            command: Command::Select(None),
            selected: selected(None),
        });
        for profile in &self.profiles {
            let uid = profile.uid;
            let confirm = remove == Some(uid);
            rows.push(Row {
                command: Command::Select(Some(uid)),
                selected: selected(Some(uid)),
                label: profile.name.clone(),
                detail: String::new(),
            });
            rows.push(Row {
                label: "检查会话".into(),
                detail: profile
                    .status
                    .clone()
                    .unwrap_or_else(|| format!("检查 {} 的当前登录状态", profile.name)),
                command: Command::CheckSession(uid),
                selected: false,
            });
            if confirm {
                rows.push(Row {
                    label: "仅移除本机凭据".into(),
                    detail: format!(
                        "仅删除 {} 的本机凭据，相关用途切换到游客模式。",
                        profile.name
                    ),
                    command: Command::ConfirmLocalRemove(uid),
                    selected: true,
                });
                rows.push(Row {
                    label: "同步云端登出".into(),
                    detail: format!("注销 {} 的哔哩哔哩登录会话并移除本机凭据。", profile.name),
                    command: Command::ConfirmCloudLogout(uid),
                    selected: true,
                });
            } else {
                rows.push(Row {
                    label: format!("移除或登出 {}", profile.name),
                    detail: "可选择仅移除本机凭据或同步云端登出".into(),
                    command: Command::Remove(uid),
                    selected: false,
                });
            }
        }
        rows
    }

    pub fn family_rows(&self, remove: Identity, loaded: bool) -> Vec<Row<P>> {
        let empty = loaded && self.profiles.is_empty();
        let selected = |uid: Identity| {
            loaded && !self.roles.is_empty() && self.roles.iter().all(|r| r.selected == uid)
        };
        let mut rows = vec![
            Row {
                label: if empty {
                    "扫码登录哔哩哔哩"
                } else {
                    "扫码添加家庭成员"
                }
                .into(),
                detail: "使用手机哔哩哔哩扫码登录，随时切换成员或游客".into(),
                command: Command::Login,
                selected: false,
            },
            Row {
                label: GUEST.into(),
                detail: "不登录浏览公开内容，保留已保存的家庭成员".into(),
                command: Command::Select(None),
                selected: selected(None),
            },
        ];
        for profile in &self.profiles {
            let uid = profile.uid;
            let confirm = remove == Some(uid);
            rows.push(Row {
                command: Command::Select(Some(uid)),
                selected: selected(Some(uid)),
                label: profile.name.clone(),
                detail: String::new(),
            });
            rows.push(Row {
                label: format!(
                    "{} {}",
                    if confirm {
                        "确认从本机移除"
                    } else {
                        "从本机移除"
                    },
                    profile.name
                ),
                detail: if confirm {
                    "删除本机凭据，若正在使用将切回游客模式。".into()
                } else {
                    String::new()
                },
                command: if confirm {
                    Command::ConfirmLocalRemove(uid)
                } else {
                    Command::Remove(uid)
                },
                selected: confirm,
            });
        }
        rows
    }
}

impl<P: Copy + 'static> Row<P> {
    pub fn view(
        self,
        ctx: Memo<impl ControlContext>,
        large: bool,
        focused: impl Fn() -> bool + Copy + 'static,
        enabled: impl Fn() -> bool + Copy + 'static,
        press: impl Fn() + Copy + 'static,
    ) -> View {
        match self.command {
            Command::Select(Some(uid)) => {
                choice(ctx, self.label, uid, self.selected, focused, enabled, press)
            }
            Command::Scope(_) | Command::Select(None) => option_row(
                ctx,
                None,
                self.label,
                self.detail,
                focused,
                move || self.selected,
                false,
                enabled,
                press,
            ),
            _ => grouped_row(
                ctx,
                match self.command {
                    Command::Login if large => Some(icons::PLUS),
                    Command::AuthorizeDevice => Some(icons::CAMERA),
                    _ => None,
                },
                self.label,
                (!self.detail.is_empty()).then(|| self.detail.into()),
                view(),
                false,
                0.,
                focused,
                press,
            )
            .disabled(move || !enabled()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_expose_session_check_and_local_vs_cloud_logout_choices() -> Result<(), &'static str> {
        let uid = NonZeroU64::new(42).ok_or("uid")?;
        let manager = Manager {
            profiles: vec![
                Profile::new(uid, "测试账号".into()).with_status(Some("登录会话有效".into())),
            ],
            roles: vec![Role {
                key: 0u8,
                label: "主账号",
                selected: Some(uid),
            }],
        };

        let normal = manager.rows(None, None, false, true, None, false);
        let check = normal
            .iter()
            .find(|r| r.command == Command::CheckSession(uid))
            .ok_or("check session row")?;
        assert_eq!(check.label, "检查会话");
        assert_eq!(check.detail, "登录会话有效");
        assert!(
            normal
                .iter()
                .any(|r| r.command == Command::Remove(uid) && r.label.contains("移除或登出"))
        );
        assert!(!normal.iter().any(|r| matches!(
            r.command,
            Command::ConfirmLocalRemove(_) | Command::ConfirmCloudLogout(_)
        )));

        let expanded = manager.rows(None, Some(uid), false, true, None, false);
        let local = expanded
            .iter()
            .find(|r| r.command == Command::ConfirmLocalRemove(uid))
            .ok_or("local remove choice")?;
        assert_eq!(local.label, "仅移除本机凭据");
        let cloud = expanded
            .iter()
            .find(|r| r.command == Command::ConfirmCloudLogout(uid))
            .ok_or("cloud logout choice")?;
        assert_eq!(cloud.label, "同步云端登出");
        Ok(())
    }
}
