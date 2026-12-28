use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Ghost,
    Subtle,
    Quiet,
    Outlined,
    Primary,
    Destructive,
}

impl Control {
    fn action(&self, press: Listener<PressEvent>) -> View {
        view()
            .flex_none()
            .flex_row()
            .items_center()
            .justify_center()
            .role(AccessibilityRole::Button)
            .disabled(self.bind(|s| !s.enabled()))
            .opacity(self.bind(|s| if s.enabled() { 1. } else { 0.45_f32 }))
            .accessibility_state(self.bind(|s| AccessibilityState {
                disabled: !s.enabled(),
                ..selection(s.active() || s.ring())
            }))
            .on_press(press)
    }
}

const CHECK_PADDING: f32 = tokens::space::SM;
const CHECK_ICON: f32 = 12.;
const CHECK_GAP: f32 = 3.;

fn check_width(ctx: impl ControlContext, caption: &str) -> f32 {
    let style = ctx.controls();
    let size = style.typography.label * font_scale();
    let text = measure_text(&format!("500 {size}px sans-serif"), caption).0;
    let inset = if style.layout == ControlLayout::Desktop {
        CHECK_ICON + CHECK_GAP + 12.
    } else {
        2. * CHECK_PADDING
    };
    (text + inset + 2. * focus_border_width(ctx))
        .ceil()
        .max(48.)
}

pub fn checks_fit<'a>(
    ctx: impl ControlContext,
    names: impl Iterator<Item = &'a str>,
    available: f32,
) -> bool {
    names
        .map(|name| check_width(ctx, name) + tokens::space::XS)
        .sum::<f32>()
        <= available
}

pub(crate) fn phone_hit_slop(ctx: impl ControlContext) -> EdgeInsets {
    let style = ctx.controls();
    let horizontal = if style.layout == ControlLayout::Phone {
        4.
    } else {
        2.
    };
    touch_insets(ctx, style.scale.pill_height, Some(horizontal))
}

pub fn check_button(
    ctx: Memo<impl ControlContext>,
    caption: &'static str,
    focused: impl Fn() -> bool + Copy + 'static,
    checked: impl Fn() -> bool + Copy + 'static,
    enabled: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    let state = Control::new(ctx, move || enabled() && focused(), checked, enabled);
    let desktop = ctx.get_untracked().controls().layout == ControlLayout::Desktop;
    check_button_inner(&state, caption, desktop, state.press(press))
}

fn check_button_inner(
    state: &Control,
    caption: &'static str,
    desktop: bool,
    press: Listener<PressEvent>,
) -> View {
    let ink = state.bind(|s| {
        if s.active() {
            tokens::ACCENT.rgba()
        } else {
            tokens::MUTED.rgba()
        }
    });
    let base = state
        .action(press)
        .label(caption)
        .role(AccessibilityRole::Switch)
        .accessibility_state(state.bind(|s| switch_state(s.active(), s.ring(), s.enabled())))
        .min_w(px(48.))
        .h(px(30.))
        .px(px(CHECK_PADDING))
        .hit_slop(state.bind(|s| touch_insets(s.style(), 30., Some(4.))))
        .when(desktop, |button| {
            let tint = ink.clone();
            button.px(px(6.)).gap(px(CHECK_GAP)).child(
                view()
                    .size(px(CHECK_ICON))
                    .child(when(state.bind(|s| s.active()), move || {
                        icon(tokens::icons::DONE, CHECK_ICON, tint.clone())
                    })),
            )
        })
        .child(
            text(caption)
                .text_size(state.bind(|s| px(s.style().typography.label)))
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1)
                .text_color(ink),
        );
    state
        .chrome(base, tokens::radius::SM.into_reactive())
        .bg(state.bind(|s| {
            if s.active() {
                tokens::active_fill_rgba()
            } else {
                tokens::INK.rgba().opacity(0.05)
            }
        }))
}

pub fn icon_button(
    ctx: Memo<impl ControlContext>,
    glyph: &'static str,
    name: &'static str,
    focused: impl Fn() -> bool + Copy + 'static,
    active: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    render_icon_button(ctx, glyph, name, None, focused, active, || true, press)
}

pub fn sized_icon_button(
    ctx: Memo<impl ControlContext>,
    glyph: &'static str,
    name: &'static str,
    size: f32,
    focused: impl Fn() -> bool + Copy + 'static,
    active: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    render_icon_button(
        ctx,
        glyph,
        name,
        Some(size),
        focused,
        active,
        || true,
        press,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_icon_button(
    ctx: Memo<impl ControlContext>,
    glyph: &'static str,
    name: &'static str,
    size: Option<f32>,
    focused: impl Fn() -> bool + Copy + 'static,
    active: impl Fn() -> bool + Copy + 'static,
    enabled: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    let state = Control::new(ctx, move || enabled() && focused(), active, enabled);
    let base = icon_button_inner(&state, glyph, name, size, state.press(press));
    let radius = state.bind(|s| s.style().radii.medium).into_reactive();
    state.chrome(base, radius)
}

#[allow(clippy::too_many_arguments)]
pub fn icon_button_base(
    ctx: Memo<impl ControlContext>,
    glyph: &'static str,
    name: &'static str,
    size: Option<f32>,
    focused: impl Fn() -> bool + Copy + 'static,
    active: impl Fn() -> bool + Copy + 'static,
    enabled: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    let state = Control::new(ctx, move || enabled() && focused(), active, enabled);
    icon_button_inner(&state, glyph, name, size, state.press(press))
}

fn icon_button_inner(
    state: &Control,
    glyph: &'static str,
    name: &'static str,
    size: Option<f32>,
    press: Listener<PressEvent>,
) -> View {
    let side = move |s: &dyn ControlState| size.unwrap_or_else(|| s.style().scale.button);
    let ink = state.bind(|s| {
        (if s.ring() || s.active() {
            tokens::ACCENT
        } else {
            tokens::INK
        })
        .rgba()
    });
    state
        .action(press)
        .size(state.bind(move |s| px(side(s))))
        .hit_slop(state.bind(move |s| touch_insets(s.style(), side(s), None)))
        .label(name)
        .tooltip(icon_hint(name))
        .child(dynamic(state.bind(move |s| {
            let size = size.map_or_else(|| s.style().scale.icon, |value| value * 0.5);
            icon(glyph, size, ink.clone())
        })))
}

#[allow(clippy::too_many_arguments)]
pub fn button(
    ctx: Memo<impl ControlContext>,
    glyph: Option<&'static str>,
    caption: impl IntoReactive<SharedString>,
    variant: ButtonVariant,
    focused: impl Fn() -> bool + Copy + 'static,
    active: impl Fn() -> bool + Copy + 'static,
    enabled: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    let state = Control::new(ctx, move || enabled() && focused(), active, enabled);
    button_inner(
        &state,
        glyph,
        caption.into_reactive(),
        variant,
        state.press(press),
    )
}

fn button_inner(
    state: &Control,
    glyph: Option<&'static str>,
    caption: Reactive<SharedString>,
    variant: ButtonVariant,
    press: Listener<PressEvent>,
) -> View {
    let ink = state.bind(move |s| {
        (if variant == ButtonVariant::Primary {
            tokens::ON_ACCENT
        } else if variant == ButtonVariant::Destructive {
            tokens::status::DANGER
        } else if s.ring() || s.active() {
            tokens::ACCENT
        } else if matches!(variant, ButtonVariant::Subtle | ButtonVariant::Quiet) {
            tokens::MUTED
        } else {
            tokens::INK
        })
        .rgba()
    });
    let ghost = matches!(variant, ButtonVariant::Ghost | ButtonVariant::Subtle);
    let border = |s: &dyn ControlState| {
        if s.ring() {
            focus_border_width(s.style())
        } else {
            1.
        }
    };
    let base = state
        .action(press)
        .h(state.bind(|s| px(s.style().scale.pill_height)))
        .px(state.bind(move |s| {
            let padding = if s.style().layout == ControlLayout::Tv {
                tokens::space::LG
            } else {
                tokens::space::MD
            };
            px(if ghost {
                padding
            } else {
                padding + 1. - border(s)
            })
        }))
        .gap(px(tokens::space::SM))
        .hit_slop(state.bind(|s| phone_hit_slop(s.style())))
        .label(caption.clone())
        .children(glyph.map(|source| {
            let ink = ink.clone();
            dynamic(state.bind(move |s| icon(source, s.style().scale.icon * 0.82, ink.clone())))
        }))
        .child(
            text(caption)
                .text_size(state.bind(|s| px(s.style().typography.label)))
                .text_color(ink)
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1),
        );
    if ghost {
        return state.chrome(base, state.bind(|s| s.style().radii.small).into_reactive());
    }
    let primary = variant == ButtonVariant::Primary;
    let quiet = variant == ButtonVariant::Quiet;
    base.rounded(state.bind(|s| px(s.style().radii.small)))
        .border(state.bind(move |s| px(border(s))))
        .border_color(state.bind(move |s| {
            if s.ring() && primary {
                tokens::INK.rgba()
            } else if s.ring() {
                tokens::FOCUS_RING.rgba()
            } else if primary {
                tokens::transparent()
            } else if quiet {
                if s.active() {
                    tokens::ACCENT.rgba().opacity(0.28)
                } else {
                    tokens::hairline()
                }
            } else {
                tokens::BORDER.rgba()
            }
        }))
        .bg(state.bind(move |s| {
            if primary {
                tokens::ACCENT.rgba()
            } else if s.active() {
                tokens::active_fill_rgba()
            } else if s.ring() {
                tokens::FOCUS_SURFACE.rgba()
            } else if quiet {
                tokens::transparent()
            } else {
                tokens::SURFACE.rgba()
            }
        }))
        .hover(|v| {
            v.bg(state.bind(move |s| {
                if primary {
                    tokens::ACCENT_HOVER.rgba()
                } else if s.active() {
                    tokens::active_fill_rgba()
                } else {
                    tokens::HOVER.rgba()
                }
            }))
        })
        .active(|s| s.opacity(0.76))
}

pub fn pill_button(
    ctx: Memo<impl ControlContext>,
    glyph: Option<&'static str>,
    caption: impl IntoReactive<SharedString>,
    focused: impl Fn() -> bool + Copy + 'static,
    active: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    button(
        ctx,
        glyph,
        caption,
        ButtonVariant::Ghost,
        focused,
        active,
        || true,
        press,
    )
}

pub fn action_pill(
    ctx: Memo<impl ControlContext>,
    glyph: &'static str,
    caption: impl IntoReactive<SharedString>,
    active: impl Fn() -> bool + Copy + 'static,
    focused: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    button(
        ctx,
        Some(glyph),
        caption,
        ButtonVariant::Outlined,
        focused,
        active,
        || true,
        press,
    )
}

pub fn icon_hint(name: impl IntoReactive<SharedString>) -> View {
    view()
        .bg(tokens::POPOVER)
        .px(px(tokens::space::SM))
        .py(px(tokens::space::XS))
        .rounded(px(tokens::radius::SM))
        .border_1()
        .border_color(tokens::hairline)
        .child(text(name).text_size(px(13.)).text_color(tokens::INK))
}
