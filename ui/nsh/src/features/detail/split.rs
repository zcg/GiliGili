use super::*;
use nsh_core::{TouchEvent, TouchPhase};
use ui_model::split_sidebar::{MIN_HEIGHT, SidebarMemory};

#[derive(Clone, Copy)]
pub(super) struct Panes {
    pub(super) top: Signal<Tab>,
    pub(super) bottom: Signal<Tab>,
    panel: ElementRef,
    top_scroll: Stored<ScrollEvent>,
    scroll: Stored<ScrollEvent>,
    focus: Signal<Focus>,
    strip: ScrollableTabs,
    enabled: Signal<bool>,
    ratio: Signal<f32>,
    drag: Signal<Option<Drag>>,
}

#[derive(Clone, Copy, PartialEq)]
struct Drag {
    id: u32,
    tab: Tab,
    start: (f32, f32),
    at: (f32, f32),
    target: Option<f32>,
    active: bool,
}

impl Panes {
    pub(super) fn new(top: Tab, top_scroll: Stored<ScrollEvent>) -> Self {
        Self {
            top: signal(top),
            top_scroll,
            bottom: signal(Tab::Comments),
            panel: element_ref(),
            scroll: stored(ScrollEvent::default()),
            focus: signal(Focus::Player),
            strip: ScrollableTabs::new().leading(true),
            enabled: signal(false),
            ratio: signal(0.5),
            drag: signal(None),
        }
    }

    pub(super) fn layout(self) -> SplitSidebar {
        SplitSidebar {
            top: self.top.get(),
            bottom: self.enabled.get().then(|| self.bottom.get()),
            ratio: self.ratio.get(),
        }
    }
}

impl Details {
    pub(super) fn split_available(self) -> bool {
        self.tablet_upload() && self.inline.get().two_pane
    }

    pub(super) fn dual(self) -> bool {
        self.split.enabled.get() && self.split_available() && self.inline.get().h >= MIN_HEIGHT
    }

    pub(super) fn lower_pane(self) -> Self {
        Self {
            lower: true,
            tab: self.split.bottom,
            panel: self.split.panel,
            scroll: self.split.scroll,
            tab_strip: self.split.strip,
            focus: self.split.focus,
            ..self
        }
    }

    pub(super) fn observe_split(self, resume: Option<SplitSidebar>) {
        let last = stored(None);
        let saved = stored(resume);
        effect(move || {
            let tabs = self.tabs.get();
            if !self.split_available() {
                return;
            }
            let multi = SidebarMemory::multi(&tabs);
            let previous = last.replace(Some(multi));
            untracked(|| {
                let mut layout = self.split.layout();
                if previous != Some(multi) {
                    let current = layout.top;
                    layout = saved
                        .replace(None)
                        .or_else(|| self.shell.sidebars.split_sidebar(self.shell).restore(&tabs))
                        .unwrap_or_else(|| SplitSidebar::new(current));
                    if current == Tab::Comments || matches!(self.focus.get(), Focus::Row(_)) {
                        layout.select(false, current);
                    }
                }
                if let Some(layout) = layout.reconcile(&tabs) {
                    self.apply_layout(layout);
                }
            });
        });
        let lower = self.lower_pane();
        lower.observe_episode();
        effect(move || {
            if !self.dual()
                && self.discussion.in_replies()
                && self.tab.get_untracked() != Tab::Comments
            {
                self.discussion.close_replies();
            }
        });
    }

    fn apply_layout(self, layout: SplitSidebar) {
        let old = self.split.layout();
        if old == layout {
            return;
        }
        if old.contains(Tab::Comments) && !layout.contains(Tab::Comments) {
            self.discussion.close_replies();
        }
        if old.contains(Tab::Notes)
            && !layout.contains(Tab::Notes)
            && let Some(notes) = self.workspace.notes()
        {
            notes.cancel();
        }
        if old.top != layout.top {
            self.split.top_scroll.replace(ScrollEvent::default());
            self.split.top.set(layout.top);
        }
        if let Some(tab) = layout.bottom
            && self.split.bottom.get() != tab
        {
            self.split.scroll.replace(ScrollEvent::default());
            self.split.bottom.set(tab);
        }
        if old.bottom.is_some() != layout.bottom.is_some() {
            self.split.enabled.set(layout.bottom.is_some());
        }
        if old.ratio != layout.ratio {
            self.split.ratio.set(layout.ratio);
        }
        if layout.contains(Tab::Comments) && !old.contains(Tab::Comments) {
            self.discussion.show();
        }
        if layout.contains(Tab::Chapters) && !old.contains(Tab::Chapters) {
            self.player.retry_chapters();
        }
        if layout.contains(Tab::Notes) && !old.contains(Tab::Notes) {
            self.show_notes();
        }
    }

    pub(super) fn change_split(self, change: impl FnOnce(&mut SplitSidebar, &[Tab])) {
        untracked(|| {
            let tabs = self.tabs.get();
            let mut layout = self.split.layout();
            change(&mut layout, &tabs);
            if let Some(layout) = layout.reconcile(&tabs) {
                self.apply_layout(layout);
                let mut next = self.shell.sidebars.split_sidebar(self.shell);
                next.save(&tabs, layout);
                self.shell.sidebars.commit_split_sidebar(self.shell, next);
            }
        })
    }

    pub(super) fn split_button(self) -> impl IntoElement {
        dynamic(move || {
            let dual = self.dual();
            let (glyph, title, id) = if dual {
                (
                    CLOSE,
                    "关闭此栏",
                    if self.lower {
                        "detail-close-bottom"
                    } else {
                        "detail-close-top"
                    },
                )
            } else {
                (
                    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 12H21"/></svg>"#,
                    "上下分栏",
                    "detail-split",
                )
            };
            kit::controls::sized_icon_button(
                self.shell.ui_ctx,
                glyph,
                title,
                34.,
                || false,
                || false,
                move || {
                    self.shell.note_touch_input();
                    self.change_split(|layout, tabs| {
                        if dual {
                            layout.merge(!self.lower)
                        } else {
                            layout.split(tabs)
                        }
                    });
                },
            )
            .test_id(id)
        })
    }

    pub(super) fn sidebar_panes(self, top: View) -> View {
        if !untracked(|| self.tablet_upload()) {
            return top;
        }
        let lower = self.lower_pane();
        let height = move || self.inline.get().panel().3;
        let divider = computed(move || {
            if self.dual() {
                self.split.layout().divider(height())
            } else {
                None
            }
        });
        widgets::split_sidebar(
            top,
            height,
            divider,
            move || self.dual(),
            move || {
                lower
                    .pane(lower.detail_tabs(), lower.sidebar_body())
                    .overflow_hidden()
            },
            move || self.height_handle(divider),
        )
        .child(self.drag_overlay())
    }

    fn height_handle(self, divider: Memo<Option<f32>>) -> View {
        let start = stored(None::<(u32, f32, f32, f32)>);
        let hover = signal(false);
        let active = signal(false);
        let cancel = move || {
            if let Some((_, _, _, ratio)) = start.replace(None) {
                self.split.ratio.set(ratio);
            }
            active.set(false);
        };
        cleanup(cancel);
        view()
            .absolute()
            .left_0()
            .right_0()
            .h(px(18.))
            .top(move || px(divider.get().unwrap_or_default() - 9.))
            .test_id("detail-split-divider")
            .justify_center()
            .items_center()
            .on_mouse_enter(move |_: &MouseEvent| hover.set(true))
            .on_mouse_leave(move |_: &MouseEvent| hover.set(false))
            .on_touch(move |event: &TouchEvent| {
                let [p] = event.points.as_slice() else {
                    return cancel();
                };
                let y = p.page.y.0;
                match event.phase {
                    TouchPhase::Start => {
                        self.shell.note_touch_input();
                        start.replace(Some((
                            p.id,
                            y,
                            divider.get_untracked().unwrap_or_default(),
                            self.split.ratio.get_untracked(),
                        )));
                        active.set(true);
                    }
                    TouchPhase::Cancel => cancel(),
                    TouchPhase::Move | TouchPhase::End => {
                        let Some((id, origin, initial, _)) = start.get() else {
                            return;
                        };
                        if p.id != id {
                            return cancel();
                        }
                        let raw = (initial + y - origin) / self.inline.get_untracked().h;
                        if event.phase == TouchPhase::End {
                            cancel();
                            if (y - origin).abs() > 2. {
                                self.change_split(|layout, _| layout.release(raw));
                            }
                        } else {
                            self.split.ratio.set(raw.clamp(0.25, 0.75));
                        }
                    }
                }
            })
            .child(
                view()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(8.))
                    .h(move || px(1. / pixel_ratio().max(1.)))
                    .bg(tokens::hairline),
            )
            .child(view().w(px(28.)).h(px(3.)).rounded_full().bg(move || {
                tokens::MUTED
                    .rgba()
                    .opacity(if hover.get() || active.get() {
                        0.95
                    } else {
                        0.55
                    })
            }))
    }

    pub(super) fn drag_tab(self, index: usize, event: &TouchEvent) {
        let drag = self.split.drag;
        let [p] = event.points.as_slice() else {
            return drag.set(None);
        };
        let (left, top, w, h) = self.inline.get_untracked().panel();
        if !untracked(|| self.split_available()) || h < MIN_HEIGHT {
            return;
        }
        let (x, y) = (p.page.x.0 - left, p.page.y.0 - top);
        match event.phase {
            TouchPhase::Start => {
                if let Some(&tab) = self.tabs.get_untracked().get(index) {
                    drag.set(Some(Drag {
                        id: p.id,
                        tab,
                        start: (x, y),
                        at: (x, y),
                        target: None,
                        active: false,
                    }));
                }
            }
            TouchPhase::Cancel => drag.set(None),
            TouchPhase::Move | TouchPhase::End => {
                let Some(mut d) = drag.get_untracked() else {
                    return;
                };
                let dx = (x - d.start.0).abs();
                let dy = y - d.start.1;
                if d.id != p.id || (!d.active && dx > 10. && dx > dy.abs()) {
                    return drag.set(None);
                }
                d.active |= if self.lower { -dy } else { dy } > 12. && dy.abs() > dx;
                d.at = (x, y);
                d.target = if !d.active || !(0. ..=w).contains(&x) || !(0. ..=h).contains(&y) {
                    None
                } else if self.lower {
                    (y < d.start.1 - 32.).then_some(0.)
                } else if y >= h * 0.5 {
                    Some(if y > h * 0.7 { 2. / 3. } else { 0.5 })
                } else {
                    None
                };
                if event.phase == TouchPhase::End {
                    drag.set(None);
                    if let Some(ratio) = d.target {
                        self.change_split(|layout, tabs| {
                            if self.lower {
                                layout.merge(false);
                                layout.top = d.tab;
                            } else {
                                layout.dock(d.tab, ratio, tabs)
                            }
                        });
                    }
                } else {
                    drag.set(Some(d));
                }
            }
        }
    }

    fn drag_overlay(self) -> View {
        view()
            .absolute()
            .inset_0()
            .pointer_events(PointerEvents::None)
            .child(dynamic(move || {
                let d = self.split.drag.get().filter(|d| d.active)?;
                let (_, _, w, h) = self.inline.get().panel();
                Some(
                    view()
                        .absolute()
                        .inset_0()
                        .child(d.target.map(|r| {
                            let edge = if r == 0. {
                                self.split.layout().divider(h).unwrap_or(h)
                            } else {
                                h
                            };
                            let offset = if r == 0. {
                                0.
                            } else {
                                SplitSidebar::position(h, r).unwrap_or(h * r)
                            };
                            view()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(offset))
                                .h(px(edge - offset))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(tokens::ACCENT)
                                .bg(tokens::ACCENT.rgba().opacity(0.08))
                                .justify_center()
                                .items_center()
                                .child(label(
                                    if r == 0. {
                                        "合并为单栏"
                                    } else {
                                        "停靠到下半栏"
                                    },
                                    14.,
                                    tokens::ACCENT,
                                ))
                        }))
                        .child(
                            view()
                                .absolute()
                                .left(px((d.at.0 - 44.).clamp(0., (w - 112.).max(0.))))
                                .top(px(d.at.1 - 42.))
                                .rounded(px(tokens::radius::SM))
                                .px(px(12.))
                                .py(px(6.))
                                .bg(tokens::RAISED.rgba().opacity(0.94))
                                .child(label(d.tab.label(), 14., tokens::INK)),
                        ),
                )
            }))
    }

    pub(super) fn sidebar_title(self, title: String) -> View {
        let data = self.data.get();
        let video = &data.video;
        let stats = video.stats.as_ref();
        let part = self.player.part.get();
        let date = video
            .published_at
            .filter(|t| *t > 0)
            .map(ui_model::comments::timestamp);
        let views = stats
            .and_then(|s| s.views)
            .map(|n| format!("{} 播放", number(n)));
        let danmaku = stats
            .and_then(|s| s.danmaku)
            .map(|n| format!("{} 弹幕", ui_model::format::grouped_count(n)));
        let part = (video.parts.len() > 1).then(|| format!("第 {part} P"));
        let join = |fields: &[&Option<String>]| {
            fields
                .iter()
                .filter_map(|s| s.as_deref())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
        };
        let caption = join(&[&date, &views, &danmaku, &part]);
        let stacked = [join(&[&date, &part]), join(&[&views, &danmaku])]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let needed = measure_text("400 12px sans-serif", &caption).0;
        let wrap = signal(false);
        let expanded = self.about_expanded;
        view()
            .test_id("detail-intro-toggle")
            .w_full()
            .gap(px(4.))
            .role(AccessibilityRole::Button)
            .label(title.clone())
            .accessibility_state(move || AccessibilityState {
                expanded: Some(expanded.get()),
                ..Default::default()
            })
            .on_press(move || {
                self.shell.note_touch_input();
                expanded.update(|value| *value = !*value);
            })
            .child(
                text(title)
                    .test_id("detail-title")
                    .text_size(px(16.))
                    .line_height(px(23.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens::INK)
                    .number_of_lines(move || if expanded.get() { 0u32 } else { 2u32 }),
            )
            .child(
                view()
                    .test_id("detail-stats-line")
                    .flex_row()
                    .items_center()
                    .min_h(px(28.))
                    .gap(px(6.))
                    .child(
                        text(move || {
                            if wrap.get() {
                                stacked.clone()
                            } else {
                                caption.clone()
                            }
                        })
                        .on_layout(move |bounds: &Bounds<Points>| {
                            wrap.set(bounds.size.width.0 + 0.5 < needed);
                        })
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(tokens::META),
                    )
                    .child(
                        label(
                            move || if expanded.get() { "收起" } else { "展开" },
                            12.,
                            tokens::MUTED,
                        )
                        .flex_none(),
                    )
                    .child(dynamic(move || {
                        icon(
                            if expanded.get() {
                                CHEVRON_UP
                            } else {
                                CHEVRON_DOWN
                            },
                            14.,
                            || tokens::MUTED.rgba(),
                        )
                    })),
            )
    }

    pub(super) fn preview(self) -> Option<(Tab, std::ops::Range<usize>, usize)> {
        let tabs = self.tabs.get();
        let tab = tabs.iter().copied().find(|t| {
            matches!(t, Tab::Queue | Tab::Parts | Tab::Collection) && self.count_for(*t) > 1
        })?;
        let count = self.count_for(tab) - usize::from(tab == Tab::Collection);
        let current = self.active_episode(tab).unwrap_or_default();
        let start = current.saturating_sub(2).min(count.saturating_sub(5));
        Some((tab, start..(start + 5).min(count), count))
    }

    fn preview_episode(self, tab: Tab, index: usize) -> Option<widgets::Episode> {
        use app_core::list::Progress;
        let data = self.data.get();
        let (title, duration, progress) = match tab {
            Tab::Queue => self.nav.playlist.queue.with(|queue| {
                let list = queue.as_ref()?.list();
                let source = ui_model::playlist::playback_position(
                    index,
                    list.entries().len(),
                    list.order(),
                );
                let clip = list.entries().get(source)?;
                Some((clip.title().to_owned(), clip.duration(), None))
            })?,
            Tab::Parts => {
                let part = data.video.parts.get(index)?;
                (
                    part.title.clone(),
                    part.duration,
                    data.part_history.status(index),
                )
            }
            Tab::Collection => {
                let entry = data.video.collection.as_ref()?.episodes.get(index)?;
                (
                    entry.title.clone(),
                    entry.duration,
                    data.collection_history.status(index),
                )
            }
            _ => return None,
        };
        let duration = match progress {
            Some(Progress::Completed) => Some("已看完".to_owned()),
            Some(Progress::Elapsed(t)) if !t.is_zero() => {
                Some(format!("看到 {}", clock(t.as_secs())))
            }
            _ => duration
                .filter(|d| !d.is_zero())
                .map(|d| clock(d.as_secs())),
        };
        Some(widgets::Episode {
            number: format!("{:02}", index + 1),
            title,
            duration,
            font: 13.,
            ..Default::default()
        })
    }

    fn preview_button(self, item: phone::Item, selected: bool, press: impl Fn() + 'static) -> View {
        let focused = move || self.phone_focused(item);
        let ctx = self.shell.ui_ctx;
        kit::focus::focus_chrome(
            view()
                .h(px(PART_HEIGHT))
                .px(px(6.))
                .element_ref(&kit::focus::reveal_focused(ctx, focused))
                .on_press(move || {
                    self.shell.note_touch_input();
                    press();
                }),
            ctx,
            focused,
            move || selected,
            tokens::radius::SM,
        )
    }

    pub(super) fn overview_links(self) -> View {
        view()
            .child(dynamic(move || {
                self.player.order_changed.get();
                let (tab, range, count) = self.preview()?;
                let current = self.active_episode(tab);
                let progress = current.map_or_else(
                    || format!("共 {count} 集"),
                    |i| format!("{}/{count}", i + 1),
                );
                let data = self.data.get();
                let title = match tab {
                    Tab::Collection => {
                        let name = data.video.collection.as_ref()?.title.trim();
                        if name.is_empty() { "合集" } else { name }
                    }
                    Tab::Queue if self.watch_later => "稍后再看",
                    Tab::Queue => "播放列表",
                    _ => "分 P 选集",
                };
                let item = phone::Item::Section(tab);
                Some(
                    view()
                        .rounded(px(tokens::radius::MD))
                        .bg(tokens::RAISED)
                        .px(px(4.))
                        .pb(px(4.))
                        .mt(px(6.))
                        .mb(px(12.))
                        .child(
                            self.preview_button(item, false, move || self.switch(tab))
                                .flex_row()
                                .items_center()
                                .gap(px(10.))
                                .test_id("detail-overview-parts")
                                .role(AccessibilityRole::Button)
                                .label("全部选集")
                                .child(
                                    label(title.to_owned(), 14., tokens::INK)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .flex_1()
                                        .min_w_0(),
                                )
                                .child(label(progress, 12., tokens::MUTED))
                                .child(icon(BIG, 14., || tokens::MUTED.rgba())),
                        )
                        .children(range.filter_map(move |index| {
                            let mut episode = self.preview_episode(tab, index)?;
                            let selected = current == Some(index);
                            episode.selected = selected;
                            let name = format!("{} {}", episode.number, episode.title);
                            let item = phone::Item::Episode(tab, index);
                            Some(
                                widgets::episode_button(
                                    self.preview_button(item, selected, move || {
                                        self.choose_preview(tab, index)
                                    })
                                    .test_id(&format!("detail-preview-{index}"))
                                    .justify_center(),
                                    move || name.clone(),
                                    move || selected,
                                )
                                .child(episode.render()),
                            )
                        })),
                )
            }))
            .child(
                view()
                    .border_t(move || px(1. / pixel_ratio().max(1.)))
                    .border_color(tokens::hairline)
                    .pt(px(12.))
                    .pb(px(8.))
                    .child(label("相关推荐", 13., tokens::MUTED).font_weight(FontWeight::MEDIUM)),
            )
    }

    pub(super) fn choose_preview(self, tab: Tab, index: usize) {
        self.choose_in(tab, index + usize::from(tab == Tab::Collection));
    }
}
