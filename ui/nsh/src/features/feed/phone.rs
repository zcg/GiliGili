use super::*;

fn slide(old: &Browse, new: &Browse) -> f32 {
    fn position(route: &Browse) -> Option<(usize, usize)> {
        if chart(route) {
            return None;
        }
        if let Some(tab) = Tab::of(route) {
            return PHONE_TABS
                .iter()
                .position(|item| *item == tab.primary())
                .map(|i| (0, i));
        }
        if let Some(index) = social::phone_index(route) {
            return Some((1, index));
        }
        (route == &Browse::Mine).then_some((2, 0))
    }
    if let (Browse::Search(a), Browse::Search(b)) = (old, new) {
        return filters::slide(a, b);
    }
    match (position(old), position(new)) {
        (Some(a), Some(b)) if a < b => 16.,
        (Some(a), Some(b)) if a > b => -16.,
        (Some(_), None) => 22.,
        (None, Some(_)) => -18.,
        _ => 0.,
    }
}

impl Browser {
    pub(super) fn phone_workspace(self) -> View {
        let b = self;
        let shell = self.shell;
        let route = self.route;
        let ctx = shell.ui_ctx;
        let in_chart = computed(move || route.with(chart));
        let embedded_downloads = move || b.phone_downloads.get() && shell.offline;
        let embedded_search = move || b.search.get() && !embedded_downloads();
        let workspace = view()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .map(crate::kit::transition::changes(
                ctx,
                move || (embedded_search(), embedded_downloads()),
                |_, next| if next.0 || next.1 { 18. } else { -12. },
            ));
        let row = view().flex_1().min_h_0().flex_row().child(when(
            move || !b.geometry.get().bottom && !in_chart.get(),
            move || dynamic(move || b.rail(false)),
        ));
        view()
            .flex_1()
            .child(
                row.child(
                    workspace.child(
                        when(embedded_downloads, move || {
                            downloads::embedded_page(
                                shell,
                                b,
                                move || {
                                    b.detail.is_open()
                                        || b.gallery.visible()
                                        || b.sheet.get().is_some()
                                },
                                b.detail,
                                move || b.phone_downloads.set(false),
                            )
                        })
                        .otherwise(move || {
                            when(embedded_search, move || b.global_search()).otherwise(move || {
                                view()
                                    .flex_1()
                                    .min_w_0()
                                    .flex_col()
                                    .pt(move || {
                                        px(if route.get() == Browse::Mine {
                                            ctx.get().overscan_padding().top
                                        } else {
                                            0.
                                        })
                                    })
                                    .child(when(
                                        move || route.get() != Browse::Mine && !in_chart.get(),
                                        move || {
                                            when(
                                                move || route.with(Tab::of).is_some(),
                                                move || b.phone_header(false),
                                            )
                                            .otherwise(
                                                move || {
                                                    when(
                                                        move || {
                                                            route
                                                                .with(social::phone_index)
                                                                .is_some()
                                                        },
                                                        move || b.phone_header(true),
                                                    )
                                                    .otherwise(move || b.phone_subpage_bar())
                                                },
                                            )
                                        },
                                    ))
                                    .child(when(in_chart, move || b.chart_header()))
                                    .child(when(
                                        move || {
                                            route.with(|r| {
                                                library::keyword(r).is_some()
                                                    && !library::favorites::active(ctx.get(), r)
                                            })
                                        },
                                        move || {
                                            when(b.history.editing, move || b.history.batch(b))
                                                .otherwise(move || library::bar(b))
                                        },
                                    ))
                                    .child(when(
                                        move || {
                                            route.with(|r| library::favorites::active(ctx.get(), r))
                                        },
                                        move || b.favorites.phone_bar(b),
                                    ))
                                    .child(when(
                                        move || {
                                            route.with(library::watch_later)
                                                && b.watch_later_batch.selecting.get()
                                        },
                                        move || b.watch_later_batch.phone_bar(b),
                                    ))
                                    .child(when(
                                        move || {
                                            !in_chart.get()
                                                && route.with(|r| channels::controls(r).is_some())
                                        },
                                        move || channels::bar(b),
                                    ))
                                    .child(when(
                                        move || {
                                            route.with(|r| {
                                                matches!(r, Browse::Channel(Channel::Following(_)))
                                            })
                                        },
                                        move || b.sections.bar(b),
                                    ))
                                    .child(when(
                                        move || matches!(route.get(), Browse::Creator(_)),
                                        move || {
                                            view()
                                                .w_full()
                                                .flex_none()
                                                .pl(move || px(b.left_inset()))
                                                .pr(move || px(ctx.get().overscan_padding().right))
                                                .child(dynamic(move || {
                                                    if b.route.with(mine::space::own) {
                                                        b.space.header(b)
                                                    } else {
                                                        b.creator.view(b)
                                                    }
                                                }))
                                        },
                                    ))
                                    .child(when(
                                        move || {
                                            route.with(|r| {
                                                matches!(r, Browse::Social(_)) && social::topic(r)
                                            })
                                        },
                                        move || b.social.view(b),
                                    ))
                                    .child(b.refresh_failure())
                                    .child(when(
                                        move || route.with(social::timeline),
                                        move || b.following.strip(b, false),
                                    ))
                                    .child(
                                        view()
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .map(crate::kit::transition::changes(
                                                ctx,
                                                move || route.get(),
                                                slide,
                                            ))
                                            .pl(move || {
                                                if b.geometry.get().bottom || in_chart.get() {
                                                    px(ctx.get().overscan_padding().left)
                                                } else {
                                                    px(0.)
                                                }
                                            })
                                            .pr(move || px(ctx.get().overscan_padding().right))
                                            .child(
                                                when(
                                                    move || route.get() == Browse::Mine,
                                                    move || b.mine(),
                                                )
                                                .otherwise(move || {
                                                    swipe_from(shell, move |swipe, x| {
                                                        b.swipe(swipe, x)
                                                    })
                                                    .flex_1()
                                                    .min_w_0()
                                                    .min_h_0()
                                                    .child(dynamic(move || {
                                                        if let Some((uid, section)) =
                                                            route.with(mine::space::account)
                                                        {
                                                            return untracked(|| {
                                                                b.space.account(b, uid, section)
                                                            });
                                                        }
                                                        if route.with(social::directory) {
                                                            b.grid(true, false)
                                                        } else if route.with(social::posts) {
                                                            b.grid(false, true)
                                                        } else {
                                                            b.grid(false, false)
                                                        }
                                                    }))
                                                }),
                                            ),
                                    )
                                    .pb(move || {
                                        if b.geometry.get().bottom
                                            || route.with(|r| mine::space::account(r).is_some())
                                        {
                                            px(0.)
                                        } else {
                                            px(ctx.get().overscan_padding().bottom)
                                        }
                                    })
                                    .child(b.detail.audio_strip(shell))
                            })
                        }),
                    ),
                ),
            )
            .child(when(
                move || {
                    b.geometry.get().bottom
                        && !((b.search.get() || route.with(|r| mine::space::account(r).is_some()))
                            && keyboard_height().0 > 0.)
                },
                move || dynamic(move || b.rail(true)),
            ))
    }
    fn phone_header(self, social: bool) -> View {
        let ctx = self.shell.ui_ctx;
        let live = move || matches!(self.route.get(), Browse::Live(..));
        let private = move || !self.shell.preferences.with(|prefs| prefs.remember());
        view()
            .w_full()
            .flex_none()
            .bg(tokens::CHROME)
            .border_b_1()
            .border_color(tokens::hairline)
            .pt(move || px(ctx.get().overscan_padding().top))
            .pl(move || px(self.left_inset()))
            .pr(move || px(ctx.get().overscan_padding().right))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .h(move || px(ctx.get().top_bar_height()))
                    .test_id("phone-toolbar")
                    .child(self.phone_tabs(social))
                    .child(when(
                        move || social && self.shell.secure_storage,
                        move || self.social.compose_button(self),
                    )),
            )
            .child(when(
                move || !social && (live() || private()),
                move || {
                    view()
                        .w_full()
                        .h(move || {
                            px(if !live() {
                                28.
                            } else if ctx.get().window == crate::policy::WindowClass::ShortWide {
                                40.
                            } else {
                                44.
                            })
                        })
                        .child(
                            scroll()
                                .horizontal()
                                .scrollbar(false)
                                .w_full()
                                .h_full()
                                .child(
                                    view()
                                        .h_full()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(tokens::space::SM))
                                        .px(px(tokens::space::SM))
                                        .child(when(live, move || {
                                            let is_area = move || {
                                                matches!(
                                                    self.route.get(),
                                                    Browse::Live(
                                                        mobile_client::live::Browse::Area { .. }
                                                            | mobile_client::live::Browse::All,
                                                        _
                                                    )
                                                )
                                            };
                                            let area_focused =
                                                move || self.focused(Focus::Filter(2));
                                            view()
                                                .flex_row()
                                                .flex_none()
                                                .items_center()
                                                .gap(px(tokens::space::SM))
                                                .child(
                                                    crate::kit::SegmentedControl::new()
                                                        .compact(true)
                                                        .view(
                                                            ctx,
                                                            vec![
                                                                crate::kit::SegmentedItem::new(
                                                                    "关注",
                                                                )
                                                                .with_test_id("live-tab-following"),
                                                                crate::kit::SegmentedItem::new(
                                                                    "热门",
                                                                )
                                                                .with_test_id("live-tab-hot"),
                                                            ],
                                                            move || match self.route.get() {
                                                                Browse::Live(
                                                                    mobile_client::live::Browse::Following,
                                                                    _,
                                                                ) => Some(0),
                                                                Browse::Live(
                                                                    mobile_client::live::Browse::Hot,
                                                                    _,
                                                                ) => Some(1),
                                                                _ => None,
                                                            },
                                                            move |index| {
                                                                self.focused(Focus::Filter(index))
                                                            },
                                                            || true,
                                                            move |index| {
                                                                self.shell.note_touch_input();
                                                                channels::select_tab(self, index);
                                                            },
                                                        )
                                                        .h(move || px(32.))
                                                        .test_id("live-tab-segment"),
                                                )
                                                .child(
                                                    crate::kit::controls::button(
                                                        ctx,
                                                        Some(FILTER),
                                                        move || match self.route.get() {
                                                            Browse::Live(
                                                                mobile_client::live::Browse::Area {
                                                                    ..
                                                                },
                                                                name,
                                                            ) => name
                                                                .chars()
                                                                .take(10)
                                                                .collect::<String>(),
                                                            _ => "直播分区".to_owned(),
                                                        },
                                                        crate::kit::controls::ButtonVariant::Quiet,
                                                        area_focused,
                                                        is_area,
                                                        || true,
                                                        move || {
                                                            self.shell.note_touch_input();
                                                            channels::select_tab(self, 2);
                                                        },
                                                    )
                                                    .px(px(tokens::space::SM))
                                                    .gap(px(tokens::space::XS))
                                                    .child(icon(CHEVRON_DOWN, 13., move || {
                                                        if is_area()
                                                            || crate::kit::focus::shows_focus(
                                                                ctx.get(),
                                                                area_focused(),
                                                            )
                                                        {
                                                            tokens::ACCENT.rgba()
                                                        } else {
                                                            tokens::MUTED.rgba()
                                                        }
                                                    }))
                                                    .test_id("areas-open"),
                                                )
                                        }))
                                        .child(when(private, move || {
                                            text(move || {
                                                self.shell
                                                    .preferences
                                                    .with(|p| p.history_mode.label())
                                            })
                                            .text_color(tokens::status::WARNING)
                                            .text_size(px(13.))
                                        })),
                                ),
                        )
                },
            ))
    }

    fn phone_subpage_bar(self) -> View {
        let ctx = self.shell.ui_ctx;
        view()
            .flex_none()
            .bg(tokens::CHROME)
            .pt(move || px(ctx.get().overscan_padding().top))
            .pl(move || px(self.left_inset() + 4.))
            .pr(move || px(ctx.get().overscan_padding().right + 4.))
            .child(
                when(
                    move || matches!(self.route.get(), Browse::Search(_)),
                    move || filters::search_toolbar(self, self.search_tabs),
                )
                .otherwise(move || {
                    when(
                        move || {
                            self.route
                                .with(|r| library::favorites::active(ctx.get(), r))
                        },
                        move || self.phone_favorites_bar(),
                    )
                    .otherwise(move || {
                        view()
                            .flex_row()
                            .h(move || px(ctx.get().top_bar_height()))
                            .items_center()
                            .pl(move || {
                                px(if self.phone_library_root() {
                                    tokens::space::SM
                                } else {
                                    0.
                                })
                            })
                            .child(when(
                                move || !self.phone_library_root(),
                                move || self.tool_icon(BACK_TOOL, BACK, "返回", "browse-back"),
                            ))
                            .child(self.page_title())
                            .child(self.history.phone_tools(self))
                            .child(
                                when(
                                    move || matches!(self.route.get(), Browse::History(_)),
                                    move || self.history_tools(),
                                )
                                .otherwise(move || {
                                    when(
                                        move || {
                                            self.route.with(|r| {
                                                !matches!(r, Browse::Creator(_))
                                                    || creator::searchable(r)
                                            })
                                        },
                                        move || {
                                            self.tool_icon(
                                                SEARCH_TOOL,
                                                SEARCH,
                                                "搜索",
                                                "search-open",
                                            )
                                        },
                                    )
                                }),
                            )
                    })
                }),
            )
    }

    fn phone_favorites_bar(self) -> View {
        let ctx = self.shell.ui_ctx;
        let guest = move || self.load.with(FeedLoad::needs_sign_in);
        let searchable = move || !guest() && self.route.with(|r| library::keyword(r).is_some());
        let trigger = view()
            .flex_1()
            .min_w_0()
            .flex_row()
            .items_center()
            .child(when(guest, move || {
                text("收藏与订阅")
                    .test_id("favorites-heading")
                    .flex_1()
                    .min_w_0()
                    .text_size(move || px(TypeScale::for_distance(ctx.get().distance).section))
                    .text_color(tokens::INK)
                    .font_weight(tokens::TITLE_WEIGHT)
                    .number_of_lines(1)
            }))
            .child(when(
                move || !guest(),
                move || {
                    let focused = move || self.focused(Focus::Tool(DIRECTORY_TOOL));
                    let visual = crate::kit::focus::focus_chrome(
                        view()
                            .min_w_0()
                            .h(px(34.))
                            .px(px(6.))
                            .flex_row()
                            .items_center()
                            .gap(px(4.))
                            .child(
                                text(move || self.favorites.phone_title(self))
                                    .test_id("favorites-heading")
                                    .flex_shrink(1.)
                                    .min_w_0()
                                    .text_size(move || {
                                        px(TypeScale::for_distance(ctx.get().distance).section)
                                    })
                                    .text_color(tokens::INK)
                                    .font_weight(tokens::TITLE_WEIGHT)
                                    .number_of_lines(1),
                            )
                            .child(icon(CHEVRON_DOWN, 14., || tokens::MUTED.rgba())),
                        ctx,
                        focused,
                        || false,
                        tokens::radius::SM,
                    )
                    .pointer_events(PointerEvents::None);
                    view()
                        .test_id("favorites-toggle")
                        .min_w_0()
                        .h(px(44.))
                        .justify_center()
                        .role(AccessibilityRole::Button)
                        .label(move || self.favorites.phone_title(self))
                        .accessibility_state(move || selection(focused()))
                        .active(|s| s.opacity(0.76))
                        .on_press(move || {
                            self.shell.note_touch_input();
                            self.select_tool(DIRECTORY_TOOL);
                        })
                        .child(visual)
                },
            ));
        view()
            .flex_row()
            .h(move || px(ctx.get().top_bar_height()))
            .items_center()
            .gap(px(4.))
            .pl(move || {
                px(if self.phone_library_root() {
                    tokens::space::SM
                } else {
                    0.
                })
            })
            .child(when(
                move || !self.phone_library_root(),
                move || self.tool_icon(BACK_TOOL, BACK, "返回", "browse-back"),
            ))
            .child(trigger)
            .child(when(searchable, move || {
                self.tool_icon(SEARCH_TOOL, SEARCH, "搜索收藏夹", "favorites-search")
            }))
    }
}
