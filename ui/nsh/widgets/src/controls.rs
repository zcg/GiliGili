//! Shared interactive buttons, pills, grouped settings surfaces, dividers, headers,
//! and cover scrim atoms.

use nsh_core::prelude::*;

use crate::{
    focus::{focus_border_width, focus_chrome, shows_focus},
    icons::icon,
    tokens::{self, ControlContext, ControlLayout},
};

mod button;
mod filter_strip;
mod segmented;
pub(crate) use button::phone_hit_slop;
pub use button::{
    ButtonVariant, action_pill, button, check_button, checks_fit, icon_button, icon_button_base,
    icon_hint, pill_button, render_icon_button, sized_icon_button,
};
pub use filter_strip::{FilterItem, FilterStrip};
pub use segmented::{SegmentedControl, SegmentedItem, segment_thumb_layer};

/// Subtle bottom linear gradient scrim overlaid on video/live covers so duration
/// badges remain legible over bright thumbnails.
pub fn cover_scrim(height: f32) -> View {
    view()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(height))
        .bg_linear_to_t()
        .gradient_from(rgb(tokens::player::SCRIM).opacity(tokens::player::COVER_SCRIM_ALPHA))
        .gradient_to(tokens::transparent())
        .pointer_events(PointerEvents::None)
}

/// Consistent section header label for Settings, Sheets, and Detail panels.
pub fn section_header(
    title: impl IntoReactive<SharedString>,
    ctx: Memo<impl ControlContext>,
) -> View {
    view()
        .px(px(tokens::space::LG))
        .pt(px(tokens::space::LG))
        .pb(px(tokens::space::SM))
        .child(
            text(title)
                .text_size(move || px(ctx.get().controls().typography.meta))
                .text_color(tokens::MUTED)
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1),
        )
}

pub fn with_card_menu(card: View, open: impl Fn() + Copy + 'static) -> View {
    card.on_long_press(open)
        .on_context_menu(move |_: &ContextMenuEvent| open())
}

pub fn divider() -> View {
    view().h(px(1.)).w_full().flex_none().bg(tokens::hairline)
}

/// Internal inset hairline divider placed between rows inside [`grouped_surface`].
pub fn inset_divider(inset_left: f32) -> View {
    view()
        .w_full()
        .flex_none()
        .pl(px(inset_left))
        .pr(px(tokens::space::LG))
        .child(view().h(px(1.)).w_full().bg(tokens::hairline))
}

pub fn grouped_surface(
    ctx: Memo<impl ControlContext>,
    content: impl IntoElement + 'static,
) -> View {
    view()
        .w_full()
        .max_w(px(tokens::space::SETTINGS_MAX_WIDTH))
        .flex_col()
        .rounded(move || {
            let style = ctx.get().controls();
            px(if style.layout == ControlLayout::Phone {
                style.radii.medium
            } else {
                style.radii.small
            })
        })
        .bg(tokens::SURFACE)
        .border_1()
        .border_color(tokens::hairline)
        .overflow_hidden()
        .child(content)
}

/// Borderless row placed inside [`grouped_surface`], separated by an optional inset `1px`
/// hairline and highlighted with a calm neutral surface lift + focus ring only on TV/keyboard.
#[allow(clippy::too_many_arguments)]
pub fn grouped_row(
    ctx: Memo<impl ControlContext>,
    leading_icon: Option<&'static str>,
    title: impl IntoReactive<SharedString>,
    subtitle: Option<SharedString>,
    trailing: impl IntoElement + 'static,
    show_divider: bool,
    divider_inset: f32,
    focused: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    let row = control_row(ctx, leading_icon, title, subtitle, trailing, focused, false)
        .role(AccessibilityRole::Button)
        .accessibility_state(move || selection(shows_focus(ctx.get(), focused())))
        .on_press(on_press);
    row.children(show_divider.then(|| inset_divider(divider_inset).absolute().left_0().bottom_0()))
}

pub(crate) fn touch_insets(
    ctx: impl ControlContext,
    height: f32,
    horizontal: Option<f32>,
) -> EdgeInsets {
    if ctx.controls().layout == ControlLayout::Tv {
        return EdgeInsets::default();
    }
    touch_insets_for_height(height, horizontal)
}

pub(crate) fn touch_insets_for_height(height: f32, horizontal: Option<f32>) -> EdgeInsets {
    let vertical = px(((tokens::MIN_TOUCH_TARGET - height) * 0.5).max(0.));
    let horizontal = horizontal.map_or(vertical, px);
    EdgeInsets {
        top: vertical,
        bottom: vertical,
        left: horizontal,
        right: horizontal,
    }
}

pub fn switch_state(checked: bool, focused: bool, enabled: bool) -> AccessibilityState {
    AccessibilityState {
        checked: Some(if checked {
            nsh_core::Checked::True
        } else {
            nsh_core::Checked::False
        }),
        selected: focused,
        disabled: !enabled,
        ..Default::default()
    }
}

pub const SPINNER_PERIOD_MS: f32 = 900.;

pub fn switch_colors(
    surface: Rgba,
    accent: Rgba,
    ink: Rgba,
    checked: bool,
    tv: bool,
) -> (Rgba, Rgba) {
    let track = if checked {
        surface.blend(accent.opacity(0.72))
    } else {
        ink.opacity(if tv { 0.24 } else { 0.16 })
    };
    (track, rgb(0xffffff))
}

pub fn loading_spinner(size: f32, color: impl Fn() -> Rgba + Copy + 'static) -> View {
    let angle = signal(-std::f32::consts::FRAC_PI_2);
    let owner = Owner::current();
    let running: Stored<Option<Spawned<()>>> = stored(None);
    let cancel = move || {
        if let Some(task) = running.replace(None) {
            task.cancel();
        }
    };
    cleanup(cancel);
    effect(move || {
        cancel();
        if reduce_motion() {
            angle.set(-std::f32::consts::FRAC_PI_2);
            return;
        }
        let task = owner.run(|| {
            spawn(async move {
                let start = next_frame().await;
                loop {
                    let now = next_frame().await;
                    let elapsed = now.saturating_duration_since(start).as_secs_f32();
                    let turns = (elapsed * 1000. / SPINNER_PERIOD_MS).fract();
                    angle.set(turns * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2);
                }
            })
        });
        running.replace(Some(task));
    });
    let center = size * 0.5;
    let stroke = 1.75_f32;
    let radius = (center - stroke).max(1.);
    view()
        .test_id("loading-spinner")
        .size(px(size))
        .flex_none()
        .child(
            canvas(move || {
                let start = angle.get();
                let end = start + 0.75 * std::f32::consts::TAU;
                Painter::new()
                    .stroke_color(color())
                    .line_width(px(stroke))
                    .line_cap(nsh_core::canvas::LineCap::Round)
                    .begin_path()
                    .arc(
                        px(center),
                        px(center),
                        px(radius),
                        radians(start),
                        radians(end),
                    )
                    .stroke()
            })
            .size(px(size)),
        )
}

pub fn switch_indicator(
    ctx: Memo<impl ControlContext>,
    checked: impl Fn() -> bool + Copy + 'static,
) -> View {
    let height = move || match ctx.get().controls().layout {
        ControlLayout::Phone => 20.,
        ControlLayout::Tv => 22.,
        ControlLayout::Desktop => 16.,
    };
    let desktop = move || ctx.get().controls().layout == ControlLayout::Desktop;
    let tv = move || ctx.get().controls().layout == ControlLayout::Tv;
    let travel = move || if desktop() { 13. } else { height() * 0.8 };
    let colors = move || {
        switch_colors(
            tokens::SURFACE.rgba(),
            tokens::ACCENT.rgba(),
            tokens::INK.rgba(),
            checked(),
            tv(),
        )
    };
    view()
        .flex_none()
        .w(move || px(height() + travel()))
        .h(move || px(height()))
        .rounded(px(tokens::radius::PILL))
        .bg(move || colors().0)
        .border_1()
        .border_color(move || {
            if checked() {
                tokens::transparent()
            } else {
                tokens::INK.rgba().opacity(0.08)
            }
        })
        .p(px(1.))
        .child(
            view()
                .flex_none()
                .size(move || px(height() - 4.))
                .ml(move || px(if checked() { travel() } else { 0. }))
                .rounded(px(tokens::radius::PILL))
                .bg(move || colors().1)
                .border(px(0.5))
                .border_color(move || {
                    if checked() {
                        tokens::transparent()
                    } else {
                        tokens::INK.rgba().opacity(0.10)
                    }
                }),
        )
}

pub enum RowNote {
    Subtitle(Option<SharedString>),
    Help(&'static str, &'static str),
}

impl From<Option<SharedString>> for RowNote {
    fn from(value: Option<SharedString>) -> Self {
        Self::Subtitle(value)
    }
}

fn help_button(ctx: Memo<impl ControlContext>, id: &'static str, help: &'static str) -> View {
    let anchor = element_ref();
    let open = signal(false);
    let panel = move || {
        view()
            .w(move || px(264_f32.min(ctx.get().controls().safe_width - 24.)))
            .px(px(12.))
            .py(px(9.))
            .bg(tokens::POPOVER)
            .rounded(px(9.))
            .shadow([BoxShadow {
                offset_x: px(0.),
                offset_y: px(4.),
                blur: px(14.),
                spread: px(0.),
                color: rgb(0).opacity(0.16).to_packed(),
                inset: false,
            }])
            .border_1()
            .border_color(tokens::hairline_strong)
            .child(
                text(help)
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    .text_color(tokens::INK),
            )
    };
    view()
        .test_id(&format!("{id}-help"))
        .role(AccessibilityRole::Button)
        .label(format!("说明，{help}"))
        .element_ref(&anchor)
        .flex_none()
        .size(px(26.))
        .hit_slop(move || touch_insets(ctx.get(), 26., None))
        .rounded(px(tokens::radius::PILL))
        .active(|s| s.bg(tokens::PRESSED))
        .items_center()
        .justify_center()
        .tooltip(panel())
        .on_press(move || open.set(!open.get_untracked()))
        .child(icon(tokens::icons::INFO, 14., || tokens::META.rgba()))
        .child(when(
            move || open.get(),
            move || {
                view().absolute().child(
                    overlay()
                        .anchor(&anchor)
                        .placement(Placement::Bottom)
                        .offset(px(3.))
                        .margin(px(8.))
                        .on_press_outside(move |_: &Point<Points>| open.set(false))
                        .on_cancel(move || open.set(false))
                        .child(panel().test_id("settings-help-popover")),
                )
            },
        ))
}

#[allow(clippy::too_many_arguments)]
pub fn switch_row(
    ctx: Memo<impl ControlContext>,
    leading_icon: Option<&'static str>,
    title: impl IntoReactive<SharedString>,
    subtitle: impl Into<RowNote>,
    focused: impl Fn() -> bool + Copy + 'static,
    checked: impl Fn() -> bool + Copy + 'static,
    enabled: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    control_row(
        ctx,
        leading_icon,
        title,
        subtitle,
        switch_indicator(ctx, checked),
        focused,
        false,
    )
    .role(AccessibilityRole::Switch)
    .disabled(move || !enabled())
    .opacity(move || if enabled() { 1. } else { 0.45_f32 })
    .accessibility_state(move || {
        switch_state(checked(), shows_focus(ctx.get(), focused()), enabled())
    })
    .on_press(on_press)
}

pub fn control_row(
    ctx: Memo<impl ControlContext>,
    leading_icon: Option<&'static str>,
    title: impl IntoReactive<SharedString>,
    subtitle: impl Into<RowNote>,
    trailing: impl IntoElement + 'static,
    focused: impl Fn() -> bool + Copy + 'static,
    stacked: bool,
) -> View {
    let title = title.into_reactive();
    let label_a11y = title.clone();
    let note = subtitle.into();
    let remote_help = matches!(note, RowNote::Help(..))
        && ctx.get_untracked().controls().layout == ControlLayout::Tv;
    let (subtitle, help) = match note {
        RowNote::Subtitle(sub) => (sub, None),
        RowNote::Help(_, help) if remote_help => (Some(help.into()), None),
        RowNote::Help(id, help) => (None, Some(help_button(ctx, id, help))),
    };
    view()
        .w_full()
        .when(!stacked, |v| v.flex_row().items_center())
        .when(stacked, |v| v.flex_col().items_start())
        .gap(px(if stacked {
            tokens::space::SM
        } else {
            tokens::space::SM + 2.
        }))
        .min_h(move || {
            px(match ctx.get().controls().layout {
                ControlLayout::Tv => 56.,
                ControlLayout::Desktop => 44.,
                ControlLayout::Phone => 48.,
            })
        })
        .px(px(tokens::space::LG - 4.))
        .py(px(6.))
        .rounded(move || px(ctx.get().controls().radii.medium))
        .border(move || px(focus_border_width(ctx.get())))
        .border_color(move || {
            if shows_focus(ctx.get(), focused()) {
                tokens::FOCUS_RING.rgba()
            } else {
                tokens::transparent()
            }
        })
        .bg(move || {
            if shows_focus(ctx.get(), focused()) {
                tokens::FOCUS_SURFACE.rgba()
            } else {
                tokens::transparent()
            }
        })
        .hover(|s| s.bg(move || tokens::HOVER.rgba().opacity(0.6)))
        .active(|s| s.bg(move || tokens::PRESSED.rgba().opacity(0.6)))
        .label(move || label_a11y.get())
        .children(leading_icon.map(|source| {
            dynamic(move || {
                let icon_size = ctx.get().controls().scale.icon * 0.85;
                icon(source, icon_size, move || {
                    (if shows_focus(ctx.get(), focused()) {
                        tokens::ACCENT
                    } else {
                        tokens::MUTED
                    })
                    .rgba()
                })
            })
        }))
        .child(
            view()
                .when(!stacked, |v| v.flex_1())
                .when(stacked, |v| v.w_full())
                .min_w_0()
                .flex_col()
                .gap(px(2.))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .child(
                            text(title)
                                .min_w_0()
                                .flex_shrink(1.)
                                .text_size(move || px(ctx.get().controls().typography.body))
                                .text_color(tokens::INK)
                                .number_of_lines(1),
                        )
                        .children(help),
                )
                .children(subtitle.map(|sub| {
                    when(
                        move || !remote_help || focused(),
                        move || {
                            text(sub.clone())
                                .text_size(move || px(ctx.get().controls().typography.meta))
                                .text_color(tokens::MUTED)
                                .number_of_lines(4)
                        },
                    )
                })),
        )
        .child(
            view()
                .flex_none()
                .flex_row()
                .when(stacked, |v| v.w_full())
                .items_center()
                .child(trailing),
        )
}

pub fn segmented(
    ctx: Memo<impl ControlContext>,
    id: &'static str,
    labels: Vec<String>,
    selected: Memo<usize>,
    enabled: impl Fn() -> bool + Copy + 'static,
    choose: impl Fn(usize) + Copy + 'static,
) -> View {
    let items = labels
        .into_iter()
        .enumerate()
        .map(|(index, label)| {
            SegmentedItem::new(label).with_test_id(format!("{id}-option-{index}"))
        })
        .collect();
    SegmentedControl::new().view(
        ctx,
        items,
        move || selected.get(),
        |_| false,
        enabled,
        choose,
    )
}

pub fn selection(selected: bool) -> AccessibilityState {
    AccessibilityState {
        selected,
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn speed_chip_grid(
    ctx: Memo<impl ControlContext>,
    id_prefix: &'static str,
    labels: Vec<String>,
    selected: impl Fn(usize) -> bool + Copy + 'static,
    focused: impl Fn(usize) -> bool + Copy + 'static,
    enabled: impl Fn() -> bool + Copy + 'static,
    choose: impl Fn(usize) + Copy + 'static,
) -> View {
    const COLS: usize = 4;
    let rows: Vec<Vec<(usize, String)>> = labels
        .into_iter()
        .enumerate()
        .collect::<Vec<_>>()
        .chunks(COLS)
        .map(|chunk| chunk.to_vec())
        .collect();
    view()
        .test_id(&format!("{id_prefix}-grid"))
        .w_full()
        .flex_col()
        .gap(px(tokens::space::SM))
        .children(rows.into_iter().map(move |row| {
            let pad = COLS.saturating_sub(row.len());
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(tokens::space::SM))
                .children(row.into_iter().map(move |(index, caption)| {
                    let is_selected = move || selected(index);
                    let is_focused = move || enabled() && shows_focus(ctx.get(), focused(index));
                    view()
                        .test_id(&format!("{id_prefix}-{index}"))
                        .flex_1()
                        .min_w_0()
                        .h(move || {
                            px(if ctx.get().controls().layout == ControlLayout::Tv {
                                42.
                            } else {
                                34.
                            })
                        })
                        .hit_slop(move || touch_insets(ctx.get(), 34., Some(2.)))
                        .rounded(px(tokens::radius::SM))
                        .items_center()
                        .justify_center()
                        .border(move || {
                            px(if is_focused() {
                                focus_border_width(ctx.get())
                            } else {
                                1.
                            })
                        })
                        .border_color(move || {
                            if is_focused() {
                                tokens::FOCUS_RING.rgba()
                            } else if is_selected() {
                                tokens::ACCENT.rgba().opacity(0.4)
                            } else {
                                tokens::BORDER.rgba()
                            }
                        })
                        .bg(move || {
                            if is_selected() {
                                tokens::active_fill_rgba()
                            } else if is_focused() {
                                tokens::FOCUS_SURFACE.rgba()
                            } else {
                                tokens::SURFACE.rgba()
                            }
                        })
                        .hover(move |s| {
                            s.bg(move || {
                                if is_selected() {
                                    tokens::active_fill_rgba()
                                } else {
                                    tokens::HOVER.rgba()
                                }
                            })
                        })
                        .active(|s| s.opacity(0.76))
                        .role(AccessibilityRole::Button)
                        .label(caption.clone())
                        .disabled(move || !enabled())
                        .opacity(move || if enabled() { 1. } else { 0.45_f32 })
                        .accessibility_state(move || AccessibilityState {
                            disabled: !enabled(),
                            ..selection(is_selected() || is_focused())
                        })
                        .on_press(move || {
                            if enabled() {
                                choose(index);
                            }
                        })
                        .child(dynamic(move || {
                            let active = is_selected();
                            text(caption.clone())
                                .font_family("monospace")
                                .text_size(px(13.5))
                                .font_weight(if active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(move || {
                                    (if active || is_focused() {
                                        tokens::ACCENT
                                    } else {
                                        tokens::INK
                                    })
                                    .rgba()
                                })
                                .number_of_lines(1)
                        }))
                }))
                .children((0..pad).map(|_| view().flex_1().min_w_0()))
        }))
}
