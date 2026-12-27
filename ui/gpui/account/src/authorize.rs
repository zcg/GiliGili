use std::num::NonZeroU64;

use app_core::{
    Application,
    accounts::{
        Account, Identity, Purpose,
        auth::{
            AuthError,
            authorize::{DeviceAuthError, DeviceLoginConfirmation, DeviceLoginScene, DeviceLoginTarget},
        },
    },
};
use gpui_kit::{
    App, ClipboardEntry, Context, Div, Entity, FontWeight, PathPromptOptions, Task, Window,
    component::{
        ActiveTheme, Disableable, WindowExt,
        alert::Alert,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState},
    },
    div,
    prelude::*,
    px, rgb,
};
use ui_core::{qr, services::application};
use ui_kit::ui::{self, DialogSize, Palette};

use super::{SavedAccounts, button, muted};

enum Stage {
    Input,
    Inspecting,
    Ready(DeviceLoginScene),
    Submitting(DeviceLoginScene),
}

impl Stage {
    fn is_busy(&self) -> bool {
        matches!(self, Self::Inspecting | Self::Submitting(_))
    }

    fn scene(&self) -> Option<&DeviceLoginScene> {
        match self {
            Self::Ready(scene) | Self::Submitting(scene) => Some(scene),
            Self::Input | Self::Inspecting => None,
        }
    }
}

pub(super) fn open(window: &mut Window, cx: &mut App) {
    let dialog_view = cx.new(|cx| AuthorizeDevice::new(window, cx));
    window.open_dialog(cx, move |dialog, window, cx| {
        let on_close = dialog_view.downgrade();
        ui::dialog(dialog, window, DialogSize::Small)
            .max_w(ui::rem(400.).to_pixels(window.rem_size()))
            .when(cx.theme().is_dark(), |dialog| {
                dialog
                    .bg(rgb(0x18191c))
                    .border_color(rgb(0x2a2c32))
                    .text_color(rgb(0xf3f4f6))
            })
            .px(px(16.))
            .pt(px(14.))
            .pb(px(14.))
            .rounded(px(12.))
            .title("授权其他设备登录")
            .on_ok(|_, _, _| false)
            .child(dialog_view.clone())
            .on_close(move |_, _, cx| {
                let _ = on_close.update(cx, |view, cx| view.cancel_pending(cx));
            })
    });
}

struct AuthorizeDevice {
    stage: Stage,
    accounts: Vec<Account>,
    selected: Option<NonZeroU64>,
    link_input: Entity<InputState>,
    transient: bool,
    env_key: Option<String>,
    error: Option<String>,
    work: Option<Task<()>>,
    _input_sub: gpui_kit::Subscription,
}

impl AuthorizeDevice {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (accounts, selected) = application(cx)
            .accounts()
            .and_then(|store| SavedAccounts::read(store.as_ref()))
            .map(|saved| {
                let default = match saved.selected(Purpose::Main) {
                    Identity::Saved(uid) if saved.accounts.iter().any(|account| account.mid == uid) => {
                        Some(uid)
                    }
                    _ => saved.accounts.first().map(|account| account.mid),
                };
                (saved.accounts, default)
            })
            .unwrap_or_default();
        let link_input = cx.new(|cx| InputState::new(window, cx).placeholder("粘贴 B 站登录二维码链接"));
        let _input_sub = cx.subscribe_in(&link_input, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.parse_input_link(window, cx);
            }
        });
        Self {
            stage: Stage::Input,
            accounts,
            selected,
            link_input,
            transient: false,
            env_key: None,
            error: None,
            work: None,
            _input_sub,
        }
    }

    fn cancel_pending(&mut self, cx: &mut Context<Self>) {
        self.work = None;
        let cancel_job = self.stage.scene().and_then(|scene| {
            let mid = self.selected?;
            scene.checked.then(|| (mid, scene.target.clone()))
        });
        self.stage = Stage::Input;
        if let Some((mid, target)) = cancel_job {
            let api = application(cx);
            cx.background_executor()
                .spawn(async move {
                    let _ = cancel_device_login(&api, mid, &target);
                })
                .detach();
        }
    }

    fn parse_input_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stage.is_busy() {
            return;
        }
        let raw = self.link_input.read(cx).value().to_string();
        self.accept_text(&raw, window, cx);
    }

    fn read_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stage.is_busy() {
            return;
        }
        let Some(item) = cx.read_from_clipboard() else {
            self.error = Some("剪贴板为空。".into());
            cx.notify();
            return;
        };
        if let Some(text) = item.text() {
            let trimmed = text.trim();
            if !trimmed.is_empty() && DeviceLoginTarget::parse(trimmed).is_some() {
                self.accept_text(trimmed, window, cx);
                return;
            }
        }
        let image_bytes = item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(image.bytes().to_vec()),
            _ => None,
        });
        if let Some(bytes) = image_bytes {
            self.decode_image_bytes(bytes, window, cx);
            return;
        }
        let first_path = item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(paths) => paths.paths().first().cloned(),
            _ => None,
        });
        if let Some(path) = first_path {
            self.decode_image_path(path, window, cx);
            return;
        }
        if let Some(text) = item.text() {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                self.accept_text(trimmed, window, cx);
                return;
            }
        }
        self.error = Some("剪贴板中未找到登录链接或二维码图片。".into());
        cx.notify();
    }

    fn pick_image_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stage.is_busy() {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择登录二维码图片".into()),
        });
        self.work = Some(cx.spawn_in(window, async move |view, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = view.update_in(cx, |this, window, cx| {
                this.decode_image_path(path, window, cx);
            });
        }));
    }

    fn decode_image_path(
        &mut self,
        path: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.error = None;
        self.stage = Stage::Inspecting;
        cx.notify();
        self.work = Some(cx.spawn_in(window, async move |view, cx| {
            let decoded = cx
                .background_executor()
                .spawn(async move {
                    let bytes = std::fs::read(&path).ok()?;
                    qr::decode_image_bytes(&bytes)
                })
                .await;
            let _ = view.update_in(cx, |this, window, cx| match decoded {
                Some(raw) => this.accept_text(&raw, window, cx),
                None => {
                    this.stage = Stage::Input;
                    this.error = Some("未在图片中识别到有效二维码。".into());
                    cx.notify();
                }
            });
        }));
    }

    fn decode_image_bytes(&mut self, bytes: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.stage = Stage::Inspecting;
        cx.notify();
        self.work = Some(cx.spawn_in(window, async move |view, cx| {
            let decoded = cx
                .background_executor()
                .spawn(async move { qr::decode_image_bytes(&bytes) })
                .await;
            let _ = view.update_in(cx, |this, window, cx| match decoded {
                Some(raw) => this.accept_text(&raw, window, cx),
                None => {
                    this.stage = Stage::Input;
                    this.error = Some("未在剪贴板图片中识别到有效二维码。".into());
                    cx.notify();
                }
            });
        }));
    }

    fn accept_text(&mut self, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = DeviceLoginTarget::parse(raw) else {
            self.stage = Stage::Input;
            self.error = Some(DeviceAuthError::InvalidQr.to_string());
            cx.notify();
            return;
        };
        let Some(mid) = self.selected else {
            self.stage = Stage::Input;
            self.error = Some("请先登录至少一个本机账号。".into());
            cx.notify();
            return;
        };
        self.inspect(mid, target, window, cx);
    }

    fn inspect(
        &mut self,
        mid: NonZeroU64,
        target: DeviceLoginTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.error = None;
        self.transient = false;
        self.env_key = None;
        self.stage = Stage::Inspecting;
        cx.notify();
        let api = application(cx);
        self.work = Some(cx.spawn_in(window, async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { inspect_device_login(&api, mid, &target) })
                .await;
            let _ = view.update(cx, |this, cx| {
                this.work = None;
                match result {
                    Ok(scene) => this.stage = Stage::Ready(scene),
                    Err(error) => {
                        this.stage = Stage::Input;
                        this.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        }));
    }

    fn select_account(&mut self, next: NonZeroU64, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected == Some(next) || self.stage.is_busy() {
            return;
        }
        let previous = self.selected;
        let current_scene = self.stage.scene().map(|scene| (scene.checked, scene.target.clone()));
        self.selected = Some(next);
        if let Some((checked, target)) = current_scene {
            if checked && let Some(prev) = previous {
                let api = application(cx);
                let cancel_target = target.clone();
                cx.background_executor()
                    .spawn(async move {
                        let _ = cancel_device_login(&api, prev, &cancel_target);
                    })
                    .detach();
            }
            if target.is_web() {
                self.inspect(next, target, window, cx);
                return;
            }
        }
        cx.notify();
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Stage::Ready(scene) = &self.stage else {
            return;
        };
        let Some(mid) = self.selected else {
            return;
        };
        if scene.requires_phone_verification {
            self.error = Some(DeviceAuthError::RequiresPhoneVerification.to_string());
            cx.notify();
            return;
        }
        if !scene.environments.is_empty() && self.env_key.is_none() {
            self.error = Some("请先选择本次登录的网络环境。".into());
            cx.notify();
            return;
        }
        let scene = scene.clone();
        let target = scene.target.clone();
        let decision = DeviceLoginConfirmation {
            transient: scene.supports_transient && self.transient,
            env_key: self.env_key.clone(),
        };
        self.error = None;
        self.stage = Stage::Submitting(scene.clone());
        cx.notify();
        let api = application(cx);
        self.work = Some(cx.spawn_in(window, async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { confirm_device_login(&api, mid, &target, &decision) })
                .await;
            let _ = view.update_in(cx, |this, window, cx| {
                this.work = None;
                match result {
                    Ok(()) => {
                        let name = this
                            .accounts
                            .iter()
                            .find(|account| account.mid == mid)
                            .map(|account| account.name.clone());
                        this.stage = Stage::Input;
                        window.close_dialog(cx);
                        window.push_notification(
                            match name {
                                Some(name) => format!("已授权其他设备登录（{name}）"),
                                None => "已授权其他设备登录".into(),
                            },
                            cx,
                        );
                    }
                    Err(error) => {
                        this.stage = Stage::Ready(scene);
                        this.error = Some(error.to_string());
                        cx.notify();
                    }
                }
            });
        }));
    }

    fn render_input(&self, palette: Palette, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(muted(
                palette,
                "选择或粘贴桌面端、TV 端或网页端的哔哩哔哩登录二维码，即可使用本机账号完成授权。",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("authorize-pick-image")
                            .label("选择二维码图片")
                            .primary()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.pick_image_file(window, cx);
                            })),
                    )
                    .child(Button::new("authorize-read-clipboard").label("从剪贴板识别").on_click(
                        cx.listener(|this, _, window, cx| {
                            this.read_clipboard(window, cx);
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.link_input)))
                    .child(
                        Button::new("authorize-parse-link")
                            .label("识别链接")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.parse_input_link(window, cx);
                            })),
                    ),
            )
            .children(
                self.error
                    .as_ref()
                    .map(|text| Alert::error("authorize-error", text.clone())),
            )
            .child(
                div().flex().justify_end().child(
                    Button::new("authorize-close")
                        .label("关闭")
                        .ghost()
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                ),
            )
    }

    fn render_confirm(
        &self,
        scene: &DeviceLoginScene,
        submitting: bool,
        palette: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let target_name = scene
            .app_title
            .clone()
            .unwrap_or_else(|| scene.target.device_label().to_owned());
        let blocked = scene.requires_phone_verification
            || (!scene.environments.is_empty() && self.env_key.is_none());
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(ui::rem(15.))
                            .child(format!("即将登录 {target_name}")),
                    )
                    .child(muted(palette, "请确认正在登录的设备为您本人操作。"))
                    .children(scene.location.as_ref().map(|loc| {
                        div()
                            .text_size(ui::rem(12.))
                            .when(scene.location_diff, |row| {
                                row.text_color(rgb(palette.danger.ink))
                            })
                            .when(!scene.location_diff, |row| row.text_color(rgb(palette.muted)))
                            .child(format!("登录地点：{loc}"))
                    })),
            )
            .when(scene.location_diff, |root| {
                root.child(Alert::error(
                    "authorize-diff-loc",
                    "异地扫码风险提示：请确认目标设备就在您身边或是本人操作，未经核实授权可能导致账号被盗。",
                ))
            })
            .when(scene.requires_phone_verification, |root| {
                root.child(Alert::error(
                    "authorize-phone-verify",
                    DeviceAuthError::RequiresPhoneVerification.to_string(),
                ))
            })
            .when(!self.accounts.is_empty(), |root| {
                root.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(muted(palette, "授权账号"))
                        .child(div().flex().flex_wrap().gap_1p5().children(
                            self.accounts.iter().map(|account| {
                                let mid = account.mid;
                                let active = self.selected == Some(mid);
                                button(
                                    ("authorize-account", mid.get()),
                                    &account.name,
                                    active,
                                    submitting,
                                )
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.select_account(mid, window, cx);
                                }))
                            }),
                        )),
                )
            })
            .when(!scene.environments.is_empty(), |root| {
                root.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(muted(palette, "登录环境"))
                        .child(div().flex().flex_wrap().gap_1p5().children(
                            scene.environments.iter().enumerate().map(|(index, option)| {
                                let key = option.key.clone();
                                let active = self.env_key.as_deref() == Some(key.as_str());
                                button(
                                    ("authorize-env", index),
                                    &option.description,
                                    active,
                                    submitting,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.env_key = Some(key.clone());
                                    this.error = None;
                                    cx.notify();
                                }))
                            }),
                        )),
                )
            })
            .when(scene.supports_transient, |root| {
                root.child(
                    Checkbox::new("authorize-transient")
                        .label("短期登录（24 小时后自动失效）")
                        .checked(self.transient)
                        .disabled(submitting)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.transient = *checked;
                            cx.notify();
                        })),
                )
            })
            .children(self.error.as_ref().map(|text| Alert::error("authorize-submit-error", text.clone())))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("authorize-cancel")
                            .label("取消")
                            .disabled(submitting)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cancel_pending(cx);
                                window.close_dialog(cx);
                            })),
                    )
                    .child(
                        Button::new("authorize-confirm")
                            .label(if submitting { "正在确认…" } else { "确认登录" })
                            .primary()
                            .disabled(submitting || blocked)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.confirm(window, cx);
                            })),
                    ),
            )
    }
}

impl Render for AuthorizeDevice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::current(window, cx);
        match &self.stage {
            Stage::Input => self.render_input(palette, cx),
            Stage::Inspecting => div()
                .py_6()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .child(muted(palette, "正在识别并获取设备登录信息…"))
                .child(
                    Button::new("authorize-abort")
                        .label("取消")
                        .ghost()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.cancel_pending(cx);
                            window.close_dialog(cx);
                        })),
                ),
            Stage::Ready(scene) => self.render_confirm(scene, false, palette, cx),
            Stage::Submitting(scene) => self.render_confirm(scene, true, palette, cx),
        }
    }
}

fn inspect_device_login(
    api: &Application,
    mid: NonZeroU64,
    target: &DeviceLoginTarget,
) -> Result<DeviceLoginScene, DeviceAuthError> {
    let (session, buvid) = saved_session(api, mid)?;
    let auth = api
        .authentication()
        .device_authorization()
        .ok_or(AuthError::InvalidResponse)?;
    auth.inspect_device_login(target, &session, buvid.as_ref())
}

fn confirm_device_login(
    api: &Application,
    mid: NonZeroU64,
    target: &DeviceLoginTarget,
    decision: &DeviceLoginConfirmation,
) -> Result<(), DeviceAuthError> {
    let (session, buvid) = saved_session(api, mid)?;
    let auth = api
        .authentication()
        .device_authorization()
        .ok_or(AuthError::InvalidResponse)?;
    auth.confirm_device_login(target, decision, &session, buvid.as_ref())
}

fn cancel_device_login(
    api: &Application,
    mid: NonZeroU64,
    target: &DeviceLoginTarget,
) -> Result<(), DeviceAuthError> {
    let (session, buvid) = saved_session(api, mid)?;
    let auth = api
        .authentication()
        .device_authorization()
        .ok_or(AuthError::InvalidResponse)?;
    auth.cancel_device_login(target, &session, buvid.as_ref())
}

fn saved_session(
    api: &Application,
    mid: NonZeroU64,
) -> Result<(app_core::accounts::Session, Option<app_core::accounts::Buvid>), DeviceAuthError> {
    let store = api.accounts().map_err(|_| AuthError::Expired)?;
    let session = store
        .session(mid)
        .map_err(|_| AuthError::Expired)?
        .ok_or(AuthError::Expired)?;
    let buvid = store.buvid(Identity::Saved(mid)).map_err(|_| AuthError::Expired)?;
    Ok((session, buvid))
}
