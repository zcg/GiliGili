use crate::controls::selection;
use crate::{
    icons::{CLOCK, DONE, icon},
    tokens::{self, player, radius},
    video_tile,
};
use nsh_core::{element::ImageSrc, prelude::*};

pub struct VideoCard;

impl VideoCard {
    pub fn watch_later_button(
        saved: impl Fn() -> bool + Copy + 'static,
        busy: impl Fn() -> bool + Copy + 'static,
        press: impl Fn() + 'static,
    ) -> View {
        let label = move || {
            if saved() {
                "移出稍后再看"
            } else {
                "加入稍后再看"
            }
        };
        view()
            .absolute()
            .top_0()
            .right_0()
            .size(px(44.))
            .items_center()
            .justify_center()
            .role(AccessibilityRole::Button)
            .label(label)
            .tooltip(crate::controls::icon_hint(label))
            .accessibility_state(move || AccessibilityState {
                disabled: busy(),
                ..selection(saved())
            })
            .on_press(move || {
                if !busy() {
                    press();
                }
            })
            .active(|v| v.opacity(0.72))
            .child(
                view()
                    .size(px(26.))
                    .rounded(px(radius::SM))
                    .items_center()
                    .justify_center()
                    .bg(rgb(player::SCRIM).opacity(player::COVER_ICON_BG_ALPHA))
                    .hover(|v| v.bg(rgb(player::SCRIM).opacity(0.6)))
                    .opacity(move || if busy() { 0.45_f32 } else { 1. })
                    .child(dynamic(move || {
                        let alpha = if saved() {
                            player::COVER_ICON_ACTIVE_ALPHA
                        } else {
                            player::COVER_ICON_ALPHA
                        };
                        icon(if saved() { DONE } else { CLOCK }, 15., move || {
                            rgb(0xffffff).opacity(alpha)
                        })
                    })),
            )
    }

    pub fn content(
        summary: impl IntoReactive<SharedString>,
        cover: impl IntoElement,
        caption: impl IntoElement,
    ) -> View {
        video_tile()
            .min_w_0()
            .label(summary)
            .child(cover)
            .child(caption)
    }

    pub fn interactive(
        card: View,
        focused: impl Fn() -> bool + Copy + 'static,
        surface: impl Fn() -> Rgba + 'static,
        open: impl Fn() + 'static,
        options: impl Fn() + Copy + 'static,
    ) -> View {
        card.rounded(px(8.))
            .border(move || px(if focused() { 2. } else { 1. }))
            .border_color(move || {
                if focused() {
                    tokens::FOCUS_RING.rgba()
                } else {
                    tokens::transparent()
                }
            })
            .bg(move || {
                if focused() {
                    tokens::FOCUS_SURFACE.rgba()
                } else {
                    surface()
                }
            })
            .hover(|v| v.bg(tokens::HOVER))
            .active(|v| v.opacity(0.8))
            .accessibility_state(move || selection(focused()))
            .on_press(open)
            .map(move |card| crate::controls::with_card_menu(card, options))
    }

    pub fn cover(art: impl IntoElement, radius: f32) -> View {
        view()
            .aspect_ratio(16. / 9.)
            .overflow_hidden()
            .rounded(px(radius))
            .child(art)
    }

    pub fn image(
        url: impl Fn() -> Option<String> + Copy + 'static,
        fallback: impl Fn() -> View + 'static,
    ) -> View {
        Self::cover_image(url, false, fallback)
    }

    pub fn cover_image(
        url: impl Fn() -> Option<String> + Copy + 'static,
        placeholder: bool,
        fallback: impl Fn() -> View + 'static,
    ) -> View {
        let url = computed(url);
        let result = signal(None::<(String, bool)>);
        view()
            .absolute()
            .inset_0()
            .child(when(
                move || {
                    url.with(|src| match src {
                        None => true,
                        Some(src) => result.with(|state| match state {
                            Some((key, loaded)) if key == src => !loaded,
                            _ => placeholder,
                        }),
                    })
                },
                fallback,
            ))
            .child(when(
                move || url.with(Option::is_some),
                move || {
                    image(move || ImageSrc::from(url.get().unwrap_or_default()))
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ResizeMode::Cover)
                        .on_load(move |_: &Size<DevicePixels>| {
                            result.set(if placeholder {
                                url.get_untracked().map(|s| (s, true))
                            } else {
                                None
                            });
                        })
                        .on_error(move |_: &str| {
                            result.set(url.get_untracked().map(|s| (s, false)))
                        })
                },
            ))
    }

    pub fn progress(fraction: impl Fn() -> f32 + 'static, height: f32) -> View {
        view()
            .absolute()
            .bottom_0()
            .left_0()
            .h(px(height))
            .bg(tokens::ACCENT)
            .w(move || relative(fraction().clamp(0., 1.)))
            .pointer_events(PointerEvents::None)
    }

    pub fn duration(
        label: impl IntoReactive<SharedString>,
        scale: impl Fn() -> f32 + Copy + 'static,
        fill: Rgba,
        ink: Rgba,
    ) -> View {
        view()
            .absolute()
            .right(move || px(6. * scale()))
            .bottom(move || px(6. * scale()))
            .max_w_full()
            .px(move || px(4. * scale()))
            .rounded(px(4.))
            .bg(fill)
            .pointer_events(PointerEvents::None)
            .child(
                text(label)
                    .number_of_lines(1)
                    .text_size(move || px(11. * scale()))
                    .line_height(move || px(14. * scale()))
                    .text_color(ink),
            )
    }
}
