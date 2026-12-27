use super::*;
use crate::kit::sheet::{confirmation_dialog, confirmation_key};
use app_core::list::HistoryKey;
use mobile_client::library::HistoryFilter;
use std::{collections::BTreeSet, num::NonZeroU64};

#[derive(Clone, Copy)]
pub(in crate::features::feed) struct CloudHistory {
    pub(in crate::features::feed) account: Stored<Option<NonZeroU64>>,
    pub(in crate::features::feed) paused: Signal<Option<bool>>,
    pub(in crate::features::feed) toggling: Signal<bool>,
    pub(in crate::features::feed) selecting: Signal<bool>,
    pub(in crate::features::feed) selected: Signal<BTreeSet<HistoryKey>>,
    status_task: Task,
}

impl CloudHistory {
    pub(in crate::features::feed) fn new() -> Self {
        Self {
            account: stored(None),
            paused: signal(None),
            toggling: signal(false),
            selecting: signal(false),
            selected: signal(BTreeSet::new()),
            status_task: Task::new(),
        }
    }

    pub(in crate::features::feed) fn clear(self) {
        self.status_task.cancel();
        self.account.replace(None);
        self.paused.set(None);
        self.toggling.set(false);
        self.finish();
    }

    pub(in crate::features::feed) fn enter(self, b: Browser) {
        if !b.shell.secure_storage || b.count.get_untracked() == 0 {
            return;
        }
        self.selected.set(BTreeSet::new());
        self.selecting.set(true);
    }

    pub(in crate::features::feed) fn finish(self) -> bool {
        if !self.selecting.get_untracked() {
            return false;
        }
        self.selecting.set(false);
        self.selected.set(BTreeSet::new());
        true
    }

    pub(in crate::features::feed) fn load_status(self, b: Browser) {
        if !b.shell.secure_storage {
            return;
        }
        let epoch = b.shell.identity_epoch.get_untracked();
        b.shell.load(
            self.status_task,
            Priority::Background,
            mobile_client::history::cloud_paused,
            move |result| {
                if b.shell.identity_epoch.try_get() != Some(epoch) {
                    return;
                }
                match result {
                    Ok((uid, paused)) => {
                        self.account.replace(Some(uid));
                        self.paused.set(Some(paused));
                    }
                    Err(RequestError::SignIn(_)) => {
                        self.account.replace(None);
                        self.paused.set(None);
                    }
                    Err(_) => {}
                }
            },
        );
    }

    pub(in crate::features::feed) fn toggle_paused(self, b: Browser) {
        if self.toggling.get_untracked() || !b.shell.secure_storage {
            return;
        }
        let next = !self.paused.get_untracked().unwrap_or(false);
        let expected = self
            .account
            .get()
            .or_else(|| match b.history.identity.get() {
                Some(app_core::accounts::Identity::Saved(uid)) => Some(uid),
                _ => None,
            });
        let Some(uid) = expected else {
            b.sheet.set(Some(Sheet::AccountFor(
                app_core::accounts::Purpose::History,
            )));
            return;
        };
        self.toggling.set(true);
        let client = b.shell.client.get();
        let epoch = b.shell.identity_epoch.get_untracked();
        b.shell.owner.run(|| {
            spawn(async move {
                let result = client
                    .write(move |app| mobile_client::history::set_cloud_paused(app, uid, next))
                    .await;
                if b.shell.identity_epoch.try_get() != Some(epoch) {
                    return;
                }
                self.toggling.set(false);
                match result {
                    Ok(paused) => {
                        self.account.replace(Some(uid));
                        self.paused.set(Some(paused));
                        b.notify(if paused {
                            "已暂停平台观看记录"
                        } else {
                            "已恢复平台观看记录"
                        });
                    }
                    Err(RequestError::SignIn(_)) => b.sheet.set(Some(Sheet::AccountFor(
                        app_core::accounts::Purpose::History,
                    ))),
                    Err(error) => b.notify(describe(&error)),
                }
            });
        });
    }

    pub(in crate::features::feed) fn key_at(self, b: Browser, index: usize) -> Option<HistoryKey> {
        b.rows
            .with(|r| r.items.get(index).and_then(|c| c.history_key.clone()))
    }

    pub(in crate::features::feed) fn toggle(self, b: Browser, index: usize) -> bool {
        if !self.selecting.get_untracked() {
            return false;
        }
        if let Some(key) = self.key_at(b, index) {
            self.selected.update(|set| {
                if !set.remove(&key) {
                    set.insert(key);
                }
            });
        }
        true
    }

    pub(in crate::features::feed) fn available_keys(self, b: Browser) -> Vec<HistoryKey> {
        let mut keys = Vec::new();
        let mut seen = BTreeSet::new();
        b.rows.with(|r| {
            for item in &r.items {
                if let Some(key) = &item.history_key
                    && seen.insert(key.clone())
                {
                    keys.push(key.clone());
                }
            }
        });
        keys
    }

    pub(in crate::features::feed) fn all_selected(self, b: Browser) -> bool {
        b.count.get();
        let available = self.available_keys(b);
        !available.is_empty()
            && self
                .selected
                .with(|selected| available.iter().all(|key| selected.contains(key)))
    }

    pub(in crate::features::feed) fn select_all(self, b: Browser) {
        if untracked(|| self.all_selected(b)) {
            self.selected.set(BTreeSet::new());
        } else {
            self.selected
                .set(self.available_keys(b).into_iter().collect());
        }
    }

    pub(in crate::features::feed) fn delete_single(self, b: Browser, key: HistoryKey) {
        let expected = self
            .account
            .get()
            .or_else(|| match b.history.identity.get() {
                Some(app_core::accounts::Identity::Saved(uid)) => Some(uid),
                _ => None,
            });
        let Some(uid) = expected else {
            b.sheet.set(Some(Sheet::AccountFor(
                app_core::accounts::Purpose::History,
            )));
            return;
        };
        let client = b.shell.client.get();
        let epoch = b.shell.identity_epoch.get_untracked();
        let remove_key = key.clone();
        b.shell.owner.run(|| {
            spawn(async move {
                let result = client
                    .write(move |app| mobile_client::history::delete_cloud(app, uid, &[key]))
                    .await;
                if b.shell.identity_epoch.try_get() != Some(epoch) {
                    return;
                }
                match result {
                    Ok(()) => {
                        b.remove_cards(|card| card.history_key.as_ref() == Some(&remove_key));
                        b.notify("已删除观看记录");
                    }
                    Err(RequestError::SignIn(_)) => b.sheet.set(Some(Sheet::AccountFor(
                        app_core::accounts::Purpose::History,
                    ))),
                    Err(error) => b.notify(describe(&error)),
                }
            });
        });
    }

    pub(in crate::features::feed) fn mark(self, b: Browser, at: Position) -> View {
        let key = computed(move || {
            b.revision.get();
            self.key_at(b, at.index())
        });
        let checked = move || {
            key.with(|k| {
                k.as_ref()
                    .is_some_and(|key| self.selected.with(|s| s.contains(key)))
            })
        };
        view()
            .absolute()
            .inset_0()
            .bind_test_id(move || format!("cloud-history-select-{}", at.index()))
            .role(AccessibilityRole::Button)
            .label(move || {
                let index = at.index();
                b.rows.with(|r| {
                    r.items
                        .get(index)
                        .map_or_else(String::new, |c| format!("选择 {}", c.title))
                })
            })
            .accessibility_state(move || selection(checked()))
            .on_press(move || {
                b.shell.note_touch_input();
                self.toggle(b, at.index());
            })
            .rounded(px(tokens::radius::SM))
            .border_2()
            .border_color(move || {
                if checked() {
                    tokens::ACCENT.rgba()
                } else {
                    tokens::transparent()
                }
            })
            .child(when(
                move || key.with(Option::is_some),
                move || {
                    view()
                        .absolute()
                        .left(px(10.))
                        .top(px(10.))
                        .size(px(24.))
                        .border_1()
                        .border_color(tokens::INK)
                        .rounded(px(tokens::radius::SM))
                        .bg(move || {
                            if checked() {
                                tokens::ACCENT.rgba()
                            } else {
                                tokens::BG.rgba().opacity(0.8)
                            }
                        })
                        .items_center()
                        .justify_center()
                        .child(when(checked, move || {
                            icon(DONE, 17., || tokens::ON_ACCENT.rgba())
                        }))
                },
            ))
    }

    pub(in crate::features::feed) fn paused_badge(self) -> View {
        view()
            .test_id("cloud-history-paused-badge")
            .px(px(7.))
            .py(px(2.))
            .rounded(px(tokens::radius::SM))
            .bg(tokens::status::WARNING_TINT)
            .child(
                text("平台记录已暂停")
                    .text_size(px(12.))
                    .text_color(tokens::status::WARNING)
                    .number_of_lines(1),
            )
    }

    pub(in crate::features::feed) fn phone_strip(self, b: Browser) -> View {
        let ctx = b.shell.ui_ctx;
        let has_selected = move || self.selected.with(|s| !s.is_empty());
        view()
            .flex_none()
            .bg(tokens::CHROME)
            .border_b_1()
            .border_color(tokens::hairline)
            .px(px(tokens::space::SM))
            .py(px(5.))
            .child(
                when(self.selecting, move || {
                    view()
                        .test_id("cloud-history-batch-bar")
                        .flex_row()
                        .items_center()
                        .gap(px(tokens::space::XS))
                        .child(
                            crate::kit::controls::pill_button(
                                ctx,
                                None,
                                move || {
                                    if self.all_selected(b) {
                                        "取消全选"
                                    } else {
                                        "全选已加载"
                                    }
                                },
                                || false,
                                || false,
                                move || {
                                    b.shell.note_touch_input();
                                    self.select_all(b);
                                },
                            )
                            .test_id("cloud-history-select-all"),
                        )
                        .child(view().flex_1())
                        .child(
                            crate::kit::controls::pill_button(
                                ctx,
                                None,
                                move || format!("删除所选 ({})", self.selected.with(BTreeSet::len)),
                                || false,
                                || false,
                                move || {
                                    b.shell.note_touch_input();
                                    if self.selected.with_untracked(|s| !s.is_empty()) {
                                        b.sheet.set(Some(Sheet::CloudHistoryConfirm(false)));
                                    }
                                },
                            )
                            .disabled(move || !has_selected())
                            .opacity(move || if has_selected() { 1.0_f32 } else { 0.45_f32 })
                            .test_id("cloud-history-delete-selected"),
                        )
                        .child(
                            crate::kit::controls::pill_button(
                                ctx,
                                None,
                                "完成",
                                || false,
                                || false,
                                move || {
                                    b.shell.note_touch_input();
                                    self.finish();
                                },
                            )
                            .test_id("cloud-history-done"),
                        )
                })
                .otherwise(move || {
                    view()
                        .test_id("cloud-history-categories")
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .children(HistoryFilter::ALL.into_iter().enumerate().map(
                            move |(index, filter)| {
                                let active = move || {
                                    b.route.with(|r| {
                                        matches!(
                                            r,
                                            Browse::Library(Query::History { category, .. }, _)
                                                if *category == filter
                                        )
                                    })
                                };
                                crate::kit::controls::pill_button(
                                    ctx,
                                    None,
                                    filter.label(),
                                    || false,
                                    active,
                                    move || {
                                        b.shell.note_touch_input();
                                        let keyword = b.route.with_untracked(|r| {
                                            keyword(r).unwrap_or_default().to_owned()
                                        });
                                        b.go(Browse::Library(
                                            Query::History {
                                                category: filter,
                                                keyword,
                                            },
                                            String::new(),
                                        ));
                                    },
                                )
                                .test_id(&format!("cloud-history-cat-{index}"))
                            },
                        ))
                        .child(view().flex_1())
                        .child(when(
                            move || self.paused.get() == Some(true),
                            move || self.paused_badge(),
                        ))
                }),
            )
    }

    pub(in crate::features::feed) fn confirm_sheet(self, b: Browser, clear_all: bool) -> View {
        let confirm_action = signal(false);
        let busy = signal(false);
        let keys: Vec<HistoryKey> = if clear_all {
            Vec::new()
        } else {
            let selected = self.selected.get_untracked();
            self.available_keys(b)
                .into_iter()
                .filter(|k| selected.contains(k))
                .collect()
        };
        let count = keys.len();
        let keys_stored = stored(keys);
        let respond = move |yes: bool| {
            if busy.get_untracked() {
                return;
            }
            if !yes {
                b.sheet.set(None);
                return;
            }
            let expected = self
                .account
                .get()
                .or_else(|| match b.history.identity.get() {
                    Some(app_core::accounts::Identity::Saved(uid)) => Some(uid),
                    _ => None,
                });
            let Some(uid) = expected else {
                b.sheet.set(Some(Sheet::AccountFor(
                    app_core::accounts::Purpose::History,
                )));
                return;
            };
            busy.set(true);
            let client = b.shell.client.get();
            let epoch = b.shell.identity_epoch.get_untracked();
            let owner = Owner::current();
            let selected_keys = keys_stored.get();
            Owner::detached().run(|| {
                spawn(async move {
                    let result = if clear_all {
                        client
                            .write(move |app| mobile_client::history::clear_cloud(app, uid))
                            .await
                    } else {
                        let delete_keys = selected_keys.clone();
                        client
                            .write(move |app| {
                                mobile_client::history::delete_cloud(app, uid, &delete_keys)
                            })
                            .await
                    };
                    if b.shell.identity_epoch.try_get() != Some(epoch) {
                        return;
                    }
                    if owner.is_live() {
                        b.sheet.set(None);
                    }
                    match result {
                        Ok(()) => {
                            self.finish();
                            if clear_all {
                                b.reset_grid();
                                b.fetch(Load::Refresh);
                                b.notify("已清空云端历史");
                            } else {
                                let removed: BTreeSet<HistoryKey> =
                                    selected_keys.into_iter().collect();
                                b.remove_cards(|card| {
                                    card.history_key
                                        .as_ref()
                                        .is_some_and(|key| removed.contains(key))
                                });
                                b.notify(format!("已删除 {count} 条云端历史"));
                            }
                        }
                        Err(RequestError::SignIn(_)) => b.sheet.set(Some(Sheet::AccountFor(
                            app_core::accounts::Purpose::History,
                        ))),
                        Err(error) => b.notify(describe(&error)),
                    }
                });
            });
        };
        on_back_press(move || {
            respond(false);
            true
        });
        on_host_event("giligili.key", move |e| {
            if let Some(key) = e.as_str() {
                confirmation_key(key, confirm_action, respond);
            }
        });
        let (title, detail, action) = if clear_all {
            (
                "清空账号的全部云端观看记录？".to_owned(),
                "将清空该账号在哔哩哔哩平台的全部观看历史。本机记录和离线进度将保留。此操作无法撤销。",
                "清空",
            )
        } else {
            (
                format!("删除所选 {count} 条云端观看记录？"),
                "将从哔哩哔哩平台删除所选观看记录。本机记录和离线进度将保留。",
                "删除",
            )
        };
        confirmation_dialog(
            b.shell,
            title,
            Some(detail.into()),
            action,
            true,
            confirm_action,
            move || !busy.get(),
            respond,
        )
    }
}
