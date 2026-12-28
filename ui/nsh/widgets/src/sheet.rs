use crate::{
    controls::{Control, selection},
    icons::{BACK, CHEVRON_RIGHT, CLOSE, DONE, icon},
    tokens::{self, ControlContext, ControlLayout},
};
use nsh_core::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetPresentation {
    BottomSheet,
    RightDrawer,
}

/// Visual and semantic configuration for [`sheet`].
#[derive(Clone, Debug)]
pub struct SheetConfig {
    pub test_id: &'static str,
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    /// Use high-opacity obsidian player drawer (`tokens::POPOVER @ TV_DRAWER_ALPHA`) on
    /// Right Drawers. Bottom Sheets always remain opaque (`SHEET_OPAQUE_ALPHA`) so background
    /// media never muddies foreground text.
    pub translucent: bool,
    /// Show a back chevron instead of a close `×` icon (e.g. when inside a sub-panel).
    pub show_back: bool,
    /// Omit the default title header row when the body renders its own top bar (e.g. tabs).
    pub hide_header: bool,
    pub alongside_video: bool,
    pub content_height: Option<f32>,
}

impl SheetConfig {
    pub fn new(test_id: &'static str, title: impl Into<SharedString>) -> Self {
        Self {
            test_id,
            title: title.into(),
            subtitle: None,
            translucent: false,
            show_back: false,
            hide_header: false,
            alongside_video: false,
            content_height: None,
        }
    }

    pub fn translucent(mut self) -> Self {
        self.translucent = true;
        self
    }

    pub fn with_back(mut self) -> Self {
        self.show_back = true;
        self
    }

    pub fn without_header(mut self) -> Self {
        self.hide_header = true;
        self
    }

    pub fn with_subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct SheetLayout {
    pub presentation: SheetPresentation,
    pub width: f32,
    pub height: f32,
    pub padding: Edges<f32>,
    pub dim: bool,
}

pub fn modal_backdrop(
    color: impl IntoReactive<AdaptiveColor>,
    on_dismiss: impl Fn() + 'static,
) -> View {
    modal_backdrop_inner(color.into_reactive(), on_dismiss.into_listener())
}

fn modal_backdrop_inner(color: Reactive<AdaptiveColor>, on_dismiss: Listener<PressEvent>) -> View {
    view()
        .absolute()
        .inset_0()
        .bg(color)
        .on_wheel(|_: &WheelEvent| {})
        .child(view().absolute().inset_0().on_press(on_dismiss))
}

pub fn sheet(
    ctx: Memo<impl ControlContext>,
    config: SheetConfig,
    layout: Memo<SheetLayout>,
    panel: View,
    on_dismiss: impl Fn() + Copy + 'static,
    body: impl IntoElement + 'static,
) -> View {
    sheet_inner(
        ctx,
        config,
        layout,
        panel,
        std::rc::Rc::new(on_dismiss),
        body.into_element(),
    )
}

fn sheet_inner(
    ctx: Memo<impl ControlContext>,
    config: SheetConfig,
    layout: Memo<SheetLayout>,
    panel: View,
    on_dismiss: std::rc::Rc<dyn Fn()>,
    body: AnyElement,
) -> View {
    let dismiss = on_dismiss.clone();
    let translucent = config.translucent;
    let show_back = config.show_back;
    let hide_header = config.hide_header;
    let glyph = if show_back { BACK } else { CLOSE };
    let dismiss_label = if show_back { "返回" } else { "关闭" };
    let title = config.title;
    let subtitle = config.subtitle;

    let panel_bg = move || match layout.get().presentation {
        SheetPresentation::BottomSheet => tokens::POPOVER
            .rgba()
            .opacity(tokens::player::SHEET_OPAQUE_ALPHA),
        SheetPresentation::RightDrawer => {
            if translucent {
                tokens::POPOVER
                    .rgba()
                    .opacity(tokens::player::TV_DRAWER_ALPHA)
            } else {
                tokens::CHROME.rgba()
            }
        }
    };

    let header = view()
        .flex_row()
        .items_center()
        .gap(px(tokens::space::SM))
        .min_h(move || {
            px(if ctx.get().controls().layout == ControlLayout::Tv {
                60.
            } else {
                52.
            })
        })
        .px(px(tokens::space::MD))
        .border_b(move || px(1. / pixel_ratio().max(1.)))
        .border_b_color(tokens::hairline)
        // Omit the mouse `×` close button on TV top-level drawers (TV closes via Back/Menu).
        .child(when(
            move || show_back || ctx.get().controls().layout != ControlLayout::Tv,
            move || {
                view()
                    .size(move || px(ctx.get().controls().scale.button))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(move || px(ctx.get().controls().radii.medium))
                    .role(AccessibilityRole::Button)
                    .label(dismiss_label)
                    .hover(|s| s.bg(tokens::HOVER))
                    .active(|s| s.opacity(0.75))
                    .on_press({
                        let dismiss = dismiss.clone();
                        move || dismiss()
                    })
                    .child(dynamic(move || {
                        let size = ctx.get().controls().scale.icon;
                        icon(glyph, size, || tokens::INK.rgba())
                    }))
            },
        ))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .pl(move || {
                    px(
                        if !show_back && ctx.get().controls().layout == ControlLayout::Tv {
                            tokens::space::XS
                        } else {
                            0.
                        },
                    )
                })
                .flex_col()
                .gap(px(2.))
                .child(
                    text(title)
                        .text_size(move || px(ctx.get().controls().typography.section))
                        .text_color(tokens::INK)
                        .font_weight(FontWeight::SEMIBOLD)
                        .number_of_lines(1),
                )
                .children(subtitle.map(|sub| {
                    text(sub)
                        .text_size(move || px(ctx.get().controls().typography.meta))
                        .text_color(tokens::MUTED)
                        .number_of_lines(1)
                })),
        );

    let panel = sheet_surface(panel, layout, 0.)
        .bg(panel_bg)
        .border_l(move || {
            px(
                if layout.get().presentation == SheetPresentation::RightDrawer {
                    1. / pixel_ratio().max(1.)
                } else {
                    0.
                },
            )
        })
        .border_l_color(tokens::hairline)
        .border_t(move || {
            px(
                if layout.get().presentation == SheetPresentation::BottomSheet {
                    1. / pixel_ratio().max(1.)
                } else {
                    0.
                },
            )
        })
        .border_t_color(tokens::hairline)
        .children((!hide_header).then_some(header))
        .child(view().flex_1().min_h_0().child(body));

    sheet_backdrop(config.test_id, layout, move || on_dismiss(), panel)
}

pub fn sheet_surface(panel: View, layout: Memo<SheetLayout>, drawer_radius: f32) -> View {
    let bottom = move || layout.get().presentation == SheetPresentation::BottomSheet;
    panel
        .flex_col()
        .overflow_hidden()
        .on_press(|| {})
        .w(move || px(layout.get().width))
        .h(move || px(layout.get().height))
        .rounded_tl(move || {
            px(if bottom() {
                tokens::radius::SHEET
            } else {
                drawer_radius
            })
        })
        .rounded_tr(move || px(if bottom() { tokens::radius::SHEET } else { 0. }))
        .rounded_bl(move || px(if bottom() { 0. } else { drawer_radius }))
        .pt(move || px(layout.get().padding.top))
        .pb(move || px(layout.get().padding.bottom))
        .pr(move || px(layout.get().padding.right))
        .pl(move || px(layout.get().padding.left))
        .child(when(bottom, move || {
            drag_handle().relative().left(move || {
                let pad = layout.get().padding;
                px((pad.right - pad.left) * 0.5)
            })
        }))
}

pub const HANDLE_HEIGHT: f32 = tokens::space::XS + tokens::space::SM;

pub fn drag_handle() -> View {
    view()
        .w_full()
        .flex_none()
        .items_center()
        .pb(px(tokens::space::SM))
        .child(
            view()
                .test_id("sheet-handle")
                .w(px(36.))
                .h(px(tokens::space::XS))
                .rounded_full()
                .bg(move || tokens::INK.rgba().opacity(0.22)),
        )
}

pub fn sheet_backdrop(
    id: &'static str,
    layout: Memo<SheetLayout>,
    on_dismiss: impl Fn() + 'static,
    panel: View,
) -> View {
    modal_backdrop(
        move || {
            if layout.get().dim {
                rgb(tokens::player::SCRIM).opacity(tokens::player::BACKDROP_ALPHA)
            } else {
                tokens::transparent()
            }
        },
        on_dismiss,
    )
    .test_id(id)
    .justify_end()
    .items_end()
    .child(panel)
}

#[allow(clippy::too_many_arguments)]
pub fn sheet_row(
    ctx: Memo<impl ControlContext>,
    leading_icon: Option<&'static str>,
    title: impl IntoReactive<SharedString>,
    detail: Option<SharedString>,
    focused: impl Fn() -> bool + Copy + 'static,
    selected: impl Fn() -> bool + Copy + 'static,
    has_submenu: bool,
    enabled: bool,
    on_press: impl Fn() + 'static,
) -> View {
    option_row(
        ctx,
        leading_icon,
        title,
        detail.unwrap_or_default(),
        focused,
        selected,
        has_submenu,
        move || enabled,
        on_press,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn option_row(
    ctx: Memo<impl ControlContext>,
    leading_icon: Option<&'static str>,
    title: impl IntoReactive<SharedString>,
    detail: impl IntoReactive<SharedString>,
    focused: impl Fn() -> bool + Copy + 'static,
    selected: impl Fn() -> bool + Copy + 'static,
    has_submenu: bool,
    enabled: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    styled_row(
        ctx,
        leading_icon,
        title,
        detail,
        focused,
        selected,
        has_submenu,
        enabled,
        on_press,
        false,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn styled_row(
    ctx: Memo<impl ControlContext>,
    leading_icon: Option<&'static str>,
    title: impl IntoReactive<SharedString>,
    detail: impl IntoReactive<SharedString>,
    focused: impl Fn() -> bool + Copy + 'static,
    selected: impl Fn() -> bool + Copy + 'static,
    has_submenu: bool,
    enabled: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
    compact: bool,
    numeric: bool,
) -> View {
    let state = Control::new(ctx, focused, selected, enabled);
    styled_row_inner(
        &state,
        leading_icon,
        title.into_reactive(),
        detail.into_reactive(),
        has_submenu,
        state.press(on_press),
        compact,
        numeric,
    )
}

#[allow(clippy::too_many_arguments)]
fn styled_row_inner(
    state: &Control,
    leading_icon: Option<&'static str>,
    title: Reactive<SharedString>,
    detail: Reactive<SharedString>,
    has_submenu: bool,
    press: Listener<PressEvent>,
    compact: bool,
    numeric: bool,
) -> View {
    let detail_a11y = detail.clone();
    let has_detail = detail.clone();
    let label_a11y = title.clone();
    let meta = state.bind(|s| px(s.style().typography.meta));
    let check = state.bind(|s| icon(DONE, s.style().scale.icon * 0.85, || tokens::ACCENT.rgba()));
    let base = view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(tokens::space::MD))
        .min_h(state.bind(|s| px(s.style().sheet_row_height)))
        .px(px(tokens::space::MD))
        .disabled(state.bind(|s| !s.enabled()))
        .opacity(state.bind(|s| if s.enabled() { 1. } else { 0.45_f32 }))
        .role(AccessibilityRole::Button)
        .label(move || {
            let summary = detail_a11y.get();
            if summary.is_empty() {
                label_a11y.get()
            } else {
                SharedString::from(format!("{} {}", label_a11y.get(), summary))
            }
        })
        .accessibility_state(state.bind(|s| AccessibilityState {
            disabled: !s.enabled(),
            ..selection(s.ring() || s.active())
        }))
        .on_press(press)
        .children(leading_icon.map(|source| state.leading_icon(source)))
        .child(
            text(title)
                .when(numeric, |t| t.font_family("monospace"))
                .flex_1()
                .min_w_0()
                .text_size(state.bind(move |s| {
                    px(if compact {
                        13.5
                    } else {
                        s.style().typography.body
                    })
                }))
                .text_color(state.bind(|s| {
                    let is_focused = s.ring();
                    (if is_focused {
                        tokens::INK
                    } else if s.active() {
                        tokens::ACCENT
                    } else {
                        tokens::INK
                    })
                    .rgba()
                }))
                .number_of_lines(1),
        )
        .child(when(
            move || !has_detail.get().is_empty(),
            move || {
                text(detail.clone())
                    .when(compact, |t| t.font_family("monospace"))
                    .min_w_0()
                    .max_w(relative(0.5))
                    .flex_shrink(1.)
                    .text_size(meta.clone())
                    .text_color(tokens::MUTED)
                    .number_of_lines(1)
            },
        ))
        .child(when(state.bind(|s| s.active()), move || {
            dynamic(check.clone())
        }))
        .children(has_submenu.then(|| {
            dynamic(state.bind(|s| {
                icon(CHEVRON_RIGHT, s.style().scale.icon * 0.78, || {
                    tokens::MUTED.rgba()
                })
            }))
        }));
    state.chrome(base, state.bind(|s| s.style().radii.small).into_reactive())
}

/// Focus-trapped vertical key handler for sheets and drawers.
///
/// Consumes all directional/confirm/back keys so they never leak to the background page.
pub fn sheet_key(
    key: &str,
    focus: Signal<usize>,
    count: usize,
    on_dismiss: impl FnOnce(),
    on_select: impl FnOnce(usize),
) -> bool {
    let current = focus.get_untracked();
    match key {
        "back" | "left" => {
            on_dismiss();
            true
        }
        "ok" | "right" if current < count => {
            on_select(current);
            true
        }
        "up" | "shiftTab" if count > 0 => {
            focus.set(current.saturating_sub(1));
            true
        }
        "down" | "tab" if count > 0 => {
            focus.set((current + 1).min(count - 1));
            true
        }
        "pageUp" if count > 0 => {
            focus.set(current.saturating_sub(5));
            true
        }
        "pageDown" if count > 0 => {
            focus.set((current + 5).min(count - 1));
            true
        }
        // Trap other navigation keys while sheet is active.
        "up" | "down" | "ok" | "right" | "pageUp" | "pageDown" | "tab" | "shiftTab" => true,
        _ => false,
    }
}

pub fn popover_surface(panel: View) -> View {
    panel
        .on_press(|| {})
        .bg(move || tokens::POPOVER.rgba().opacity(0.98))
        .rounded(px(10.))
        .shadow([BoxShadow {
            offset_x: px(0.),
            offset_y: px(4.),
            blur: px(14.),
            spread: px(0.),
            color: rgb(0).opacity(0.22).to_packed(),
            inset: false,
        }])
        .border(move || px(1. / pixel_ratio().max(1.)))
        .border_color(tokens::hairline_strong)
        .overflow_hidden()
}

pub fn anchored_popover(
    anchor: ElementRef,
    panel: View,
    margin: impl Fn() -> Points + 'static,
    room: Signal<Option<f32>>,
    hover: impl Fn(bool) + Copy + 'static,
    dismiss: impl Fn() + Copy + 'static,
) -> View {
    let panel = popover_surface(panel)
        .on_mouse_enter(move |_: &MouseEvent| hover(true))
        .on_mouse_leave(move |_: &MouseEvent| hover(false));
    view().absolute().child(
        overlay()
            .anchor(&anchor)
            .placement(Placement::Top)
            .offset(px(6.))
            .margin(margin)
            .on_position(move |p: &OverlayPosition| room.set(Some(p.available.height.0)))
            .on_press_outside(move |_: &Point<Points>| dismiss())
            .on_cancel(dismiss)
            .child(panel),
    )
}

pub fn back_row(title: SharedString, dismiss: impl Fn() + 'static) -> View {
    view()
        .flex_none()
        .flex_row()
        .items_center()
        .h(px(36.))
        .gap(px(6.))
        .border_b(move || px(1. / pixel_ratio().max(1.)))
        .border_color(tokens::hairline)
        .on_press(dismiss)
        .child(icon(BACK, 16., || tokens::INK.rgba()))
        .child(
            text(title)
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .text_color(tokens::INK)
                .number_of_lines(1),
        )
}
