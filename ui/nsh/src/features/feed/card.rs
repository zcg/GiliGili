use super::*;
use crate::kit::media::{TileState, VideoCover, VideoTile};
impl Browser {
    pub(super) fn card(self, at: Position, directory: bool) -> View {
        let ctx = self.shell.ui_ctx;
        let focused = move || self.focused(Focus::Card(at.index()));
        let ranked = move || {
            self.shell.family == UiFamily::Phone
                && self.route.with(Browse::tab) == Some(Home::Ranking)
        };
        let read = move || {
            self.revision.get();
            let index = at.index();
            self.rows.with(|r| r.items.get(index).cloned())
        };
        if directory
            && self.shell.policy_untracked().is_tablet()
            && self.route.with_untracked(filters::users)
        {
            return view().child(dynamic(move || {
                let card = read()?;
                Some(
                    filters::user_card(self, card, focused, move || self.show(at.index()))
                        .bind_test_id(move || format!("video-card-{}", at.index())),
                )
            }));
        }
        if directory {
            let tile = social::tile(self, at, read, focused);
            if ctx.get_untracked().is_tv() {
                return tile;
            }
            let tile = tile.on_long_press(move || {
                if self.follows.selecting.get_untracked() {
                    return;
                }
                if let Some((_, shelf)) = self
                    .route
                    .with_untracked(relations::Follows::relation_route)
                    && let Some(uid) = read().and_then(|c| c.owner_id)
                {
                    self.shell.note_touch_input();
                    self.sheet.set(Some(Sheet::RelationUser(uid, shelf)));
                }
            });
            return view().w_full().child(tile).child(when(
                move || {
                    self.follows.selecting.get()
                        && self
                            .route
                            .with(relations::Follows::relation_route)
                            .is_some()
                },
                move || self.follows.mark(self, at),
            ));
        }
        let geo = self.geometry;
        let cover_size = computed(move || {
            let layout = geo.get();
            let display = layout.width * pixel_ratio();
            let width = if display <= 352. {
                352
            } else if display <= 480. {
                480
            } else {
                640
            };
            (width, layout.portrait)
        });
        let cover = VideoCover::new(ctx, move || {
            let Some(card) = read() else {
                return Default::default();
            };
            let (width, portrait) = cover_size.get();
            let cover = catalog::cover_url(card.cover.as_deref(), width, portrait);
            let mut item = video_item(&card, cover);
            if ctx.get().is_tablet() && self.route.with(library::history) {
                item.history = true;
                if self.history.list_mode.get() {
                    let date = item.badge.take();
                    let progress = ui_model::format::history_duration(item.duration, item.progress);
                    item.owner = [Some(item.owner), date, progress]
                        .into_iter()
                        .flatten()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                }
                if item.progress == Some(app_core::list::Progress::Completed) {
                    item.badge = Some(
                        item.badge
                            .map_or_else(|| "已看完".into(), |date| format!("已看完 · {date}")),
                    );
                }
            }
            if self.shell.family == UiFamily::LargeScreen
                && let Some(tab @ (Home::Anime | Home::Film)) = self.route.with(Browse::tab)
            {
                use app_core::pgc_browse::BrowseKind;
                let kind = if tab == Home::Anime {
                    BrowseKind::Anime
                } else {
                    BrowseKind::Film
                };
                item.owner =
                    ui_model::format::compact_pgc_details(std::slice::from_ref(&card.owner), kind);
            }
            item.fallback = Some(match card.target {
                Target::Creator(at)
                    if matches!(at.shelf, mobile_client::creator::Shelf::List(_)) =>
                {
                    (LIST, card.owner.chars().take(12).collect())
                }
                Target::Creator(_) => (PROFILE, "查看详情".into()),
                Target::Reading(_) => (CHAT, "阅读全文".into()),
                Target::Live(_) => (LIVE, "查看详情".into()),
                _ => (PLAY, "查看详情".into()),
            });
            item
        });
        let has_menu = move || {
            !self.route.with(|r| matches!(r, Browse::History(_)))
                && read().is_some_and(|c| matches!(c.target, Target::Online(_)))
        };
        let single = computed(move || {
            if self.shell.family == UiFamily::Phone {
                return false;
            }
            self.revision.get();
            let layout = geo.get();
            let row = at.index() / layout.columns * layout.columns;
            self.rows.with(|rows| {
                rows.items
                    .iter()
                    .skip(row)
                    .take(layout.columns)
                    .all(|c| layout.metrics.fits_title(&c.display_title()))
            })
        });
        let tile = VideoTile {
            cover,
            metrics: computed(move || geo.get().metrics),
        };
        let list_mode = move || {
            self.route.with(|r| {
                (library::favorites::active(ctx.get(), r) && self.favorites.list_mode.get())
                    || (ctx.get().is_tablet()
                        && library::history(r)
                        && self.history.list_mode.get())
            })
        };
        let is_dismissed = move || {
            read().is_some_and(|c| {
                let key = c.target.key();
                self.dismissed.with(|map| map.contains_key(&key))
            })
        };
        let card = view().w_full().child(
            when(is_dismissed, move || {
                let scale = TypeScale::for_distance(ctx.get().distance);
                view()
                    .w_full()
                    .min_h(px(88.))
                    .px(px(12.))
                    .py(px(12.))
                    .rounded(px(tokens::radius::MD))
                    .bg(tokens::SURFACE)
                    .border_1()
                    .border_color(tokens::hairline)
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .bind_test_id(move || format!("feed-dismissed-{}", at.index()))
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_center()
                            .gap(px(6.))
                            .child(
                                text("已减少类似推荐 ·")
                                    .text_size(px(scale.meta))
                                    .text_color(tokens::MUTED),
                            )
                            .child(
                                view()
                                    .px(px(10.))
                                    .py(px(4.))
                                    .rounded(px(tokens::radius::SM))
                                    .bg(tokens::active_fill_rgba())
                                    .hover(|s| s.bg(tokens::HOVER))
                                    .role(AccessibilityRole::Button)
                                    .label("撤销")
                                    .bind_test_id(move || format!("feed-undo-{}", at.index()))
                                    .on_press(move || {
                                        self.shell.note_touch_input();
                                        if let Some(card) = read() {
                                            self.undo_dismiss(card.target.key());
                                        }
                                    })
                                    .child(
                                        text("撤销")
                                            .text_size(px(scale.meta))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens::ACCENT),
                                    ),
                            ),
                    )
            })
            .otherwise(move || {
                when(list_mode, move || {
                    crate::kit::media::VideoRow {
                        cover,
                        width: computed(move || {
                            if ctx.get().content_width() < 510. {
                                112.
                            } else {
                                164.
                            }
                        }),
                    }
                    .render(
                        false,
                        focused,
                        || false,
                        move || {
                            self.shell.note_touch_input();
                            self.show(at.index())
                        },
                    )
                    .bind_test_id(move || format!("video-card-{}", at.index()))
                    .on_long_press(move || {
                        self.shell.note_touch_input();
                        self.options(at.index());
                    })
                    .on_context_menu(move |_: &ContextMenuEvent| {
                        self.shell.note_touch_input();
                        self.options(at.index());
                    })
                })
                .otherwise(move || {
                    tile.grid(
                        move || at.index(),
                        move || TileState {
                            focused: focused(),
                            ranked: ranked(),
                            editing: self.history.editing.get(),
                            has_menu: has_menu(),
                            creator: !self.history.editing.get()
                                && read()
                                    .is_some_and(|c| c.owner_id.is_some() && !c.owner.is_empty()),
                            single_line: single.get(),
                        },
                        move || {
                            self.shell.note_touch_input();
                            self.show(at.index())
                        },
                        move || {
                            self.shell.note_touch_input();
                            self.options(at.index())
                        },
                        move || {
                            if let Some(uid) = read().and_then(|c| c.owner_id) {
                                self.shell.note_touch_input();
                                self.focus.set(Focus::Card(at.index()));
                                self.open(Target::Creator(uid.into()));
                            }
                        },
                    )
                })
            }),
        );
        let card = card
            .child(when(
                move || {
                    !ctx.get().is_tv()
                        && self.shell.secure_storage
                        && self.route.with(library::watch_later)
                        && !self.watch_later_batch.selecting.get()
                        && read().is_some_and(|c| matches!(c.target, Target::Online(_)))
                },
                move || {
                    let pending = move || {
                        read().is_some_and(|c| {
                            let key = c.target.key();
                            self.watch_later_removing.with(|keys| keys.contains(&key))
                        })
                    };
                    view()
                        .absolute()
                        .top(px(8.))
                        .right(px(8.))
                        .size(px(28.))
                        .rounded_full()
                        .items_center()
                        .justify_center()
                        .bg(move || rgb(tokens::player::COVER_BADGE).opacity(0.76))
                        .hover(|s| s.bg(tokens::status::DANGER))
                        .active(|s| s.opacity(0.75))
                        .opacity(move || if pending() { 0.45_f32 } else { 1_f32 })
                        .disabled(pending)
                        .role(AccessibilityRole::Button)
                        .label("移出稍后再看")
                        .tooltip(crate::kit::controls::icon_hint("移出稍后再看"))
                        .bind_test_id(move || format!("watch-later-remove-{}", at.index()))
                        .on_press(move || {
                            self.shell.note_touch_input();
                            self.remove_watch_later(at.index());
                        })
                        .child(icon(CLOSE, 15., || rgb(tokens::player::INK)))
                },
            ))
            .child(when(
                move || {
                    !ctx.get().is_tv()
                        && self.shell.secure_storage
                        && self.route.with(library::cloud_history)
                        && !self.cloud_history.selecting.get()
                        && read().is_some_and(|c| c.history_key.is_some())
                },
                move || {
                    view()
                        .absolute()
                        .top(px(8.))
                        .right(px(8.))
                        .size(px(28.))
                        .rounded_full()
                        .items_center()
                        .justify_center()
                        .bg(move || rgb(tokens::player::COVER_BADGE).opacity(0.76))
                        .hover(|s| s.bg(tokens::status::DANGER))
                        .active(|s| s.opacity(0.75))
                        .role(AccessibilityRole::Button)
                        .label("删除观看记录")
                        .tooltip(crate::kit::controls::icon_hint("删除观看记录"))
                        .bind_test_id(move || format!("cloud-history-remove-{}", at.index()))
                        .on_press(move || {
                            self.shell.note_touch_input();
                            if let Some(key) = read().and_then(|c| c.history_key.clone()) {
                                self.cloud_history.delete_single(self, key);
                            }
                        })
                        .child(icon(CLOSE, 15., || rgb(tokens::player::INK)))
                },
            ))
            .child(when(
                move || {
                    self.route.with(library::watch_later) && self.watch_later_batch.selecting.get()
                },
                move || self.watch_later_batch.mark(self, at),
            ))
            .child(when(
                move || {
                    self.route.with(library::cloud_history) && self.cloud_history.selecting.get()
                },
                move || self.cloud_history.mark(self, at),
            ));
        if ctx.get_untracked().is_tv() {
            return card;
        }
        card.child(when(
            move || self.favorites.selecting.get(),
            move || self.favorites.mark(self, at),
        ))
    }
}
