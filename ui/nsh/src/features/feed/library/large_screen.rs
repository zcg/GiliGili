use super::*;
enum Item {
    Visit(String, &'static str, bool, Browse),
    AutoRemoveWatchLater,
    Folder(String, bool),
    Subscriptions(String, bool),
    WatchLaterManage,
    WatchLaterCleanup,
    WatchLaterAll,
    WatchLaterBatch,
    WatchLaterDone,
    CloudHistoryPausedBadge,
    CloudHistoryTogglePause,
    CloudHistoryManage,
    CloudHistoryClear,
    CloudHistoryAll,
    CloudHistoryDeleteSelected,
    CloudHistoryDone,
    Queue,
    Layout,
    Account,
    Clear,
}

const SECTIONS: [usize; 3] = [0, 1, 3];

pub(in crate::features::feed) fn swipe_target(
    swipe: Swipe,
    current: usize,
    secure: bool,
) -> Option<usize> {
    swipe.index(&SECTIONS[..if secure { 3 } else { 1 }], current)
}

fn items(b: Browser, route: &Browse, queue: bool) -> Vec<Item> {
    if watch_later(route) && b.watch_later_batch.selecting.get() {
        return vec![
            Item::WatchLaterAll,
            Item::WatchLaterBatch,
            Item::WatchLaterDone,
        ];
    }
    if cloud_history(route) && b.cloud_history.selecting.get() {
        return vec![
            Item::CloudHistoryAll,
            Item::CloudHistoryDeleteSelected,
            Item::CloudHistoryDone,
        ];
    }
    let mut rows = vec![];
    let tv = b.shell.policy_untracked().is_tv();
    match route {
        Browse::Library(
            query @ Query::Favorites {
                folder,
                order,
                keyword,
            },
            name,
        ) => {
            rows.push(Item::Folder(
                if name.is_empty() {
                    query.label().into()
                } else {
                    name.clone()
                },
                true,
            ));
            if tv {
                rows.push(Item::Subscriptions("订阅合集".into(), false));
            }
            for (i, sort) in Sort::ALL.iter().copied().enumerate() {
                rows.push(Item::Visit(
                    format!("favorite-order-{i}"),
                    sort.label(),
                    sort == *order,
                    Browse::Library(
                        Query::Favorites {
                            folder: *folder,
                            order: sort,
                            keyword: keyword.clone(),
                        },
                        name.clone(),
                    ),
                ));
            }
        }
        Browse::Library(Query::Collection(c), name) => {
            rows.push(Item::Folder("我的收藏夹".into(), false));
            if tv {
                rows.push(Item::Subscriptions(
                    if name.is_empty() {
                        "订阅合集".into()
                    } else {
                        name.clone()
                    },
                    true,
                ));
            }
            if c.season() {
                for (i, (reverse, label)) in
                    [(false, "正序"), (true, "倒序")].into_iter().enumerate()
                {
                    rows.push(Item::Visit(
                        format!("favorite-order-{i}"),
                        label,
                        c.reverse == reverse,
                        Browse::Library(
                            Query::Collection(library::Collection {
                                reverse,
                                ..c.clone()
                            }),
                            name.clone(),
                        ),
                    ));
                }
            } else {
                for (i, sort) in Sort::ALL.iter().copied().enumerate() {
                    rows.push(Item::Visit(
                        format!("favorite-order-{i}"),
                        sort.label(),
                        sort == c.order,
                        Browse::Library(
                            Query::Collection(library::Collection {
                                order: sort,
                                ..c.clone()
                            }),
                            name.clone(),
                        ),
                    ));
                }
            }
        }
        _ => {
            for i in SECTIONS {
                if i >= sections(b.shell.secure_storage) {
                    continue;
                }
                let active =
                    controls(route, b.shell.secure_storage).is_some_and(|(active, _)| active == i);
                rows.push(Item::Visit(
                    format!("library-section-{i}"),
                    LABELS[i],
                    active,
                    section(i),
                ));
            }
            if let Browse::Library(
                Query::WatchLater {
                    unfinished,
                    oldest,
                    keyword,
                },
                _,
            ) = route
            {
                for (i, (title, active, remaining, reverse)) in [
                    ("未看完", *unfinished, !*unfinished, *oldest),
                    ("最近添加", !*oldest, *unfinished, false),
                    ("最早添加", *oldest, *unfinished, true),
                ]
                .into_iter()
                .enumerate()
                {
                    rows.push(Item::Visit(
                        format!("watch-later-{i}"),
                        title,
                        active,
                        Browse::Library(
                            Query::WatchLater {
                                unfinished: remaining,
                                oldest: reverse,
                                keyword: keyword.clone(),
                            },
                            String::new(),
                        ),
                    ));
                }
                if b.shell.tv && b.shell.secure_storage {
                    rows.push(Item::AutoRemoveWatchLater);
                }
                if b.shell.policy_untracked().is_tablet() && b.shell.secure_storage {
                    if queue {
                        rows.push(Item::WatchLaterManage);
                    }
                    rows.push(Item::WatchLaterCleanup);
                }
            } else if let Browse::Library(Query::History { category, keyword }, _) = route {
                for (i, filter) in HistoryFilter::ALL.into_iter().enumerate() {
                    rows.push(Item::Visit(
                        format!("cloud-history-cat-{i}"),
                        filter.label(),
                        *category == filter,
                        Browse::Library(
                            Query::History {
                                category: filter,
                                keyword: keyword.clone(),
                            },
                            String::new(),
                        ),
                    ));
                }
            }
        }
    }
    if b.shell.policy_untracked().is_tablet() && history(route) {
        if cloud_history(route) && b.cloud_history.paused.get() == Some(true) {
            rows.push(Item::CloudHistoryPausedBadge);
        }
        if queue {
            rows.push(Item::Layout);
        }
        if b.shell.secure_storage {
            if cloud_history(route) {
                rows.push(Item::CloudHistoryTogglePause);
                if queue {
                    rows.push(Item::CloudHistoryManage);
                    rows.push(Item::CloudHistoryClear);
                }
            }
            rows.push(Item::Account);
        }
        if matches!(route, Browse::History(s) if s.is_empty()) && queue {
            rows.push(Item::Clear);
        }
    }
    if queue {
        rows.push(Item::Queue);
    }
    rows
}

pub(super) fn range(b: Browser, route: &Browse, queue: bool) -> (usize, usize) {
    let entries = untracked(|| items(b, route, queue));
    (
        entries
            .iter()
            .position(|i| {
                matches!(
                    i,
                    Item::Folder(_, true)
                        | Item::Subscriptions(_, true)
                        | Item::Visit(_, _, true, _)
                )
            })
            .unwrap_or(0),
        entries.len().saturating_sub(1),
    )
}

pub(super) fn activate(b: Browser, index: usize) {
    let route = b.route.get_untracked();
    let queue = b.count.get_untracked() > 0 && !b.history.editing.get_untracked();
    if let Some(item) = untracked(|| items(b, &route, queue)).into_iter().nth(index) {
        match item {
            Item::Visit(id, _, selected, next) if !selected || id == "watch-later-0" => b.go(next),
            Item::AutoRemoveWatchLater => b.toggle_watch_later_auto_remove(),
            Item::Folder(_, _) => b.sheet.set(Some(Sheet::Library(Mode::Folders))),
            Item::Subscriptions(_, _) => b.sheet.set(Some(Sheet::Library(Mode::Subscriptions))),
            Item::WatchLaterManage => {
                b.watch_later_batch.enter(b);
                b.focus.set(Focus::Filter(0));
            }
            Item::WatchLaterCleanup => b.sheet.set(Some(Sheet::WatchLaterCleanup(None))),
            Item::WatchLaterAll => b.watch_later_batch.select_all(b),
            Item::WatchLaterBatch => {
                if b.watch_later_batch
                    .selected
                    .with_untracked(|s| !s.is_empty())
                {
                    b.sheet.set(Some(Sheet::WatchLaterBatch));
                }
            }
            Item::WatchLaterDone => {
                b.watch_later_batch.finish();
                b.focus.set(Focus::Filter(0));
            }
            Item::CloudHistoryPausedBadge => b.cloud_history.toggle_paused(b),
            Item::CloudHistoryTogglePause => b.cloud_history.toggle_paused(b),
            Item::CloudHistoryManage => {
                b.cloud_history.enter(b);
                b.focus.set(Focus::Filter(0));
            }
            Item::CloudHistoryClear => b.sheet.set(Some(Sheet::CloudHistoryConfirm(true))),
            Item::CloudHistoryAll => b.cloud_history.select_all(b),
            Item::CloudHistoryDeleteSelected => {
                if b.cloud_history.selected.with_untracked(|s| !s.is_empty()) {
                    b.sheet.set(Some(Sheet::CloudHistoryConfirm(false)));
                }
            }
            Item::CloudHistoryDone => {
                b.cloud_history.finish();
                b.focus.set(Focus::Filter(0));
            }
            Item::Queue => b.offer_queue(None),
            Item::Account => b.sheet.set(Some(Sheet::AccountFor(
                app_core::accounts::Purpose::History,
            ))),
            Item::Clear => b.history.ask(None),
            Item::Layout => {
                let first = b.visible.get().map_or(0, |(first, _)| first);
                b.history.list_mode.update(|list| *list = !*list);
                b.restore.start(async move {
                    next_frame().await;
                    if first < b.count.get_untracked() {
                        b.list
                            .scroll_to_index(first as u32, Percentage(0.), px(0.), false);
                    }
                });
            }
            _ => {}
        }
    }
}

pub(in crate::features::feed) fn large_bar(b: Browser) -> View {
    let bar = crate::kit::navigation::SectionBar::new(b.shell);
    bar.view(
        move || {
            if b.shell.policy().is_tablet() && b.route.with(history) {
                b.shell.policy().grid_margin()
            } else {
                b.geometry.get().margin + TileMetrics::INSET
            }
        },
        dynamic(move || {
            let entries = items(
                b,
                &b.route.get(),
                b.count.get() > 0 && !b.history.editing.get(),
            );
            let mut line = bar.line();
            let mut pushed_spacer = false;
            for (i, item) in entries.into_iter().enumerate() {
                let focused = move || b.focused(Focus::Filter(i));
                let press = move || {
                    b.shell.note_touch_input();
                    select(b, i);
                };
                match item {
                    Item::Queue => line = line.child(playlist::button(b, i)),
                    Item::WatchLaterManage => {
                        if !pushed_spacer {
                            pushed_spacer = true;
                            line = line.child(view().flex_1());
                        }
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                "批量管理",
                                focused,
                                || false,
                                press,
                            )
                            .test_id("watch-later-manage"),
                        );
                    }
                    Item::WatchLaterCleanup => {
                        if !pushed_spacer {
                            pushed_spacer = true;
                            line = line.child(view().flex_1());
                        }
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                "清理",
                                focused,
                                || false,
                                press,
                            )
                            .test_id("watch-later-cleanup"),
                        );
                    }
                    Item::WatchLaterAll => {
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                if b.watch_later_batch.all_selected(b) {
                                    "取消全选"
                                } else {
                                    "全选已加载"
                                },
                                focused,
                                || false,
                                press,
                            )
                            .test_id("watch-later-select-all"),
                        );
                    }
                    Item::WatchLaterBatch => {
                        let count = b.watch_later_batch.selected.with(HashSet::len);
                        line = line.child(view().flex_1()).child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                format!("管理所选 ({count})"),
                                focused,
                                || false,
                                press,
                            )
                            .disabled(move || count == 0)
                            .opacity(if count == 0 { 0.45_f32 } else { 1.0_f32 })
                            .test_id("watch-later-batch-actions"),
                        );
                    }
                    Item::WatchLaterDone => {
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                "完成",
                                focused,
                                || false,
                                press,
                            )
                            .test_id("watch-later-done"),
                        );
                    }
                    Item::CloudHistoryPausedBadge => {
                        if !pushed_spacer {
                            pushed_spacer = true;
                            line = line.child(view().flex_1());
                        }
                        line = line.child(b.cloud_history.paused_badge());
                    }
                    Item::CloudHistoryTogglePause => {
                        if !pushed_spacer {
                            pushed_spacer = true;
                            line = line.child(view().flex_1());
                        }
                        let paused = b.cloud_history.paused.get() == Some(true);
                        let toggling = b.cloud_history.toggling.get();
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                if paused {
                                    "恢复平台观看记录"
                                } else {
                                    "暂停平台观看记录"
                                },
                                focused,
                                move || paused,
                                press,
                            )
                            .disabled(move || toggling)
                            .test_id("cloud-history-toggle-pause"),
                        );
                    }
                    Item::CloudHistoryManage => {
                        if !pushed_spacer {
                            pushed_spacer = true;
                            line = line.child(view().flex_1());
                        }
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                "批量管理",
                                focused,
                                || false,
                                press,
                            )
                            .test_id("cloud-history-manage"),
                        );
                    }
                    Item::CloudHistoryClear => {
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                "清空",
                                focused,
                                || false,
                                press,
                            )
                            .test_id("cloud-history-clear-all"),
                        );
                    }
                    Item::CloudHistoryAll => {
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                if b.cloud_history.all_selected(b) {
                                    "取消全选"
                                } else {
                                    "全选已加载"
                                },
                                focused,
                                || false,
                                press,
                            )
                            .test_id("cloud-history-select-all"),
                        );
                    }
                    Item::CloudHistoryDeleteSelected => {
                        let count = b
                            .cloud_history
                            .selected
                            .with(std::collections::BTreeSet::len);
                        line = line.child(view().flex_1()).child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                format!("删除所选 ({count})"),
                                focused,
                                || false,
                                press,
                            )
                            .disabled(move || count == 0)
                            .opacity(if count == 0 { 0.45_f32 } else { 1.0_f32 })
                            .test_id("cloud-history-delete-selected"),
                        );
                    }
                    Item::CloudHistoryDone => {
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                "完成",
                                focused,
                                || false,
                                press,
                            )
                            .test_id("cloud-history-done"),
                        );
                    }
                    Item::Layout => {
                        let list = b.history.list_mode.get();
                        if !pushed_spacer {
                            pushed_spacer = true;
                            line = line.child(view().flex_1());
                        }
                        line = line.child(
                            crate::kit::controls::sized_icon_button(
                                b.shell.ui_ctx,
                                if list { MEDIA_IMAGE } else { LIST },
                                if list { "网格视图" } else { "列表视图" },
                                36.,
                                focused,
                                || false,
                                press,
                            )
                            .test_id("history-layout"),
                        );
                    }
                    Item::Account => {
                        if !pushed_spacer {
                            pushed_spacer = true;
                            line = line.child(view().flex_1());
                        }
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                "切换同步账号",
                                focused,
                                || false,
                                press,
                            )
                            .test_id("history-account"),
                        );
                    }
                    Item::Clear => {
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                "清空",
                                focused,
                                || false,
                                press,
                            )
                            .test_id("history-clear-all"),
                        );
                    }
                    Item::Folder(title, active) => {
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                title,
                                focused,
                                move || active,
                                move || {
                                    b.shell.note_touch_input();
                                    select(b, i);
                                },
                            )
                            .child(icon(CHEVRON_DOWN, 13., move || {
                                if active {
                                    tokens::ACCENT.rgba()
                                } else {
                                    tokens::MUTED.rgba()
                                }
                            }))
                            .test_id("library-filters"),
                        )
                    }
                    Item::AutoRemoveWatchLater => {
                        let enabled = b.shell.preferences.with(|p| p.watch_later_auto_remove);
                        line = line.child(bar.divider()).child(bar.tab(
                            "watch-later-auto-remove",
                            "播完自动移出",
                            enabled,
                            focused,
                            move || select(b, i),
                        ));
                    }
                    Item::Subscriptions(title, active) => {
                        line = line.child(
                            crate::kit::controls::pill_button(
                                b.shell.ui_ctx,
                                None,
                                title,
                                focused,
                                move || active,
                                move || {
                                    b.shell.note_touch_input();
                                    select(b, i);
                                },
                            )
                            .child(icon(CHEVRON_DOWN, 13., move || {
                                if active {
                                    tokens::ACCENT.rgba()
                                } else {
                                    tokens::MUTED.rgba()
                                }
                            }))
                            .test_id("library-subscriptions"),
                        )
                    }
                    Item::Visit(id, title, active, _) => {
                        if id == "watch-later-0"
                            || id == "favorite-order-0"
                            || id == "cloud-history-cat-0"
                        {
                            line = line.child(bar.divider());
                        }
                        line =
                            line.child(bar.tab(&id, title, active, focused, move || select(b, i)));
                    }
                }
            }
            line
        }),
    )
    .test_id("library-sections")
}
