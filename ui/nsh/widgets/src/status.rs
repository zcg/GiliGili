use crate::{
    controls::{ButtonVariant, button},
    icons::{CLOCK, LIST, LOCK, PROFILE, REFRESH, icon},
    tokens::{self, ControlContext},
};
use nsh_core::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    Loading,
    Empty,
    Restricted,
    Error,
    SignIn,
}

impl Notice {
    pub fn inline(
        self,
        ctx: Memo<impl ControlContext>,
        title: impl IntoReactive<SharedString>,
    ) -> View {
        let color = if self == Self::Error {
            tokens::status::DANGER
        } else {
            tokens::MUTED
        };
        view().p(px(12.)).child(
            text(title)
                .text_color(color)
                .text_size(move || px(ctx.get().controls().typography.label)),
        )
    }

    pub fn panel(
        self,
        ctx: Memo<impl ControlContext>,
        title: impl IntoReactive<SharedString>,
        detail: Option<String>,
    ) -> View {
        let (glyph, color) = match self {
            Self::Loading => (CLOCK, tokens::MUTED),
            Self::Empty => (LIST, tokens::MUTED),
            Self::Restricted => (LOCK, tokens::MUTED),
            Self::Error => (REFRESH, tokens::status::DANGER),
            Self::SignIn => (PROFILE, tokens::ACCENT),
        };
        notice_panel(
            move || icon(glyph, 24., move || color.rgba()),
            title,
            detail,
            move || {
                let scale = ctx.get().controls().typography;
                [scale.body, scale.label]
            },
        )
    }

    pub fn action_variant(self) -> ButtonVariant {
        match self {
            Self::SignIn => ButtonVariant::Primary,
            Self::Loading | Self::Empty | Self::Restricted | Self::Error => ButtonVariant::Outlined,
        }
    }

    pub fn action(
        self,
        ctx: Memo<impl ControlContext>,
        title: impl IntoReactive<SharedString>,
        caption: &'static str,
        focused: impl Fn() -> bool + Copy + 'static,
        press: impl Fn() + 'static,
    ) -> View {
        self.panel(ctx, title, None).child(button(
            ctx,
            None,
            caption,
            self.action_variant(),
            focused,
            || false,
            || true,
            press,
        ))
    }
}

pub(crate) fn notice_panel<I: IntoElement>(
    icon: impl Fn() -> I + 'static,
    title: impl IntoReactive<SharedString>,
    detail: Option<String>,
    sizes: impl Fn() -> [f32; 2] + Copy + 'static,
) -> View {
    let roomy = signal(false);
    view()
        .min_w_0()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(when(move || roomy.get(), icon))
        .child(
            text(title)
                .text_center()
                .w_full()
                .max_w(px(tokens::space::SETTINGS_MAX_WIDTH))
                .text_size(move || px(sizes()[0]))
                .number_of_lines(3)
                .font_weight(FontWeight::MEDIUM)
                .text_color(tokens::INK),
        )
        .child(detail.map(|message| {
            text(message)
                .text_center()
                .w_full()
                .text_size(move || px(sizes()[1]))
                .max_w(px(400.))
                .text_color(tokens::MUTED)
        }))
        .flex_1()
        .on_layout(move |bounds: &Bounds<Points>| roomy.set(bounds.size.height.0 >= 128.))
        .px(px(16.))
}
