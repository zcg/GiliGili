use app_core::accounts::{Identity, Purpose};
use gpui_kit::{
    Anchor, App, Context, DismissEvent, Div, Entity, Focusable, KeyDownEvent, MouseButton,
    StyleRefinement, Window,
    base::input::Paste,
    assets::IconName,
    component::{
        ActiveTheme, Icon, Sizable, WindowExt,
        button::Button,
        menu::{PopupMenu, PopupMenuItem},
        popover::{Popover, PopoverState},
    },
    div,
    prelude::*,
    px, rgb,
};
use ui_core::{
    accounts::AccountChanges, actions::OpenSettings, navigation::SettingsSection as Section,
    services::application,
};
use ui_kit::ui::Palette;
use super::{AccountView, QrSource};

#[derive(Clone, Copy, Debug, PartialEq, Eq, gpui_kit::Action)]
#[action(no_json)]
pub enum AccountMenuAction {
    Switch(Identity),
    Add,
    Scan(QrSource),
}

impl AccountMenuAction {
    pub fn run(self, accounts: &Entity<AccountView>, window: &mut Window, cx: &mut App) {
        match self {
            Self::Switch(identity) => {
                let result = application(cx)
                    .accounts()
                    .and_then(|store| AccountChanges::switch(store.as_ref(), None, identity, cx));
                if let Err(error) = result {
                    window.push_notification(format!("无法切换账号：{error}"), cx);
                }
            }
            Self::Add => super::open_add_account(window, cx),
            Self::Scan(source) => {
                accounts.update(cx, |view, cx| view.authorize_device(Some(source), window, cx))
            }
        }
    }
}

#[derive(IntoElement)]
pub struct Switcher {
    menu: Popover,
    accounts: Entity<AccountView>,
    right_click: bool,
}

impl RenderOnce for Switcher {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let accounts = self.accounts;
        if !self.right_click {
            return self
                .menu
                .on_open_change(move |open, _, cx| {
                    if *open {
                        accounts.update(cx, AccountView::refresh_memberships);
                    }
                })
                .into_any_element();
        }
        let state = window.use_keyed_state("account-switcher-open", cx, |_, _| false);
        let changed = state.clone();
        let held = accounts.clone();
        let menu = self.menu.open(*state.read(cx)).on_open_change(move |open, _, cx| {
            if *open {
                accounts.update(cx, AccountView::refresh_memberships);
            }
            changed.update(cx, |value, cx| {
                *value = *open;
                cx.notify();
            });
        });
        div()
            .relative()
            .w_full()
            .child(menu)
            .child(ui_kit::ui::page::long_press_menu(move |_, cx| {
                held.update(cx, AccountView::refresh_memberships);
                state.update(cx, |open, cx| {
                    *open = true;
                    cx.notify();
                });
            }))
            .into_any_element()
    }
}

pub fn switcher(
    accounts: Entity<AccountView>,
    trigger: Button,
    anchor: Anchor,
    mouse_button: MouseButton,
    scale: f32,
    palette: Palette,
) -> Switcher {
    let id = match mouse_button {
        MouseButton::Right => "navigation-accounts",
        _ => "mine-accounts",
    };
    let owner = accounts.clone();
    let menu = Popover::new(id)
        .anchor(anchor)
        .offset(px(6. * scale))
        .mouse_button(mouse_button)
        .appearance(false)
        .overlay_closable(false)
        .trigger_style(StyleRefinement::default().w_full())
        .trigger(trigger)
        .content(move |_, window, cx| account_menu(&accounts, scale, palette, window, cx));
    Switcher {
        menu,
        accounts: owner,
        right_click: mouse_button == MouseButton::Right,
    }
}

fn account_menu(
    accounts: &Entity<AccountView>,
    scale: f32,
    palette: Palette,
    window: &mut Window,
    cx: &mut Context<PopoverState>,
) -> Div {
    let state = window.use_keyed_state("account-popup", cx, |_, _| None::<Entity<PopupMenu>>);
    let current = state.read(cx).clone();
    let menu = current.unwrap_or_else(|| {
        let menu = PopupMenu::build(window, cx, |menu, window, cx| {
            build_menu(menu, accounts, scale, palette, window, cx)
        });
        let popover = cx.weak_entity();
        let cache = state.downgrade();
        window
            .subscribe(&menu, cx, move |_, _: &DismissEvent, window, cx| {
                let _ = cache.update(cx, |cache, _| *cache = None);
                let _ = popover.update(cx, |state, cx| state.dismiss(window, cx));
            })
            .detach();
        state.update(cx, |state, _| *state = Some(menu.clone()));
        menu.focus_handle(cx).focus(window, cx);
        menu
    });
    let can_scan = accounts
        .read(cx)
        .snapshot()
        .is_ok_and(|saved| !saved.accounts.is_empty());
    div()
        .when(can_scan, |view| {
            let accounts = accounts.clone();
            let popup = menu.clone();
            let paste = move |window: &mut Window, cx: &mut App| {
                popup.update(cx, |menu, cx| menu.close(window, cx));
                AccountMenuAction::Scan(QrSource::Clipboard).run(&accounts, window, cx);
                cx.stop_propagation();
            };
            let action = paste.clone();
            view.capture_action(move |_: &Paste, window, cx| action(window, cx))
                .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                    if !event.is_held && super::authorize::paste_key(event, cx) {
                        paste(window, cx);
                    }
                })
        })
        .child(menu)
}

fn build_menu(
    mut menu: PopupMenu,
    accounts: &Entity<AccountView>,
    scale: f32,
    palette: Palette,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let saved = accounts.read(cx).snapshot().ok();
    let choices = saved.map(super::SavedAccounts::switch_choices).unwrap_or_default();
    let has_accounts = saved.is_some_and(|saved| !saved.accounts.is_empty());
    menu = menu.min_w(px(148. * scale));
    if has_accounts {
        let owner = accounts.clone();
        menu = menu.submenu_with_icon(
            Some(Icon::new(IconName::Users)),
            "切换账号",
            window,
            cx,
            move |mut menu, window, cx| {
                menu = menu
                    .min_w(px(188. * scale))
                    .max_w(px(288. * scale))
                    .max_h(window.viewport_size().height * 0.5)
                    .scrollable(true);
                for (identity, name, selected) in &choices {
                    let identity = *identity;
                    let accounts = owner.clone();
                    let name = name.clone();
                    let label = name.clone();
                    let row = PopupMenuItem::element(move |_, cx| {
                        let profile = accounts.read(cx).summary(identity);
                        let avatar = profile.and_then(|profile| profile.avatar.as_ref());
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(super::avatar(avatar, px(24. * scale), palette))
                            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                            .children(super::membership_label(profile).map(|label| {
                                div().text_xs().text_color(rgb(palette.muted)).child(label)
                            }))
                    })
                    .accessibility_label(label)
                    .checked(*selected);
                    let account = owner.clone();
                    menu = menu.item(row.on_click(move |_, window, cx| {
                        AccountMenuAction::Switch(identity).run(&account, window, cx)
                    }));
                }
                if let Ok(saved) = owner.read(cx).snapshot() {
                    let main = saved.selected(Purpose::Main);
                    let mut split = saved.assignments().filter(|(_, id)| *id != main).peekable();
                    if split.peek().is_some() {
                        menu = menu.separator().label("当前分流状态");
                        for (purpose, identity) in split {
                            menu =
                                menu.label(format!("{} · {}", purpose.label(), saved.label(identity)));
                        }
                    }
                }
                menu
            },
        );
    } else if saved.is_none() {
        menu = menu.label("无法读取已保存账号");
    }
    let owner = accounts.clone();
    menu = menu.item(
        PopupMenuItem::new("添加账号")
            .icon(IconName::Plus)
            .on_click(move |_, window, cx| AccountMenuAction::Add.run(&owner, window, cx)),
    );
    if has_accounts {
        let accounts = accounts.clone();
        menu = menu.separator().submenu_with_icon(
            Some(Icon::new(IconName::ScanLine)),
            ui_core::device_login::TITLE,
            window,
            cx,
            move |mut menu, _, cx| {
                for source in QrSource::ALL {
                    let owner = accounts.clone();
                    let label = source.label_with_shortcut(cx);
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        AccountMenuAction::Scan(source).run(&owner, window, cx);
                    }));
                }
                menu
            },
        );
    }
    let settings = "打开账号设置";
    menu.separator().item(
        PopupMenuItem::element(move |_, cx| {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().min_w_0().truncate().child(settings))
                .child(
                    Icon::new(IconName::ChevronRight)
                        .xsmall()
                        .flex_shrink_0()
                        .text_color(cx.theme().muted_foreground),
                )
        })
        .accessibility_label(settings)
        .icon(IconName::Settings)
        .on_click(|_, window, cx| {
            window.dispatch_action(Box::new(OpenSettings::Section(Section::Accounts)), cx)
        }),
    )
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::SavedAccounts;
    use app_core::accounts::{Account, LoginMethod};
    use gpui_kit::{TestAppContext, TestDispatcher, base::test_support::snapshots, component::Root};
    use std::num::NonZeroU64;

    #[test]
    fn account_menu_can_choose_an_image_then_paste_without_changing_the_account()
    -> Result<(), &'static str> {
        struct Host(Entity<AccountView>);
        impl Render for Host {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().size_full().child(
                    switcher(
                        self.0.clone(),
                        Button::new("test-account").label("账号"),
                        Anchor::TopLeft,
                        MouseButton::Left,
                        1.,
                        Palette::DARK,
                    )
                    .menu,
                )
            }
        }
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        app.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(Palette::DARK);
            cx.set_reduce_motion(true);
        });
        let mut accounts = None;
        let (_, cx) = app.add_window_view(|window, cx| {
            let view = cx.new(|cx| AccountView::new(Err(String::new()), window, cx));
            accounts = Some(view.clone());
            let host = cx.new(|_| Host(view));
            Root::new(host, window, cx)
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        let mid = NonZeroU64::MIN;
        let accounts = accounts.ok_or("view")?;
        accounts.update(cx, |view, cx| {
            view.saved = Ok(SavedAccounts {
                accounts: vec![Account {
                    mid,
                    name: "测试账号".into(),
                    method: LoginMethod::App,
                }],
                assignments: [Identity::Saved(mid); Purpose::ALL.len()],
            });
            cx.notify();
        });
        cx.run_until_parked();
        let at = |window: &Window, label: &str| {
            snapshots(window)
                .into_iter()
                .find(|node| node.label() == Some(label))
                .map(|node| node.bounds().center())
        };
        let trigger = cx.update(|window, _| at(window, "账号")).ok_or("trigger")?;
        cx.simulate_click(trigger, Default::default());
        cx.run_until_parked();
        let scan = cx
            .update(|window, _| at(window, ui_core::device_login::TITLE))
            .ok_or("scan")?;
        cx.simulate_mouse_move(scan, None, Default::default());
        cx.run_until_parked();
        let image = cx.update(|window, _| at(window, "选择图片…")).ok_or("choose image")?;
        cx.simulate_click(image, Default::default());
        cx.run_until_parked();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();
        assert!(!cx.update(|window, cx| window.has_active_dialog(cx)));
        cx.simulate_click(trigger, Default::default());
        cx.run_until_parked();
        cx.simulate_keystrokes("down down down right");
        cx.run_until_parked();
        let paste = cx
            .update(|window, cx| at(window, &QrSource::Clipboard.label_with_shortcut(cx)))
            .ok_or("paste")?;
        cx.simulate_click(paste, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("authorize-error").is_some());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!cx.update(|window, cx| window.has_active_dialog(cx)));
        cx.simulate_click(trigger, Default::default());
        cx.run_until_parked();
        let shortcut = cx.update(|_, cx| {
            if cx.platform_info().is_mac() {
                "cmd-v"
            } else {
                "ctrl-v"
            }
        });
        cx.simulate_keystrokes(shortcut);
        cx.run_until_parked();
        assert!(cx.debug_bounds("authorize-error").is_some());
        assert_eq!(
            accounts.read_with(cx, |view, _| view.snapshot().unwrap().selected(Purpose::Main)),
            Identity::Saved(mid)
        );
        Ok(())
    }
}
