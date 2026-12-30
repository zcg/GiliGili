use crate::{
    MediaRail,
    controls::{self, ButtonVariant},
    focus::focus_chrome,
    icons::{self, icon},
    tokens::{self, ControlContext, ControlLayout},
};
use nsh_core::prelude::*;

pub fn tab(
    ctx: Memo<impl ControlContext>,
    id: &str,
    label: impl Into<SharedString>,
    active: bool,
    focused: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    let label = label.into();
    let target = element_ref();
    let focused = move || crate::focus::shows_focus(ctx.get(), focused());
    let reveal = move || {
        target.reveal(
            RevealOptions::default()
                .horizontal(ScrollAlignment::Nearest)
                .vertical(ScrollAlignment::Nearest)
                .animated(
                    ctx.get_untracked().controls().layout == ControlLayout::Desktop
                        && !reduce_motion(),
                ),
        )
    };
    effect(move || {
        if focused() {
            reveal();
        }
    });
    let base = view()
        .flex_none()
        .items_center()
        .justify_center()
        .role(AccessibilityRole::Tab)
        .test_id(id)
        .element_ref(&target)
        .label(label.clone())
        .accessibility_state(move || controls::selection(active))
        .px(move || {
            px(if ctx.get().controls().layout == ControlLayout::Tv {
                9.
            } else {
                6.
            })
        })
        .h(move || px(ctx.get().tabs().height))
        .hit_slop(move || controls::touch_insets(ctx.get(), ctx.get().tabs().height, Some(2.)))
        .on_layout(move |_: &Bounds<Points>| {
            if active || focused() {
                reveal();
            }
        })
        .on_press(press)
        .child(
            text(label)
                .number_of_lines(1)
                .text_size(move || px(ctx.get().controls().typography.label))
                .text_color(if active {
                    tokens::ACCENT
                } else {
                    tokens::MUTED
                })
                .font_weight(if active {
                    tokens::TITLE_WEIGHT
                } else {
                    FontWeight::NORMAL
                }),
        );
    focus_chrome(base, ctx, focused, move || active, tokens::radius::SM)
}

#[derive(Clone, PartialEq, Eq)]
pub struct Filter {
    pub label: String,
    pub selected: bool,
    pub sort: bool,
}

impl Filter {
    pub fn new(label: impl Into<String>, selected: bool, sort: bool) -> Self {
        Self {
            label: label.into(),
            selected,
            sort,
        }
    }
    pub fn view(
        &self,
        ctx: Memo<impl ControlContext>,
        focused: impl Fn() -> bool + Copy + 'static,
        press: impl Fn() + 'static,
    ) -> View {
        let selected = self.selected;
        controls::button(
            ctx,
            None,
            self.label.clone(),
            if self.sort {
                ButtonVariant::Ghost
            } else {
                ButtonVariant::Subtle
            },
            focused,
            move || selected,
            || true,
            press,
        )
        .px(px(6.))
        .gap(px(4.))
        .child(icon(icons::CHEVRON_DOWN, 13., || tokens::MUTED.rgba()))
    }
}

pub fn adjacent_week(index: usize, len: usize, newer: bool) -> Option<usize> {
    if index >= len {
        return None;
    }
    if newer {
        index.checked_sub(1)
    } else {
        index.checked_add(1).filter(|next| *next < len)
    }
}

pub fn week_step(
    ctx: Memo<impl ControlContext>,
    newer: bool,
    enabled: bool,
    focused: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    controls::render_icon_button(
        ctx,
        if newer {
            icons::CHEVRON_RIGHT
        } else {
            icons::BACK
        },
        if newer { "下一期" } else { "上一期" },
        Some(match ctx.get_untracked().controls() {
            style if style.layout == ControlLayout::Tv => 40.,
            style if style.layout == ControlLayout::Desktop => 30. * style.typography.body / 14.,
            _ => 30.,
        }),
        focused,
        || false,
        move || enabled,
        press,
    )
    .test_id(if newer { "week-next" } else { "week-prev" })
}

pub fn heading(
    ctx: Memo<impl ControlContext>,
    title: impl Into<SharedString>,
    action: &'static str,
    focused: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
    id: &str,
) -> View {
    MediaRail::heading(
        text(title.into())
            .text_color(tokens::INK)
            .font_weight(FontWeight::MEDIUM)
            .text_size(move || px(ctx.get().controls().typography.section))
            .number_of_lines(1),
        controls::button(
            ctx,
            None,
            action,
            ButtonVariant::Subtle,
            focused,
            || false,
            || true,
            press,
        )
        .gap(px(3.))
        .child(icon(icons::CHEVRON_RIGHT, 12., || tokens::MUTED.rgba()))
        .test_id(id),
        4.,
    )
}

#[derive(Clone, Copy, PartialEq)]
pub struct Grid {
    pub columns: u32,
    pub estimated_height: f32,
    pub margin: f32,
    pub gap: f32,
    pub row_gap: f32,
}

impl Grid {
    pub fn skeleton(self, height: f32, card: impl Fn() -> View + Copy) -> View {
        let rows = (height / (self.estimated_height + self.row_gap)).ceil() as usize;
        view()
            .test_id("grid-loading")
            .role(AccessibilityRole::Status)
            .label("正在加载…")
            .w_full()
            .gap(px(self.row_gap))
            .children((0..rows.min(6)).map(move |_| {
                view()
                    .flex_row()
                    .flex_none()
                    .gap(px(self.gap))
                    .children((0..self.columns).map(move |_| card()))
            }))
    }
}

pub fn grid<K: std::hash::Hash>(
    handle: ElementRef,
    layout: impl Fn() -> Grid + Copy + 'static,
    count: impl Fn() -> usize + 'static,
    key: impl Fn(usize) -> K + 'static,
    card: impl Fn(Position) -> View + 'static,
) -> nsh_core::element::List {
    let layout = computed(layout);
    list(count, card)
        .element_ref(&handle)
        .flex_1()
        .columns(move || layout.get().columns)
        .estimated_item_size(move || px(layout.get().estimated_height))
        .content_padding_x(move || px(layout.get().margin))
        .column_gap(move || px(layout.get().gap))
        .row_gap(move || px(layout.get().row_gap))
        .key_at(key)
}

pub fn quick_entries<const N: usize>(
    ctx: Memo<impl ControlContext>,
    container_id: &str,
    items: [(&'static str, &'static str, &'static str); N],
    focused: impl Fn(usize) -> bool + Copy + 'static,
    press: impl Fn(usize) + Copy + 'static,
) -> View {
    use crate::{controls::selection, focus::shows_focus};
    view()
        .test_id(container_id)
        .w_full()
        .flex_row()
        .gap(px(6.))
        .pb(px(6.))
        .children(
            items
                .into_iter()
                .enumerate()
                .map(move |(i, (id, title, glyph))| {
                    let focused = move || focused(i);

                    let surface = view()
                        .w_full()
                        .h(px(36.))
                        .rounded(px(tokens::radius::SM))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(px(4.))
                        .child(icon(glyph, 16., || tokens::INK.rgba()))
                        .child(
                            text(title)
                                .number_of_lines(1)
                                .text_color(tokens::INK)
                                .text_size(move || {
                                    px(if ctx.get().controls().safe_width < 350. {
                                        12.
                                    } else {
                                        13.
                                    })
                                }),
                        );
                    view()
                        .test_id(id)
                        .flex_1()
                        .min_w_0()
                        .h(px(44.))
                        .justify_center()
                        .role(AccessibilityRole::Button)
                        .label(title)
                        .accessibility_state(move || selection(shows_focus(ctx.get(), focused())))
                        .on_press(move || {
                            press(i);
                        })
                        .child(
                            focus_chrome(surface, ctx, focused, || false, tokens::radius::SM)
                                .border(move || {
                                    px(if shows_focus(ctx.get(), focused()) {
                                        crate::focus::focus_border_width(ctx.get())
                                    } else {
                                        1. / pixel_ratio().max(1.)
                                    })
                                })
                                .border_color(move || {
                                    if shows_focus(ctx.get(), focused()) {
                                        tokens::FOCUS_RING.rgba()
                                    } else {
                                        tokens::BORDER.rgba()
                                    }
                                })
                                .bg(move || {
                                    if shows_focus(ctx.get(), focused()) {
                                        tokens::FOCUS_SURFACE.rgba()
                                    } else {
                                        tokens::SURFACE.rgba()
                                    }
                                })
                                .pointer_events(PointerEvents::None),
                        )
                }),
        )
}

pub fn popular(
    ctx: Memo<impl ControlContext>,
    titles: [&'static str; 3],
    focused: impl Fn(usize) -> bool + Copy + 'static,
    press: impl Fn(usize) + Copy + 'static,
) -> View {
    quick_entries(
        ctx,
        "popular-entries",
        [
            ("popular-entry-0", titles[0], icons::TROPHY),
            ("popular-entry-1", titles[1], icons::CALENDAR),
            ("popular-entry-2", titles[2], icons::FLAME),
        ],
        focused,
        press,
    )
}

pub fn subareas<'a, K: Copy + 'a>(
    items: impl IntoIterator<Item = (K, &'a str)> + 'a,
) -> impl Iterator<Item = (Option<K>, &'a str)> {
    std::iter::once((None, "全部")).chain(items.into_iter().map(|(key, name)| (Some(key), name)))
}
