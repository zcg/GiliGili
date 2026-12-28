use std::num::NonZeroU64;

use app_core::accounts::{Identity, Purpose};
use mobile_client::account::{
    self, AuthorizeDecision, AuthorizeError, AuthorizeScene, AuthorizeTarget,
};
use nsh_core::{
    element::{clipboard_image, clipboard_text, host_call_with},
    host_channel::HostCallOptions,
};
use ui_model::qr;
use ui_nsh_widgets::{
    controls::{ButtonVariant, button, check_button, grouped_surface, section_header},
    icons,
    sheet::option_row,
};

use super::*;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum AuthorizeStage {
    Entry,
    Scanning,
    Inspecting,
    Ready(AuthorizeScene),
    Submitting(AuthorizeScene),
}

impl AuthorizeStage {
    pub(super) fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Scanning | Self::Inspecting | Self::Submitting(_)
        )
    }

    fn scene(&self) -> Option<&AuthorizeScene> {
        match self {
            Self::Ready(scene) | Self::Submitting(scene) => Some(scene),
            Self::Entry | Self::Scanning | Self::Inspecting => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Authorize {
    pub(super) stage: Signal<AuthorizeStage>,
    selected_account: Signal<Option<NonZeroU64>>,
    transient: Signal<bool>,
    env_index: Signal<Option<usize>>,
    error: Signal<String>,
    pending_target: Stored<Option<AuthorizeTarget>>,
    work: Task,
}

impl Authorize {
    pub(super) fn new() -> Self {
        Self {
            stage: signal(AuthorizeStage::Entry),
            selected_account: signal(None),
            transient: signal(false),
            env_index: signal(None),
            error: signal(String::new()),
            pending_target: stored(None),
            work: Task::new(),
        }
    }

    pub(super) fn is_busy(self) -> bool {
        self.stage.with(AuthorizeStage::is_busy)
    }

    pub(super) fn reset(self) {
        self.work.cancel();
        self.stage.set(AuthorizeStage::Entry);
        self.transient.set(false);
        self.env_index.set(None);
        self.error.set(String::new());
        self.pending_target.replace(None);
    }
}

impl AccountPage {
    pub(super) fn can_authorize_device(self) -> bool {
        !self.shell.tv && (self.shell.qr_scan || self.shell.clipboard)
    }

    fn default_authorize_account(self) -> Option<NonZeroU64> {
        self.snapshot.with(|saved| {
            let saved = saved.as_ref()?;
            if let Identity::Saved(uid) = saved.selected[Purpose::Main.index()].1
                && saved.accounts.iter().any(|account| account.mid == uid)
            {
                return Some(uid);
            }
            saved.accounts.first().map(|account| account.mid)
        })
    }

    pub(super) fn begin_authorize(self) {
        if !self.can_authorize_device() {
            return;
        }
        let Some(default_mid) = self.default_authorize_account() else {
            self.message.set("请先登录至少一个本机账号。".into());
            return;
        };
        self.stop_qr();
        self.authorize.reset();
        self.authorize.selected_account.set(Some(default_mid));
        self.message.set(String::new());
        self.mode.set(AccountMode::Authorize);
        if self.shell.qr_scan {
            self.scan_device_qr();
        }
    }

    pub(super) fn cancel_authorize(self) {
        let cancel_job = self.authorize.stage.with_untracked(|stage| {
            let scene = stage.scene()?;
            let mid = self.authorize.selected_account.get_untracked()?;
            scene.checked.then(|| (mid, scene.target.clone()))
        });
        if let Some((mid, target)) = cancel_job {
            self.fire_cancel_device_login(mid, target);
        }
        self.authorize.reset();
        self.mode.set(AccountMode::Directory { remove: None });
        if self.from_prompt.replace(false) {
            (self.close.get())();
            return;
        }
        self.focus.set(2);
    }

    fn fire_cancel_device_login(self, mid: NonZeroU64, target: AuthorizeTarget) {
        let client = self.shell.client.get();
        Owner::detached().run(|| {
            spawn(async move {
                let _ = client
                    .read(Priority::Interactive, move |app| {
                        let _ = account::cancel_device_login(app, mid, &target);
                        Ok(())
                    })
                    .await;
            });
        });
    }

    fn scan_device_qr(self) {
        if !self.shell.qr_scan {
            return;
        }
        self.authorize.work.cancel();
        self.authorize.error.set(String::new());
        self.authorize.stage.set(AuthorizeStage::Scanning);
        self.authorize.work.start(async move {
            let result = host_call_with(
                "giligili.scanQr",
                Value::Null,
                HostCallOptions::default().timeout(Duration::ZERO),
            )
            .await;
            match result {
                Ok(Value::String(raw)) => self.accept_scanned_text(&raw),
                Ok(Value::Null) => {
                    self.authorize.stage.set(AuthorizeStage::Entry);
                    if self.authorize.error.get_untracked().is_empty() {
                        self.mode.set(AccountMode::Directory { remove: None });
                    }
                }
                Ok(_) => {
                    self.authorize.stage.set(AuthorizeStage::Entry);
                    self.authorize
                        .error
                        .set("无法读取扫码结果，请重试。".into());
                }
                Err(reason) => {
                    self.authorize.stage.set(AuthorizeStage::Entry);
                    let detail = reason.to_string();
                    let message = if detail.contains("permission") {
                        "未授予相机权限，可在系统设置中开启或改用剪贴板识别。"
                    } else if detail.contains("camera") {
                        "当前设备相机不可用，可改用相册选图或剪贴板识别。"
                    } else {
                        "扫码失败，请重试。"
                    };
                    self.authorize.error.set(message.into());
                }
            }
        });
    }

    fn paste_device_qr(self) {
        if !self.shell.clipboard {
            return;
        }
        self.authorize.work.cancel();
        self.authorize.error.set(String::new());
        self.authorize.stage.set(AuthorizeStage::Inspecting);
        self.authorize.work.start(async move {
            let text = clipboard_text().await;
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                self.accept_scanned_text(trimmed);
                return;
            }
            if let Some(image) = clipboard_image().await {
                let decoded = nsh_core::image::decode_data_uri(&image.url)
                    .ok()
                    .and_then(|(_, bytes)| qr::decode_image_bytes(&bytes));
                if let Some(raw) = decoded {
                    self.accept_scanned_text(&raw);
                    return;
                }
            }
            self.authorize.stage.set(AuthorizeStage::Entry);
            self.authorize
                .error
                .set("剪贴板中未找到哔哩哔哩登录链接或二维码图片。".into());
        });
    }

    fn accept_scanned_text(self, raw: &str) {
        match account::parse_device_login(raw) {
            Ok(target) => {
                let Some(mid) = self
                    .authorize
                    .selected_account
                    .get_untracked()
                    .or_else(|| self.default_authorize_account())
                else {
                    self.authorize.stage.set(AuthorizeStage::Entry);
                    self.authorize
                        .error
                        .set("请先登录至少一个本机账号。".into());
                    return;
                };
                self.authorize.selected_account.set(Some(mid));
                self.inspect_device(mid, target);
            }
            Err(error) => {
                self.authorize.stage.set(AuthorizeStage::Entry);
                self.authorize.error.set(error.to_string());
            }
        }
    }

    fn inspect_device(self, mid: NonZeroU64, target: AuthorizeTarget) {
        self.authorize.error.set(String::new());
        self.authorize.transient.set(false);
        self.authorize.env_index.set(None);
        self.authorize.pending_target.replace(Some(target.clone()));
        self.authorize.stage.set(AuthorizeStage::Inspecting);
        self.shell.load(
            self.authorize.work,
            Priority::Interactive,
            move |app| {
                account::inspect_device_login(app, mid, &target)
                    .map_err(|error| RequestError::Unavailable(error.to_string()))
            },
            move |result| match result {
                Ok(scene) => {
                    self.authorize.stage.set(AuthorizeStage::Ready(scene));
                }
                Err(error) => {
                    self.authorize.stage.set(AuthorizeStage::Entry);
                    self.authorize.error.set(message(&error));
                }
            },
        );
    }

    fn switch_authorize_account(self, next_mid: NonZeroU64) {
        let current = self.authorize.selected_account.get_untracked();
        if current == Some(next_mid) || self.authorize.is_busy() {
            return;
        }
        let target = self.authorize.stage.with_untracked(|stage| {
            stage
                .scene()
                .map(|scene| (scene.checked, scene.target.clone()))
        });
        self.authorize.selected_account.set(Some(next_mid));
        if let Some((checked, target)) = target {
            if checked && let Some(prev_mid) = current {
                self.fire_cancel_device_login(prev_mid, target.clone());
            }
            if target.is_web() {
                self.inspect_device(next_mid, target);
            }
        }
    }

    fn submit_authorize(self) {
        let Some((scene, mid)) = self.authorize.stage.with_untracked(|stage| {
            let AuthorizeStage::Ready(scene) = stage else {
                return None;
            };
            let mid = self.authorize.selected_account.get_untracked()?;
            Some((scene.clone(), mid))
        }) else {
            return;
        };
        if scene.requires_phone_verification {
            self.authorize
                .error
                .set(AuthorizeError::RequiresPhoneVerification.to_string());
            return;
        }
        if !scene.environments.is_empty() && self.authorize.env_index.get_untracked().is_none() {
            self.authorize
                .error
                .set("请先选择本次登录的网络环境。".into());
            return;
        }
        let env_key = self
            .authorize
            .env_index
            .get_untracked()
            .and_then(|index| scene.environments.get(index))
            .map(|option| option.key.clone());
        let decision = AuthorizeDecision {
            transient: scene.supports_transient && self.authorize.transient.get_untracked(),
            env_key,
        };
        let target = scene.target.clone();
        self.authorize.error.set(String::new());
        self.authorize
            .stage
            .set(AuthorizeStage::Submitting(scene.clone()));
        self.shell.load(
            self.authorize.work,
            Priority::Interactive,
            move |app| {
                account::confirm_device_login(app, mid, &target, &decision)
                    .map_err(|error| RequestError::Unavailable(error.to_string()))
            },
            move |result| match result {
                Ok(()) => {
                    let name = self.snapshot.with(|saved| {
                        saved
                            .as_ref()
                            .and_then(|s| s.accounts.iter().find(|a| a.mid == mid))
                            .map(|a| a.name.clone())
                    });
                    self.authorize.reset();
                    self.mode.set(AccountMode::Directory { remove: None });
                    self.message.set(match name {
                        Some(name) => format!("已授权其他设备登录（{name}）。"),
                        None => "已授权其他设备登录。".into(),
                    });
                    self.focus.set(2);
                }
                Err(error) => {
                    self.authorize.error.set(message(&error));
                    self.authorize.stage.set(AuthorizeStage::Ready(scene));
                }
            },
        );
    }

    pub(super) fn authorize_view(self) -> View {
        let ctx = self.shell.ui_ctx;
        let auth = self.authorize;
        view().flex_1().min_h_0().child(
            scroll().flex_1().min_h_0().child(
                view()
                    .w_full()
                    .px(px(tokens::space::LG))
                    .py(px(tokens::space::MD))
                    .pb(move || px(ctx.get().overscan_padding().bottom + tokens::space::XL))
                    .gap(px(tokens::space::MD))
                    .child(dynamic(move || match auth.stage.get() {
                        AuthorizeStage::Scanning => view()
                            .py(px(tokens::space::XL))
                            .items_center()
                            .gap(px(tokens::space::SM))
                            .child(
                                text("正在打开扫码界面…")
                                    .text_size(move || {
                                        px(TypeScale::for_distance(ctx.get().distance).body)
                                    })
                                    .text_color(tokens::INK),
                            ),
                        AuthorizeStage::Inspecting => view()
                            .py(px(tokens::space::XL))
                            .items_center()
                            .gap(px(tokens::space::SM))
                            .child(
                                text("正在获取登录信息…")
                                    .text_size(move || {
                                        px(TypeScale::for_distance(ctx.get().distance).body)
                                    })
                                    .text_color(tokens::INK),
                            ),
                        AuthorizeStage::Entry => self.authorize_entry_view(),
                        AuthorizeStage::Ready(scene) => self.authorize_confirm_view(scene, false),
                        AuthorizeStage::Submitting(scene) => {
                            self.authorize_confirm_view(scene, true)
                        }
                    })),
            ),
        )
    }

    fn authorize_entry_view(self) -> View {
        let ctx = self.shell.ui_ctx;
        let auth = self.authorize;
        let can_scan = self.shell.qr_scan;
        let can_clip = self.shell.clipboard;
        view()
            .w_full()
            .max_w(px(tokens::space::SETTINGS_MAX_WIDTH))
            .gap(px(tokens::space::MD))
            .child(
                text("扫码授权其他设备登录")
                    .text_size(move || px(TypeScale::for_distance(ctx.get().distance).section))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens::INK),
            )
            .child(
                text("扫描或粘贴桌面端、TV 端或网页端的哔哩哔哩登录二维码，即可使用本机账号完成授权。")
                    .text_size(move || px(TypeScale::for_distance(ctx.get().distance).meta))
                    .text_color(tokens::MUTED),
            )
            .child(when(
                move || !auth.error.get().is_empty(),
                move || {
                    view()
                        .p(px(tokens::space::MD))
                        .rounded(px(tokens::radius::SM))
                        .bg(tokens::status::DANGER.rgba().opacity(0.12))
                        .border_1()
                        .border_color(tokens::status::DANGER.rgba().opacity(0.35))
                        .child(
                            text(move || auth.error.get())
                                .text_size(move || px(TypeScale::for_distance(ctx.get().distance).meta))
                                .text_color(tokens::INK),
                        )
                },
            ))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(tokens::space::SM))
                    .children(can_scan.then(|| {
                        button(
                            ctx,
                            Some(icons::CAMERA),
                            "打开相机扫码",
                            ButtonVariant::Primary,
                            || false,
                            || false,
                            move || !auth.is_busy(),
                            move || {
                                self.shell.note_touch_input();
                                self.scan_device_qr();
                            },
                        )
                        .test_id("authorize-scan")
                    }))
                    .children(can_clip.then(|| {
                        button(
                            ctx,
                            None,
                            "从剪贴板识别",
                            if can_scan {
                                ButtonVariant::Outlined
                            } else {
                                ButtonVariant::Primary
                            },
                            || false,
                            || false,
                            move || !auth.is_busy(),
                            move || {
                                self.shell.note_touch_input();
                                self.paste_device_qr();
                            },
                        )
                        .test_id("authorize-paste")
                    }))
                    .child(
                        button(
                            ctx,
                            None,
                            "返回",
                            ButtonVariant::Ghost,
                            || false,
                            || false,
                            || true,
                            move || {
                                self.shell.note_touch_input();
                                self.cancel_authorize();
                            },
                        )
                        .test_id("authorize-entry-back"),
                    ),
            )
    }

    fn authorize_confirm_view(self, scene: AuthorizeScene, submitting: bool) -> View {
        let ctx = self.shell.ui_ctx;
        let auth = self.authorize;
        let target_name = scene
            .app_title
            .clone()
            .unwrap_or_else(|| scene.target.device_label().to_owned());
        let location = scene.location.clone();
        let location_diff = scene.location_diff;
        let requires_phone = scene.requires_phone_verification;
        let supports_transient = scene.supports_transient;
        let environments = scene.environments.clone();
        let has_environments = !environments.is_empty();
        let accounts = self.snapshot.with(|saved| {
            saved
                .as_ref()
                .map(|s| s.accounts.clone())
                .unwrap_or_default()
        });

        let mut summary = view()
            .w_full()
            .p(px(tokens::space::MD))
            .gap(px(tokens::space::XS))
            .child(
                text(format!("即将登录 {target_name}"))
                    .text_size(move || px(TypeScale::for_distance(ctx.get().distance).section))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens::INK),
            )
            .child(
                text("请确认正在登录的设备为您本人操作。")
                    .text_size(move || px(TypeScale::for_distance(ctx.get().distance).meta))
                    .text_color(tokens::MUTED),
            );
        if let Some(loc) = location {
            summary = summary.child(
                text(format!("登录地点：{loc}"))
                    .text_size(move || px(TypeScale::for_distance(ctx.get().distance).meta))
                    .text_color(if location_diff {
                        tokens::status::DANGER
                    } else {
                        tokens::INK
                    }),
            );
        }

        let mut root = view()
            .w_full()
            .max_w(px(tokens::space::SETTINGS_MAX_WIDTH))
            .gap(px(tokens::space::MD))
            .child(grouped_surface(ctx, summary));

        if location_diff {
            root = root.child(
                view()
                    .w_full()
                    .p(px(tokens::space::MD))
                    .rounded(px(tokens::radius::SM))
                    .bg(tokens::status::DANGER.rgba().opacity(0.14))
                    .border_1()
                    .border_color(tokens::status::DANGER.rgba().opacity(0.4))
                    .gap(px(tokens::space::XS))
                    .child(
                        text("异地扫码风险提示")
                            .text_size(move || px(TypeScale::for_distance(ctx.get().distance).body))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens::status::DANGER),
                    )
                    .child(
                        text("请确认目标设备就在您身边或是本人操作。未经核实授权继续登录可能导致账号被盗。")
                            .text_size(move || px(TypeScale::for_distance(ctx.get().distance).meta))
                            .text_color(tokens::INK),
                    ),
            );
        }

        if requires_phone {
            root = root.child(
                view()
                    .w_full()
                    .p(px(tokens::space::MD))
                    .rounded(px(tokens::radius::SM))
                    .bg(tokens::status::DANGER.rgba().opacity(0.14))
                    .border_1()
                    .border_color(tokens::status::DANGER.rgba().opacity(0.4))
                    .child(
                        text(AuthorizeError::RequiresPhoneVerification.to_string())
                            .text_size(move || px(TypeScale::for_distance(ctx.get().distance).meta))
                            .text_color(tokens::INK),
                    ),
            );
        }

        if !accounts.is_empty() {
            let mut list_body = view().w_full().p(px(tokens::space::XS)).gap(px(2.));
            for account in accounts {
                let mid = account.mid;
                let name = account.name;
                list_body = list_body.child(option_row(
                    ctx,
                    None,
                    name,
                    format!("UID {mid}"),
                    || false,
                    move || auth.selected_account.get() == Some(mid),
                    false,
                    move || !submitting,
                    move || {
                        self.shell.note_touch_input();
                        self.switch_authorize_account(mid);
                    },
                ));
            }
            root = root
                .child(section_header("授权账号", ctx))
                .child(grouped_surface(ctx, list_body));
        }

        if has_environments {
            let mut env_body = view().w_full().p(px(tokens::space::XS)).gap(px(2.));
            for (index, option) in environments.into_iter().enumerate() {
                env_body = env_body.child(option_row(
                    ctx,
                    None,
                    option.description,
                    String::new(),
                    || false,
                    move || auth.env_index.get() == Some(index),
                    false,
                    move || !submitting,
                    move || {
                        self.shell.note_touch_input();
                        auth.env_index.set(Some(index));
                        auth.error.set(String::new());
                    },
                ));
            }
            root = root
                .child(section_header("登录环境", ctx))
                .child(grouped_surface(ctx, env_body));
        }

        if supports_transient {
            root = root.child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .child(check_button(
                        ctx,
                        "短期登录（24 小时后自动失效）",
                        || false,
                        move || auth.transient.get(),
                        move || !submitting,
                        move || {
                            self.shell.note_touch_input();
                            auth.transient.set(!auth.transient.get_untracked());
                        },
                    )),
            );
        }

        root = root
            .child(when(
                move || !auth.error.get().is_empty(),
                move || {
                    view()
                        .w_full()
                        .p(px(tokens::space::SM))
                        .rounded(px(tokens::radius::SM))
                        .bg(tokens::status::DANGER.rgba().opacity(0.12))
                        .child(
                            text(move || auth.error.get())
                                .text_size(move || {
                                    px(TypeScale::for_distance(ctx.get().distance).meta)
                                })
                                .text_color(tokens::INK),
                        )
                },
            ))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .gap(px(tokens::space::SM))
                    .child(
                        button(
                            ctx,
                            None,
                            if submitting {
                                "正在确认…"
                            } else {
                                "确认登录"
                            },
                            ButtonVariant::Primary,
                            || false,
                            || false,
                            move || {
                                !submitting
                                    && !requires_phone
                                    && (!has_environments || auth.env_index.get().is_some())
                            },
                            move || {
                                self.shell.note_touch_input();
                                self.submit_authorize();
                            },
                        )
                        .test_id("authorize-confirm"),
                    )
                    .child(
                        button(
                            ctx,
                            None,
                            "取消",
                            ButtonVariant::Outlined,
                            || false,
                            || false,
                            move || !submitting,
                            move || {
                                self.shell.note_touch_input();
                                self.cancel_authorize();
                            },
                        )
                        .test_id("authorize-cancel"),
                    ),
            );

        root
    }
}
