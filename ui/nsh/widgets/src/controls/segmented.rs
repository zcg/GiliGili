use super::*;

#[derive(Clone)]
pub struct SegmentedItem {
    pub label: Reactive<SharedString>,
    pub accessible_label: Option<SharedString>,
    pub test_id: Option<SharedString>,
}

impl SegmentedItem {
    pub fn new(label: impl IntoReactive<SharedString>) -> Self {
        Self {
            label: label.into_reactive(),
            accessible_label: None,
            test_id: None,
        }
    }

    pub fn with_test_id(mut self, id: impl Into<SharedString>) -> Self {
        self.test_id = Some(id.into());
        self
    }

    pub fn with_accessible_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessible_label = Some(label.into());
        self
    }
}

pub fn segment_thumb_layer(radius: impl IntoReactive<f32> + Copy + 'static) -> View {
    segment_thumb_inner(radius.into_reactive())
}

fn segment_thumb_inner(radius: Reactive<f32>) -> View {
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::None)
        .child(dynamic(move || {
            let radius = radius.clone();
            let shadow = tokens::segment_thumb_shadow();
            view()
                .absolute()
                .inset_0()
                .rounded(move || px(radius.get()))
                .bg(tokens::SEGMENT_THUMB)
                .border(move || px(1. / pixel_ratio().max(1.)))
                .border_color(tokens::SEGMENT_THUMB_BORDER)
                .shadow([shadow])
        }))
}

fn sliding_thumb(
    ctx: Memo<impl ControlContext>,
    count: usize,
    selected: Reactive<Option<usize>>,
) -> View {
    let stride = signal(0.);
    let offset = animated_value(0.);
    let previous = stored(None);
    let index = selected.clone();
    effect(move || {
        let width = stride.get();
        let index = index.get();
        let last = previous.replace(index.map(|i| (i, width)));
        let Some(index) = index else { return };
        let x = width * index as f32;
        if !reduce_motion() && last.is_some_and(|(i, w)| i != index && w == width) {
            let _ = offset.timing(x, 180., Easing::EaseOut);
        } else {
            offset.set(x);
        }
    });
    view()
        .absolute()
        .left(px(2.))
        .right(px(2.))
        .top(px(3.))
        .bottom(px(3.))
        .pointer_events(PointerEvents::None)
        .on_layout(move |bounds: &Bounds<Points>| stride.set(bounds.size.width.0 / count as f32))
        .child(
            view()
                .h_full()
                .w(relative(1. / count as f32))
                .bind_translate_x(&offset)
                .opacity(move || {
                    if selected.get().is_some() && stride.get() > 0. {
                        1_f32
                    } else {
                        0_f32
                    }
                })
                .child(
                    segment_thumb_layer(move || ctx.get().controls().radii.small)
                        .left(px(1.))
                        .right(px(1.)),
                ),
        )
}

#[derive(Clone, Copy, Debug)]
pub struct SegmentedControl {
    equal_width: bool,
    compact: bool,
    full_width: bool,
    role: AccessibilityRole,
    max_item_width: Option<f32>,
}

impl Default for SegmentedControl {
    fn default() -> Self {
        Self::new()
    }
}

impl SegmentedControl {
    pub fn new() -> Self {
        Self {
            equal_width: false,
            compact: false,
            full_width: false,
            role: AccessibilityRole::Button,
            max_item_width: None,
        }
    }

    pub fn equal_width(mut self, equal: bool) -> Self {
        self.equal_width = equal;
        self
    }

    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub fn full_width(mut self, full: bool) -> Self {
        self.full_width = full;
        self
    }

    pub fn role(mut self, role: AccessibilityRole) -> Self {
        self.role = role;
        self
    }

    pub fn max_item_width(mut self, width: f32) -> Self {
        self.max_item_width = Some(width);
        self
    }

    pub fn view<S: Into<Option<usize>>>(
        self,
        ctx: Memo<impl ControlContext>,
        items: Vec<SegmentedItem>,
        selected: impl Fn() -> S + Copy + 'static,
        focused: impl Fn(usize) -> bool + Copy + 'static,
        enabled: impl Fn() -> bool + Copy + 'static,
        on_select: impl Fn(usize) + Copy + 'static,
    ) -> View {
        let selected = move || selected().into();
        self.view_inner(ctx, items, selected.into_reactive(), &|index| {
            let state = Control::new(
                ctx,
                move || focused(index),
                move || selected() == Some(index),
                enabled,
            );
            let press = state.press(move || on_select(index));
            (state, press)
        })
    }

    fn view_inner(
        self,
        ctx: Memo<impl ControlContext>,
        items: Vec<SegmentedItem>,
        selected: Reactive<Option<usize>>,
        option: &dyn Fn(usize) -> (Control, Listener<PressEvent>),
    ) -> View {
        let compact = self.compact;
        let equal_width = self.equal_width;
        let role = self.role;
        let max_item_width = self.max_item_width;
        let slide = equal_width
            && self.full_width
            && !compact
            && max_item_width.is_none()
            && role == AccessibilityRole::Tab
            && items.len() > 1
            && ctx.get_untracked().controls().layout == ControlLayout::Phone;

        let height = move || match ctx.get().controls().layout {
            ControlLayout::Tv => 42.,
            ControlLayout::Desktop if compact => 26.,
            ControlLayout::Desktop => 32.,
            ControlLayout::Phone if compact => 30.,
            ControlLayout::Phone => 34.,
        };
        let padding = move || {
            if compact && ctx.get().controls().layout != ControlLayout::Tv {
                2.
            } else {
                3.
            }
        };
        view()
            .flex_row()
            .items_center()
            .when(self.full_width, |v| v.w_full())
            .when(!self.full_width, |v| v.flex_none())
            .h(move || px(height()))
            .p(move || px(padding()))
            .hit_slop(move || touch_insets(ctx.get(), height(), Some(0.)))
            .gap(move || {
                px(if ctx.get().controls().layout == ControlLayout::Tv {
                    3.
                } else {
                    2.
                })
            })
            .rounded(move || {
                let radii = ctx.get().controls().radii;
                px(
                    if compact && ctx.get().controls().layout == ControlLayout::Desktop {
                        radii.small
                    } else {
                        radii.medium
                    },
                )
            })
            .bg(tokens::SEGMENT_TROUGH)
            .child(slide.then(|| sliding_thumb(ctx, items.len(), selected)))
            .children(items.into_iter().enumerate().map(move |(index, item)| {
                let (state, press) = option(index);
                let focused = |s: &dyn ControlState| s.enabled() && s.ring();
                let border = move |s: &dyn ControlState| {
                    if focused(s) {
                        focus_border_width(s.style())
                    } else {
                        0.
                    }
                };
                let a11y_label = item.accessible_label.clone();
                let label_for_a11y = item.label.clone();
                let mut option = view()
                    .relative()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .h_full()
                    .when(equal_width, |v| v.flex_1().min_w_0())
                    .when(!equal_width, |v| v.flex_none())
                    .when_some(max_item_width, |v, max| v.max_w(px(max)))
                    .px(state.bind(move |s| {
                        let layout = ctx.get().controls().layout;
                        px(match layout {
                            ControlLayout::Tv => 12.,
                            _ if equal_width => 6.,
                            _ if compact => 8.,
                            _ => 10.,
                        } - border(s))
                    }))
                    .rounded(move || px(ctx.get().controls().radii.small))
                    .border(state.bind(move |s| px(border(s))))
                    .border_color(state.bind(move |s| {
                        if focused(s) {
                            tokens::FOCUS_RING.rgba()
                        } else {
                            tokens::transparent()
                        }
                    }))
                    .bg(state.bind(move |s| {
                        if focused(s) && !s.active() {
                            tokens::FOCUS_SURFACE.rgba()
                        } else {
                            tokens::transparent()
                        }
                    }))
                    .hover(|v| {
                        v.bg(state.bind(move |s| {
                            if s.active() {
                                tokens::transparent()
                            } else {
                                tokens::INK.rgba().opacity(0.04)
                            }
                        }))
                    })
                    .active(|s| s.opacity(0.76))
                    .hit_slop(move || touch_insets(ctx.get(), height() - 2. * padding(), Some(1.)))
                    .role(role)
                    .label(move || a11y_label.clone().unwrap_or_else(|| label_for_a11y.get()))
                    .disabled(state.bind(|s| !s.enabled()))
                    .opacity(state.bind(|s| if s.enabled() { 1. } else { 0.45_f32 }))
                    .accessibility_state(state.bind(move |s| AccessibilityState {
                        disabled: !s.enabled(),
                        ..selection(s.active() || focused(s))
                    }))
                    .on_press(press)
                    .when(!slide, |v| {
                        v.child(when(state.bind(|s| s.active()), move || {
                            segment_thumb_layer(move || ctx.get().controls().radii.small)
                        }))
                    })
                    .child(dynamic(state.bind(move |s| {
                        let style = ctx.get().controls();
                        let active = s.active();
                        let focused_now = focused(s);
                        let weight = if active {
                            if style.layout == ControlLayout::Tv {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            }
                        } else {
                            FontWeight::NORMAL
                        };
                        let font_size = match style.layout {
                            ControlLayout::Tv => style.typography.label,
                            ControlLayout::Desktop if compact => 12.5,
                            _ if compact => 12.5,
                            _ => tokens::TypeScale::HANDHELD.label,
                        };
                        text(item.label.clone())
                            .text_size(px(font_size))
                            .font_weight(weight)
                            .number_of_lines(1)
                            .text_color(move || {
                                (if active {
                                    tokens::ACCENT
                                } else if focused_now {
                                    tokens::INK
                                } else {
                                    tokens::MUTED
                                })
                                .rgba()
                            })
                    })));
                if let Some(id) = item.test_id {
                    option = option.test_id(&id);
                }
                option
            }))
    }
}
