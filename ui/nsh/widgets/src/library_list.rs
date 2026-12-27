use crate::{
    controls::{ButtonVariant, SegmentedControl, SegmentedItem, button},
    tokens::{self, ControlContext},
};
use nsh_core::prelude::*;

pub fn sections(
    ctx: Memo<impl ControlContext>,
    labels: &'static [&'static str],
    compact: &'static [&'static str],
    short: impl Fn() -> bool + Copy + 'static,
    selected: impl Fn() -> usize + Copy + 'static,
    focused: impl Fn(usize) -> bool + Copy + 'static,
    press: impl Fn(usize) + Copy + 'static,
) -> View {
    let items = labels
        .iter()
        .enumerate()
        .map(|(i, &label)| {
            SegmentedItem::new(move || {
                SharedString::from(if short() {
                    compact.get(i).copied().unwrap_or(label)
                } else {
                    label
                })
            })
            .with_accessible_label(label)
            .with_test_id(format!("library-section-{i}"))
        })
        .collect();
    let max_width = if ctx.get_untracked().controls().layout == tokens::ControlLayout::Tv {
        140.
    } else {
        120.
    };
    SegmentedControl::new()
        .equal_width(true)
        .max_item_width(max_width)
        .role(AccessibilityRole::Tab)
        .view(ctx, items, selected, focused, || true, press)
        .flex_1()
        .min_w_0()
        .max_w(px(max_width * labels.len().max(1) as f32 + 12.))
}

pub fn history_confirmation(
    ctx: Memo<impl ControlContext>,
    title: &'static str,
    name: Option<String>,
    description: String,
    status: (Signal<bool>, Signal<Option<String>>),
    focused: impl Fn(bool) -> bool + Copy + 'static,
    respond: impl Fn(bool) + Copy + 'static,
) -> View {
    let (saving, failure) = status;
    let all = name.is_none();
    let choice = move |approve: bool| {
        let caption = if !approve {
            "取消"
        } else if all {
            "清空"
        } else {
            "移除"
        };
        button(
            ctx,
            None,
            caption,
            if approve {
                ButtonVariant::Destructive
            } else {
                ButtonVariant::Outlined
            },
            move || focused(approve),
            || false,
            move || !saving.get(),
            move || respond(approve),
        )
        .min_w(px(84.))
        .test_id(if approve {
            "history-approve"
        } else {
            "history-cancel"
        })
    };
    view()
        .absolute()
        .inset_0()
        .p(px(16.))
        .bg(rgb(tokens::player::SCRIM).opacity(0.68))
        .items_center()
        .justify_center()
        .child(
            view()
                .test_id("history-confirm")
                .w_full()
                .max_w(px(470.))
                .bg(tokens::POPOVER)
                .border_1()
                .border_color(tokens::hairline)
                .rounded(px(tokens::radius::XL))
                .p(px(16.))
                .gap(px(12.))
                .child(
                    text(title)
                        .text_size(move || px(ctx.get().controls().typography.section))
                        .text_color(tokens::INK)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(name.map(|value| {
                    text(value)
                        .text_size(move || px(ctx.get().controls().typography.body))
                        .text_color(tokens::INK)
                        .number_of_lines(2)
                }))
                .child(
                    text(move || {
                        if saving.get() {
                            "正在移除…".to_owned()
                        } else {
                            failure.get().unwrap_or_else(|| description.clone())
                        }
                    })
                    .text_size(move || px(ctx.get().controls().typography.meta))
                    .text_color(tokens::MUTED),
                )
                .child(
                    view()
                        .flex_row()
                        .justify_end()
                        .gap(px(12.))
                        .child(choice(false))
                        .child(choice(true)),
                ),
        )
}
