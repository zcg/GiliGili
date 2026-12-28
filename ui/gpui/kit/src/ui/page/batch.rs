use gpui_kit::{
    AnyElement, App, IntoElement, RenderOnce, Window,
    assets::IconName,
    component::{
        button::{Button, ButtonCustomVariant, ButtonVariants},
        checkbox::Checkbox,
        Sizable,
    },
    div,
    prelude::*,
    rgb,
};

use super::{Palette, soft_accent_colors, toolbar};
use crate::ui::{rem, tabular_numbers};

#[derive(IntoElement)]
pub struct BatchBar {
    palette: Palette,
    choices: Vec<AnyElement>,
    count: usize,
    actions: Vec<AnyElement>,
    remove: Option<Button>,
    done: Button,
}

impl BatchBar {
    pub fn new(palette: Palette, selector: impl IntoElement, count: usize, done: Button) -> Self {
        Self {
            palette,
            choices: vec![selector.into_any_element()],
            count,
            actions: Vec::new(),
            remove: None,
            done,
        }
    }

    pub fn choice(mut self, checkbox: Checkbox) -> Self {
        self.choices.push(checkbox.into_any_element());
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    pub fn remove(mut self, remove: Button) -> Self {
        self.remove = Some(remove);
        self
    }
}

impl RenderOnce for BatchBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = self.palette;
        toolbar()
            .w_full()
            .min_h(rem(38.))
            .py_1()
            .child(
                toolbar()
                    .min_w_0()
                    .gap_x_4()
                    .children(self.choices)
                    .when(self.count > 0, |group| {
                        group.child(
                            div()
                                .text_sm()
                                .font_features(tabular_numbers())
                                .text_color(rgb(palette.selection_ink()))
                                .whitespace_nowrap()
                                .child(format!("已选 {}", self.count)),
                        )
                    }),
            )
            .child(
                toolbar()
                    .min_w_0()
                    .ml_auto()
                    .justify_end()
                    .children(self.actions)
                    .children(self.remove)
                    .child(self.done.custom(soft_accent_colors(palette, cx)).px_3()),
            )
    }
}

pub fn batch_action(id: &'static str, icon: IconName, label: &'static str) -> Button {
    Button::new(id).small().ghost().icon(icon).label(label)
}

pub fn batch_remove(id: &'static str, label: &'static str, palette: Palette, cx: &App) -> Button {
    let danger = rgb(palette.danger.ink);
    Button::new(id).small().icon(IconName::Trash).label(label).custom(
        ButtonCustomVariant::new(cx)
            .foreground(danger.into())
            .color(gpui_kit::transparent_black())
            .hover(danger.opacity(0.14).into())
            .active(danger.opacity(0.20).into()),
    )
}

pub fn batch_done(id: &'static str) -> Button {
    Button::new(id).small().label("完成").tooltip_with_action(
        "退出管理",
        &ui_core::actions::Dismiss,
        Some("Global"),
    )
}
