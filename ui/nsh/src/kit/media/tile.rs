use super::*;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub struct TileState {
    pub focused: bool,
    pub ranked: bool,
    pub editing: bool,
    pub has_menu: bool,
    pub creator: bool,
    pub single_line: bool,
}

#[derive(Clone, Copy)]
pub struct VideoTile {
    pub cover: VideoCover,
    pub metrics: Memo<TileMetrics>,
}
impl VideoTile {
    pub fn grid(
        self,
        index: impl Fn() -> usize + Copy + 'static,
        state: impl Fn() -> TileState + 'static,
        open: impl Fn() + 'static,
        options: impl Fn() + Copy + 'static,
        creator: impl Fn() + Copy + 'static,
    ) -> View {
        let state = computed(state);
        let focused = move || state.get().focused;
        let ranked = move || state.get().ranked;
        let editing = move || state.get().editing;
        let hovered = signal(false);
        let ctx = self.cover.ctx;
        let policy = ctx.get_untracked();
        let overflow = policy.card_shows_overflow_button();
        let has_menu = move || {
            state.get().has_menu && (overflow || policy.is_tv() && (focused() || hovered.get()))
        };
        let geo = self.metrics;
        let large = policy.family() == UiFamily::LargeScreen;
        let read = move || self.cover.data.get();
        let summary = move || {
            let summary = self.cover.data.get().summary();
            if ranked() {
                format!("第 {} 名，{summary}", index() + 1)
            } else {
                summary
            }
        };
        let art = self
            .cover
            .render(
                Format::Grid,
                move || {
                    if large {
                        11. * geo.get().scale
                    } else {
                        TypeScale::for_distance(ctx.get().distance).badge
                    }
                },
                move || geo.get().portrait,
            )
            .w_full()
            .child(dynamic(move || {
                if ranked() || geo.get().portrait {
                    return None;
                }
                if !ctx.get().is_tv() && read().history {
                    return None;
                }
                let badge = read().badge.clone()?;
                let live = (!large || ctx.get().is_tablet()) && badge == "直播中";
                if !large && !live {
                    return None;
                }
                let base = view().absolute().left(px(6.)).top(px(6.)).py(px(2.));
                let base = if live {
                    base.flex_row()
                        .items_center()
                        .gap(px(4.))
                        .px(px(6.))
                        .rounded(px(tokens::radius::XS))
                        .bg(rgb(0x101318).opacity(0.76))
                        .child(view().size(px(5.)).rounded_full().bg(rgb(0xff797d)))
                } else {
                    base.px(px(5.))
                        .rounded(px(4.))
                        .bg(move || tokens::CHROME.rgba().opacity(0.85))
                };
                Some(
                    base.child(
                        text(badge)
                            .number_of_lines(1)
                            .text_size(move || px(11. * geo.get().scale))
                            .text_color(move || {
                                if live {
                                    rgb(0xffffff)
                                } else {
                                    tokens::INK.rgba()
                                }
                            }),
                    ),
                )
            }))
            .child(dynamic(move || {
                if !large || !geo.get().portrait {
                    return None;
                }
                let label = read().badge.clone()?;
                Some(PosterCard::badge(label, geo.get().scale))
            }))
            .child(when(ranked, move || {
                view()
                    .absolute()
                    .top(px(6.))
                    .left(px(6.))
                    .rounded(px(tokens::radius::XS))
                    .px(px(7.))
                    .py(px(3.))
                    .bg(move || {
                        if index() < 3 {
                            tokens::ACCENT_ACTIVE.rgba()
                        } else {
                            rgb(tokens::player::COVER_BADGE)
                                .opacity(tokens::player::COVER_BADGE_ALPHA)
                        }
                    })
                    .child(
                        text(move || (index() + 1).to_string())
                            .text_size(
                                move || px(TypeScale::for_distance(ctx.get().distance).label),
                            )
                            .text_color(rgb(tokens::player::INK))
                            .font_weight(FontWeight::BOLD)
                            .number_of_lines(1),
                    )
            }));
        let caption = if large {
            self.large_caption(state, hovered, index, creator, options)
        } else {
            view()
                .child(
                    ui_nsh_widgets::tile_title(
                        text(move || read().title.clone()),
                        move || ui_nsh_widgets::TitleMetrics {
                            size: geo.get().title,
                            line_height: geo.get().title_line(),
                            single_line: state.get().single_line,
                        },
                        FontWeight(design::CARD_WEIGHT),
                        tokens::INK,
                    )
                    .mt(px(design::TITLE_GAP)),
                )
                .child(
                    self.metadata(
                        state,
                        text(move || read().owner.clone())
                            .number_of_lines(1)
                            .flex_1()
                            .min_w_0()
                            .text_color(tokens::MUTED)
                            .text_size(move || px(geo.get().metadata)),
                    ),
                )
        };
        let base = VideoCard::content(summary, art, caption)
            .p(move || {
                px(if large {
                    TileMetrics::INSET
                        - if shows_focus(ctx.get(), focused()) {
                            2.
                        } else {
                            1.
                        }
                } else {
                    0.
                })
            })
            .bind_test_id(move || format!("video-card-{}", index()))
            .accessibility_state(move || selection(shows_focus(ctx.get(), focused())))
            .child(when(editing, || {
                view()
                    .absolute()
                    .top(px(10.))
                    .right(px(10.))
                    .size(px(36.))
                    .rounded_full()
                    .pointer_events(PointerEvents::None)
                    .items_center()
                    .justify_center()
                    .bg(move || tokens::status::DANGER_TINT.rgba().opacity(0.92))
                    .child(icon(ERASE, 20., || tokens::status::DANGER.rgba()))
            }));

        let primary = if large {
            VideoCard::interactive(
                base,
                move || shows_focus(ctx.get(), focused()),
                tile_surface,
                open,
                options,
            )
        } else {
            let base = with_card_menu(base.on_press(open), options);
            focus_card_chrome(base, ctx, focused, tokens::radius::LG).bg(move || {
                if shows_focus(ctx.get(), focused()) {
                    tokens::FOCUS_SURFACE.rgba()
                } else {
                    tile_surface()
                }
            })
        };
        let wrapper = view().w_full().child(primary);
        if large {
            return wrapper
                .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
                .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
                .child(when(has_menu, move || {
                    more_button("更多卡片操作", options)
                        .bind_test_id(move || format!("card-more-{}", index()))
                        .right_0()
                        .bottom_0()
                        .items_center()
                        .justify_center()
                        .w(move || px(geo.get().menu_width() + TileMetrics::INSET))
                        .h(move || {
                            px(design::METADATA_HEIGHT * geo.get().scale + 2. * TileMetrics::INSET)
                        })
                        .pr(px(TileMetrics::INSET))
                        .child(icon(MORE_HORIZ, 18., || tokens::MUTED.rgba()))
                }));
        }
        if !overflow {
            return wrapper;
        }
        wrapper.child(when(has_menu, move || {
            more_button("更多卡片操作", options)
                .bottom_0()
                .right_0()
                .bind_test_id(move || format!("card-more-{}", index()))
                .w(px(32.))
                .h(px(36.))
                .flex_row()
                .items_end()
                .justify_end()
                .pr(px(2.))
                .pb(move || {
                    px(
                        ((geo.get().metadata * 2. - 16.) / 2. + tokens::focus::POINTER_BORDER)
                            .max(4.),
                    )
                })
                .child(icon(MORE_VERT, 16., || tokens::MUTED.rgba()))
        }))
    }
    fn large_caption(
        self,
        state: Memo<TileState>,
        hovered: Signal<bool>,
        index: impl Fn() -> usize + Copy + 'static,
        creator: impl Fn() + Copy + 'static,
        options: impl Fn() + Copy + 'static,
    ) -> View {
        let policy = self.cover.ctx.get_untracked();
        let reserve_menu = policy.is_tv() || policy.card_shows_overflow_button();
        let geo = self.metrics;
        let data = self.cover.data;
        let meta_height = move || design::METADATA_HEIGHT * geo.get().scale;
        let owner = move || {
            dynamic(move || {
                let portrait = geo.get().portrait;
                ui_nsh_widgets::tile_owner(
                    move || data.get().owner.clone(),
                    move || geo.get().scale,
                    portrait,
                    (if portrait { tokens::MUTED } else { tokens::INK }).rgba(),
                )
            })
        };
        ui_nsh_widgets::tile_caption(
            move || data.get().title.clone(),
            move || ui_nsh_widgets::TitleMetrics {
                size: geo.get().title,
                line_height: geo.get().title_line(),
                single_line: state.get().single_line,
            },
            FontWeight(design::CARD_WEIGHT),
            move || {
                (if hovered.get() {
                    tokens::ACCENT
                } else {
                    tokens::INK
                })
                .rgba()
            },
            self.metadata(
                state,
                when(
                    move || state.get().creator,
                    move || {
                        view()
                            .flex_1()
                            .min_w_0()
                            .h(move || px(meta_height()))
                            .justify_center()
                            .role(AccessibilityRole::Button)
                            .bind_test_id(move || format!("card-owner-{}", index()))
                            .label(move || format!("打开 {} 的主页", data.get().owner))
                            .tooltip(super::super::controls::icon_hint("打开 UP 主空间"))
                            .on_press(creator)
                            .when(!reserve_menu, |v| with_card_menu(v, options))
                            .hover(|v| v.bg(tokens::SELECTION))
                            .child(owner())
                    },
                )
                .otherwise(move || view().flex_1().min_w_0().child(owner())),
            ),
        )
        .mt(move || px(design::TITLE_GAP * geo.get().scale))
    }
    fn metadata(self, state: Memo<TileState>, owner: impl IntoElement) -> View {
        let geo = self.metrics;
        let policy = self.cover.ctx.get_untracked();
        let phone = policy.is_phone();
        let reserve_menu = policy.is_tv() || policy.card_shows_overflow_button();
        let menu = move || {
            if !reserve_menu || !state.get().has_menu {
                0.
            } else if phone {
                18.
            } else {
                geo.get().menu_width()
            }
        };
        let gap = move || {
            if phone {
                6.
            } else if geo.get().width < 210. {
                2.
            } else {
                4.
            }
        };
        let extras = computed(move || {
            let video = self.cover.data.get();
            if (phone && video.history)
                || (video.views.is_none()
                    && video.danmaku.is_none()
                    && (phone || video.published.is_none()))
            {
                return (None, None, None);
            }
            let g = geo.get();
            let scale = font_scale();
            let font = format!("{}px sans-serif", g.metadata * scale);
            let owner_size = if phone { g.metadata } else { 12. * g.scale };
            let owner_width = video.owner.chars().take(5).count() as f32 * owner_size * scale;
            let mut remaining = g.inner_width - menu() - owner_width;
            let mut fits = |count: &u64| {
                let needed = measure_text(&font, &number(*count)).0 + g.metadata + 3. + gap();
                if needed > remaining {
                    return false;
                }
                remaining -= needed;
                true
            };
            let views = video.views.filter(|n| fits(n) || policy.is_tv());
            let chat = video
                .danmaku
                .filter(|n| (video.views.is_none() || views.is_some()) && fits(n));
            let date = video
                .published
                .as_ref()
                .filter(|_| !phone)
                .map(|date| {
                    if views.is_some() || chat.is_some() {
                        format!("· {date}")
                    } else {
                        date.clone()
                    }
                })
                .filter(|date| measure_text(&font, date).0 + gap() <= remaining);
            (views, chat, date)
        });
        ui_nsh_widgets::tile_metadata(
            move || px(gap()),
            move || {
                px(if phone {
                    geo.get().metadata * 2.
                } else {
                    design::METADATA_HEIGHT * geo.get().scale
                })
            },
            move || px(menu()),
        )
        .child(owner)
        .child(when(
            move || extras.with(|e| e.0.is_some()),
            move || metric(geo, EYE, tokens::MUTED, move || extras.with(|e| e.0)),
        ))
        .child(when(
            move || extras.with(|e| e.1.is_some()),
            move || metric(geo, CHAT, tokens::MUTED, move || extras.with(|e| e.1)),
        ))
        .child(when(
            move || extras.with(|e| e.2.is_some()),
            move || {
                text(move || extras.get().2.unwrap_or_default())
                    .number_of_lines(1)
                    .text_color(tokens::MUTED)
                    .text_size(move || px(geo.get().metadata))
            },
        ))
    }
}

fn tile_surface() -> Rgba {
    let surface = tokens::SURFACE.rgba();
    if crate::theme::local::backdrop().is_some() {
        surface.opacity(0.78)
    } else {
        tokens::transparent()
    }
}

fn metric(
    geo: Memo<TileMetrics>,
    glyph: &'static str,
    color: tokens::Tone,
    value: impl Fn() -> Option<u64> + Copy + 'static,
) -> View {
    view()
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(3.))
        .child(dynamic(move || {
            let size = geo.get().metadata;
            icon(glyph, size, move || color.rgba())
        }))
        .child(
            text(move || value().map_or_else(String::new, number))
                .number_of_lines(1)
                .text_color(color)
                .text_size(move || px(geo.get().metadata)),
        )
}
