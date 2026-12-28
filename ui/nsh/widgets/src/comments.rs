use crate::{
    controls::{
        SegmentedControl, SegmentedItem, pill_button, render_icon_button, segment_thumb_layer,
        selection,
    },
    focus,
    icons::*,
    status::Notice,
    tokens::*,
};
use nsh_core::{ResizeMode, element::ImageSrc, prelude::*};
use std::rc::Rc;

const DOWN: &str = include_str!("../../../../assets/icons/iconoir/thumbs-down.svg");

fn label(s: impl IntoReactive<SharedString>, size: f32, color: Tone) -> Text {
    text(s).text_size(px(size)).text_color(color)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Hot,
    Latest,
    Mine,
    Refresh,
}

pub fn sort_button(
    ctx: Memo<impl ControlContext>,
    title: &'static str,
    focused: impl Fn() -> bool + Copy + 'static,
    active: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    if ctx.get_untracked().controls().layout == ControlLayout::Tv {
        return pill_button(ctx, None, title, focused, active, press);
    }
    let desktop = ctx.get_untracked().controls().layout == ControlLayout::Desktop;
    let scale = move || ctx.get().controls().typography.body / 14.;
    let is_focused = move || focus::shows_focus(ctx.get(), focused());
    view()
        .relative()
        .h(move || px(if desktop { 22. * scale() } else { 26. }))
        .px(move || px(if desktop { 10. * scale() } else { 8. }))
        .items_center()
        .justify_center()
        .rounded(px(radius::SM))
        .border(move || {
            px(if is_focused() {
                focus::focus_border_width(ctx.get())
            } else {
                0.
            })
        })
        .border_color(move || {
            if is_focused() {
                FOCUS_RING.rgba()
            } else {
                transparent()
            }
        })
        .bg(move || {
            if is_focused() && !active() {
                FOCUS_SURFACE.rgba()
            } else {
                transparent()
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if active() {
                    transparent()
                } else {
                    INK.rgba().opacity(0.04)
                }
            })
        })
        .hit_slop(move || {
            if ctx.get().controls().layout == ControlLayout::Phone {
                EdgeInsets {
                    top: px(9.),
                    bottom: px(9.),
                    left: px(2.),
                    right: px(2.),
                }
            } else {
                EdgeInsets::default()
            }
        })
        .role(AccessibilityRole::Button)
        .label(title)
        .on_press(press)
        .active(|v| v.opacity(0.75))
        .child(when(active, || segment_thumb_layer(radius::SM)))
        .child(dynamic(move || {
            let is_active = active();
            text(title)
                .text_size(move || px(if desktop { 12.5 * scale() } else { 12.5 }))
                .font_weight(if is_active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(move || {
                    if is_active {
                        ACCENT.rgba()
                    } else if is_focused() {
                        INK.rgba()
                    } else {
                        MUTED.rgba()
                    }
                })
        }))
}

pub fn toolbar(
    ctx: Memo<impl ControlContext>,
    selected: impl Fn() -> Tool + Copy + 'static,
    mine: impl Fn() -> bool + Copy + 'static,
    count: Option<impl IntoReactive<SharedString>>,
    focus: impl Fn() -> Option<Tool> + Copy + 'static,
    busy: impl Fn() -> bool + Copy + 'static,
    tap: impl Fn(Tool) + Copy + 'static,
) -> View {
    let style = ctx.get().controls();
    let desktop = style.layout == ControlLayout::Desktop;
    let compact = style.layout != ControlLayout::Tv;
    let scale = style.typography.body / 14.;
    let inline = count.is_none() && style.layout == ControlLayout::Phone;
    let sort_control = dynamic(move || {
        let mut items = vec![
            (
                Tool::Hot,
                if inline { "最热" } else { "热门" },
                "comment-sort-hot",
            ),
            (Tool::Latest, "最新", "comment-sort-new"),
        ];
        if mine() {
            items.push((Tool::Mine, "我的", "comment-mine"));
        }
        if desktop {
            return view()
                .flex_row()
                .items_center()
                .gap(px(2.))
                .children(items.into_iter().map(|(tool, title, id)| {
                    let is_selected = move || selected() == tool;
                    let button = view()
                        .test_id(id)
                        .h(px(24. * scale))
                        .px(px(8. * scale))
                        .rounded(px(radius::SM))
                        .items_center()
                        .justify_center()
                        .role(AccessibilityRole::Tab)
                        .label(title)
                        .accessibility_state(move || AccessibilityState {
                            disabled: busy(),
                            ..selection(is_selected())
                        })
                        .bg(move || {
                            if is_selected() {
                                SELECTION.rgba()
                            } else {
                                transparent()
                            }
                        })
                        .hover(move |v| {
                            v.bg(move || {
                                if is_selected() {
                                    SELECTION.rgba()
                                } else {
                                    HOVER.rgba()
                                }
                            })
                        })
                        .active(|v| v.opacity(0.76))
                        .on_press(move || {
                            if !busy() {
                                tap(tool);
                            }
                        })
                        .child(
                            text(title)
                                .text_size(px(12. * scale))
                                .font_weight(if is_selected() {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(move || {
                                    if is_selected() {
                                        ACCENT.rgba()
                                    } else {
                                        MUTED.rgba()
                                    }
                                })
                                .number_of_lines(1),
                        );
                    focus::focus_ring_only(button, ctx, move || focus() == Some(tool), radius::SM)
                }))
                .into_element();
        }
        let seg_items = items
            .into_iter()
            .map(|(_, title, id)| SegmentedItem::new(title).with_test_id(id))
            .collect();
        let tool_for = |index| match index {
            0 => Tool::Hot,
            1 => Tool::Latest,
            _ => Tool::Mine,
        };
        SegmentedControl::new()
            .compact(true)
            .view(
                ctx,
                seg_items,
                move || match selected() {
                    Tool::Hot => Some(0),
                    Tool::Latest => Some(1),
                    Tool::Mine => Some(2),
                    Tool::Refresh => None,
                },
                move |index| focus() == Some(tool_for(index)),
                move || !busy(),
                move |index| tap(tool_for(index)),
            )
            .into_element()
    });
    let count = count.map(IntoReactive::into_reactive);
    view()
        .flex_none()
        .flex_row()
        .items_center()
        .px(px(if desktop || inline { 0. } else { 12. }))
        .when(desktop, |v| v.justify_end())
        .when(compact && !desktop && !inline, |v| {
            v.py(px(7.))
                .border_b(move || px(1. / pixel_ratio().max(1.)))
                .border_color(BORDER)
        })
        .gap(px(space::XS))
        .child(sort_control)
        .child(count.map(|count| {
            let has_count = count.clone();
            when(
                move || compact || !has_count.get().is_empty(),
                move || {
                    label(
                        count.clone(),
                        if desktop {
                            style.typography.meta
                        } else if compact {
                            12.
                        } else {
                            16.
                        },
                        MUTED,
                    )
                    .min_w_0()
                    .when(!desktop, |v| v.flex_1())
                },
            )
        }))
        .child(desktop.then(|| view().w(px(1.)).h(px(14. * scale)).bg(BORDER)))
        .child(
            render_icon_button(
                ctx,
                REFRESH,
                "刷新评论",
                if desktop {
                    Some(23. * scale)
                } else {
                    compact.then_some(30.)
                },
                move || focus() == Some(Tool::Refresh),
                || false,
                move || !busy(),
                move || tap(Tool::Refresh),
            )
            .test_id("comment-refresh"),
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Author,
    Like,
    Dislike,
    Reply,
    More,
    Thread,
}

impl Action {
    fn button(self, selected: bool) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Like => ("like", THUMB, if selected { "取消点赞" } else { "点赞" }),
            Self::Dislike => ("dislike", DOWN, if selected { "取消点踩" } else { "点踩" }),
            Self::Reply => ("reply", UNDO, "回复"),
            Self::More => ("more", MORE_HORIZ, "更多操作"),
            Self::Thread => ("thread", COMMENT, "查看回复"),
            Self::Author => ("author", PROFILE, "作者主页"),
            Self::Open => ("open", CHEVRON_RIGHT, "打开"),
        }
    }
}

pub struct Card {
    pub id: String,
    pub author: String,
    pub avatar: Option<String>,
    pub badges: Vec<String>,
    pub author_liked: bool,
    pub meta: String,
    pub quote: Option<View>,
    pub media: Option<View>,
    pub reply: bool,
    pub accessible_label: Option<String>,
    body: AnyElement,
    actions: Vec<(Action, String, bool)>,
}

impl Card {
    pub fn new(id: impl ToString, author: impl Into<String>, body: impl IntoElement) -> Self {
        Self {
            id: id.to_string(),
            author: author.into(),
            body: body.into_element(),
            avatar: None,
            badges: vec![],
            author_liked: false,
            meta: String::new(),
            quote: None,
            media: None,
            reply: false,
            accessible_label: None,
            actions: vec![],
        }
    }
    pub fn action(mut self, kind: Action, caption: impl Into<String>, selected: bool) -> Self {
        self.actions.push((kind, caption.into(), selected));
        self
    }
    pub fn render(
        self,
        ctx: Memo<impl ControlContext>,
        focused: impl Fn() -> bool + Copy + 'static,
        action_focus: impl Fn(Action) -> bool + Copy + 'static,
        activate: impl Fn(Action) + 'static,
    ) -> View {
        let style = ctx.get_untracked().controls();
        let desktop = style.layout == ControlLayout::Desktop;
        let phone = style.layout == ControlLayout::Phone;
        let tv = style.layout == ControlLayout::Tv;
        let scale = style.typography;
        let size = if self.reply { 24. } else { 32. } * if tv { 1.24 } else { 1. };
        let act = Rc::new(activate);
        let on = {
            let act = act.clone();
            move |kind| {
                let act = act.clone();
                move || act(kind)
            }
        };
        let has_more = self.actions.iter().any(|a| a.0 == Action::More);
        let action_size = if phone || tv {
            Some(40.)
        } else {
            has_more.then_some(style.scale.button)
        };
        let avatar = view()
            .size(px(size))
            .flex_none()
            .rounded(px(size / 2.))
            .overflow_hidden()
            .items_center()
            .justify_center()
            .bg(CHROME)
            .on_press(on(Action::Author))
            .child(icon(PROFILE, size * 0.8, || MUTED.rgba()))
            .child(self.avatar.map(|src| {
                image(ImageSrc::from(src))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ResizeMode::Cover)
            }));
        if desktop {
            let mut row_actions = Vec::new();
            let mut more_action = false;
            let mut thread_action: Option<String> = None;
            for (kind, caption, selected) in self.actions {
                match kind {
                    Action::More => more_action = true,
                    Action::Thread => thread_action = Some(caption),
                    _ => row_actions.push((kind, caption, selected)),
                }
            }
            let has_thread = thread_action.is_some();
            let author_badges = view()
                .flex_1()
                .min_w_0()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(
                    label(self.author.clone(), 13.5, INK)
                        .font_weight(FontWeight::SEMIBOLD)
                        .min_w_0()
                        .flex_shrink(1.)
                        .number_of_lines(1)
                        .on_press(on(Action::Author)),
                )
                .children(self.badges.into_iter().map(|badge| {
                    let prominent =
                        matches!(badge.as_str(), "UP" | "置顶" | "指定评论" | "指定回复");
                    view()
                        .rounded(px(3.))
                        .when(prominent, |v| v.px(px(4.)).py(px(1.)).bg(SELECTION))
                        .child(label(badge, 11.5, if prominent { ACCENT } else { MUTED }))
                }));
            let more_button = more_action.then(|| {
                let button = view()
                    .test_id(&format!("comment-more-{}", self.id))
                    .absolute()
                    .right(px(-6.))
                    .top(px(-6.))
                    .size(px(style.scale.button))
                    .items_center()
                    .justify_center()
                    .rounded(px(radius::SM))
                    .role(AccessibilityRole::Button)
                    .label("更多操作")
                    .tooltip(crate::controls::icon_hint("更多操作"))
                    .on_press(on(Action::More))
                    .child(icon(MORE_HORIZ, 15., || MUTED.rgba()));
                focus::focus_chrome(
                    button,
                    ctx,
                    move || action_focus(Action::More),
                    || false,
                    radius::SM,
                )
            });
            let author_row = view()
                .relative()
                .w_full()
                .min_h(px(20.))
                .flex_row()
                .items_center()
                .when(more_action, |v| v.pr(px(28.)))
                .child(author_badges)
                .child(more_button);
            let mut content = view()
                .flex_1()
                .min_w_0()
                .gap(px(4.))
                .child(author_row)
                .child(self.quote)
                .child(self.body)
                .child(self.media);
            if !row_actions.is_empty() || !self.meta.is_empty() || self.author_liked {
                let author_name = self.author.clone();
                let ops = view()
                    .w_full()
                    .pt(px(2.))
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(2.))
                    .children(row_actions.into_iter().map(|(kind, caption, selected)| {
                        let (key, glyph, title) = kind.button(selected);
                        let title = match kind {
                            Action::Reply => format!("回复 {author_name}"),
                            _ => title.to_owned(),
                        };
                        let tint = if selected { ACCENT } else { MUTED };
                        let first_like = kind == Action::Like;
                        let button = view()
                            .test_id(&format!("comment-{key}-{}", self.id))
                            .role(AccessibilityRole::Button)
                            .tooltip(crate::controls::icon_hint(title.clone()))
                            .label(title)
                            .accessibility_state(move || selection(selected))
                            .flex_row()
                            .items_center()
                            .when(first_like, |v| v.justify_start().pl_0().pr(px(6.)))
                            .when(!first_like, |v| v.justify_center().w(px(26.)).px_0())
                            .gap(px(4.))
                            .h(px(24.))
                            .hit_slop(EdgeInsets {
                                top: px(5.),
                                bottom: px(5.),
                                left: px(if first_like { 4. } else { 2. }),
                                right: px(2.),
                            })
                            .on_press(on(kind))
                            .child(icon(glyph, 14.5, move || tint.rgba()))
                            .child((!caption.is_empty()).then(|| label(caption, 12., tint)));
                        focus::focus_chrome(
                            button,
                            ctx,
                            move || action_focus(kind),
                            move || selected,
                            radius::SM,
                        )
                    }))
                    .child(self.author_liked.then(|| {
                        view()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(radius::XS))
                            .bg(HOVER)
                            .child(label("UP 主点赞", 11., MUTED))
                    }))
                    .child(view().flex_1().min_w_0())
                    .child(
                        (!self.meta.is_empty())
                            .then(|| label(self.meta, 11.5, MUTED).flex_none().number_of_lines(1)),
                    );
                content = content.child(ops);
            }
            if let Some(caption) = thread_action {
                let text_label = if caption.is_empty() {
                    "查看回复".to_owned()
                } else {
                    format!("查看 {caption} 条回复")
                };
                let thread_btn = view()
                    .test_id(&format!("comment-thread-{}", self.id))
                    .flex_row()
                    .items_center()
                    .gap(px(3.))
                    .h(px(22.))
                    .hit_slop(EdgeInsets {
                        top: px(4.),
                        bottom: px(4.),
                        left: px(4.),
                        right: px(6.),
                    })
                    .pl_0()
                    .pr(px(6.))
                    .rounded(px(radius::SM))
                    .role(AccessibilityRole::Button)
                    .label(text_label.clone())
                    .on_press(on(Action::Thread))
                    .child(label(text_label, 12.5, ACCENT).number_of_lines(1))
                    .child(icon(CHEVRON_DOWN, 12., || ACCENT.rgba()));
                content =
                    content.child(view().flex_row().items_center().child(focus::focus_chrome(
                        thread_btn,
                        ctx,
                        move || action_focus(Action::Thread),
                        || false,
                        radius::SM,
                    )));
            }
            let item = view()
                .w_full()
                .px(px(14.))
                .pt(px(if self.reply { 8. } else { 12. }))
                .pb(px(if self.reply {
                    8.
                } else if has_thread {
                    9.
                } else {
                    11.
                }))
                .flex_row()
                .gap(px(12.))
                .role(AccessibilityRole::Button)
                .label(self.accessible_label.unwrap_or(self.author))
                .on_press(on(Action::Open))
                .accessibility_state(move || selection(focused()))
                .when(more_action, |v| {
                    v.on_context_menu(move |_: &ContextMenuEvent| act(Action::More))
                })
                .child(avatar)
                .child(content);
            return focus::focus_ring_only(item, ctx, focused, radius::SM);
        }
        let author = view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(5.))
            .child(
                label(self.author.clone(), scale.label, INK)
                    .font_weight(FontWeight::MEDIUM)
                    .min_w_0()
                    .flex_shrink(1.)
                    .number_of_lines(1)
                    .on_press(on(Action::Author)),
            )
            .children(self.badges.into_iter().map(|badge| {
                let prominent = matches!(badge.as_str(), "UP" | "置顶" | "指定评论" | "指定回复");
                view()
                    .rounded(px(3.))
                    .when(prominent, |v| v.px(px(3.)).bg(active_fill_rgba))
                    .child(label(
                        badge,
                        scale.badge,
                        if prominent { ACCENT } else { MUTED },
                    ))
            }))
            .child((phone && !self.meta.is_empty()).then(|| view().flex_1().min_w_0()))
            .child((!self.meta.is_empty()).then(|| label(self.meta, scale.meta, MUTED)));
        let head = view()
            .gap(px(5.))
            .min_w_0()
            .child(author)
            .child(self.quote)
            .child(self.body);
        let mut content = view()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(head)
            .child(self.media);
        let avatar_gap = px(10.);
        if !self.actions.is_empty() {
            content = content.child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(3.))
                    .children(self.actions.into_iter().map(|(kind, caption, selected)| {
                        let (key, glyph, title) = kind.button(selected);
                        let title = match kind {
                            Action::Thread if !caption.is_empty() => {
                                format!("查看 {caption} 条回复")
                            }
                            Action::Reply => format!("回复 {}", self.author),
                            _ => title.to_owned(),
                        };
                        let tint = if selected { ACCENT } else { MUTED };
                        let button = view()
                            .test_id(&format!("comment-{key}-{}", self.id))
                            .role(AccessibilityRole::Button)
                            .tooltip(crate::controls::icon_hint(title.clone()))
                            .label(title)
                            .accessibility_state(move || selection(selected))
                            .flex_row()
                            .items_center()
                            .gap(px(4.))
                            .min_w(px(action_size.unwrap_or(28.)))
                            .h(px(action_size.unwrap_or(22.)))
                            .justify_center()
                            .px(px(3.))
                            .when(phone && kind == Action::Like, |v| {
                                v.justify_start()
                                    .ml(-avatar_gap)
                                    .pl(avatar_gap - px(style.scale.focus_border))
                            })
                            .on_press(on(kind))
                            .child(icon(
                                glyph,
                                if phone || tv {
                                    scale.body.max(16.)
                                } else {
                                    scale.body
                                },
                                move || tint.rgba(),
                            ))
                            .child((!caption.is_empty()).then(|| label(caption, scale.meta, tint)));
                        focus::focus_chrome(
                            button,
                            ctx,
                            move || action_focus(kind),
                            move || selected,
                            radius::SM,
                        )
                    })),
            );
        }
        let item = view()
            .w_full()
            .px(px(if phone { 12. } else { 2. }))
            .pt(px(if self.reply { 7. } else { 11. }))
            .pb(px(if phone && has_more {
                4.
            } else if self.reply {
                7.
            } else {
                11.
            }))
            .flex_row()
            .gap(avatar_gap)
            .role(AccessibilityRole::Button)
            .label(self.accessible_label.unwrap_or(self.author))
            .on_press(on(Action::Open))
            .accessibility_state(move || selection(focused()))
            .when(has_more, |v| {
                v.on_context_menu(move |_: &ContextMenuEvent| act(Action::More))
            })
            .child(avatar)
            .child(content);
        focus::focus_chrome(item, ctx, focused, || false, radius::SM)
    }
}

pub fn thumbnail_size(single: bool, size: Option<(u32, u32)>, side: f32) -> (f32, f32) {
    if !single {
        return (side, side);
    }
    let ratio = size
        .filter(|&(w, h)| w > 0 && h > 0)
        .map_or(1., |(w, h)| w as f32 / h as f32)
        .clamp(0.72, 1.8);
    let w = (156. * ratio).min(192.);
    (w, w / ratio)
}

pub fn pictures(
    images: impl IntoIterator<Item = (String, (f32, f32))>,
    open: impl Fn(usize) + 'static,
) -> View {
    let open = Rc::new(open);
    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .gap(px(6.))
        .children(
            images
                .into_iter()
                .enumerate()
                .map(|(index, (src, (w, h)))| {
                    let open = open.clone();
                    let failed = signal(false);
                    view()
                        .w(px(w))
                        .h(px(h))
                        .max_w_full()
                        .rounded(px(8.))
                        .bg(RAISED)
                        .overflow_hidden()
                        .role(AccessibilityRole::Button)
                        .label(format!("查看第 {} 张图片", index + 1))
                        .test_id(&format!("reply-picture-{index}"))
                        .items_center()
                        .justify_center()
                        .on_press(move || open(index))
                        .child(
                            image(ImageSrc::from(src))
                                .absolute()
                                .inset_0()
                                .size_full()
                                .object_fit(ResizeMode::Cover)
                                .on_error(move |_: &str| failed.set(true)),
                        )
                        .child(when(failed, || label("查看原图", 14., ACCENT)))
                }),
        )
}

pub fn feed<K: std::hash::Hash>(
    count: impl IntoReactive<usize>,
    key: impl Fn(usize) -> K + 'static,
    render: impl Fn(usize) -> Option<View> + 'static,
) -> List {
    let render = Rc::new(render);
    list(count, move |at| {
        let render = render.clone();
        view().w_full().child(dynamic(move || render(at.index())))
    })
    .key_at(key)
    .min_h_0()
    .flex_1()
    .estimated_item_size(px(154.))
}

pub fn drawer(
    header: View,
    rows: List,
    editor: impl IntoElement,
    overlay: impl IntoElement,
) -> View {
    view()
        .absolute()
        .inset_0()
        .bg(BG)
        .overflow_hidden()
        .test_id("comment-detail")
        .child(header)
        .child(rows)
        .child(editor)
        .child(overlay)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Loading,
    Empty,
    Error(String),
}

pub fn status(
    ctx: Memo<impl ControlContext>,
    state: Status,
    focused: impl Fn() -> bool + Copy + 'static,
    retry: impl Fn() + 'static,
) -> View {
    match state {
        Status::Loading => Notice::Loading.inline(ctx, "正在加载评论…"),
        Status::Empty => Notice::Empty.inline(ctx, "暂无评论"),
        Status::Error(message) => Notice::Error.action(ctx, message, "重试", focused, retry),
    }
}
