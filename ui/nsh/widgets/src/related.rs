use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub struct RelatedStyle<T = Rgba> {
    pub scale: f32,
    pub ink: T,
    pub meta: T,
    pub gap: f32,
    pub inset: f32,
    pub menu: f32,
    pub owner_size: f32,
}

impl<T: IntoReactive<AdaptiveColor>> RelatedStyle<T> {
    pub fn row(
        self,
        cover: impl IntoElement,
        title: impl IntoReactive<SharedString>,
        owner: impl IntoReactive<SharedString>,
    ) -> View {
        self.row_with_details(cover, title, Some(owner), None::<View>)
    }

    pub fn row_with_details(
        self,
        cover: impl IntoElement,
        title: impl IntoReactive<SharedString>,
        subtitle: Option<impl IntoReactive<SharedString>>,
        details: Option<impl IntoElement>,
    ) -> View {
        self.row_with_labels(
            cover,
            text(title).font_weight(FontWeight::MEDIUM),
            subtitle.map(text),
            details,
        )
    }

    pub fn row_with_labels(
        self,
        cover: impl IntoElement,
        title: Text,
        subtitle: Option<Text>,
        details: Option<impl IntoElement>,
    ) -> View {
        CardLayout {
            stacked: false,
            gap: self.gap,
            padding: [self.inset; 2],
            label_gap: self.inset,
        }
        .render(
            cover,
            title
                .text_size(px(14. * self.scale))
                .line_height(px(22. * self.scale)),
            subtitle.map(|label| {
                label
                    .text_size(px(self.owner_size * self.scale))
                    .mr(px(self.menu))
            }),
            details,
            [self.ink, self.meta],
        )
    }

    pub fn tile(
        cover: impl IntoElement,
        title: Text,
        subtitle: Text,
        colors: [T; 2],
        gap: f32,
        sizes: [f32; 2],
    ) -> View {
        CardLayout {
            stacked: true,
            gap,
            padding: [gap - 2.; 2],
            label_gap: gap,
        }
        .render(
            cover,
            title.text_size(px(sizes[0])),
            Some(subtitle.text_size(px(sizes[1]))),
            None::<View>,
            colors,
        )
    }
}

struct CardLayout {
    stacked: bool,
    gap: f32,
    padding: [f32; 2],
    label_gap: f32,
}

impl CardLayout {
    fn render<T: IntoReactive<AdaptiveColor>>(
        self,
        cover: impl IntoElement,
        title: Text,
        subtitle: Option<Text>,
        details: Option<impl IntoElement>,
        [ink, meta]: [T; 2],
    ) -> View {
        view()
            .w_full()
            .when(self.stacked, |card| card.flex_1().min_w_0().flex_col())
            .when(!self.stacked, |card| card.flex_row().items_center())
            .gap(px(self.gap))
            .px(px(self.padding[0]))
            .py(px(self.padding[1]))
            .role(AccessibilityRole::Button)
            .child(cover)
            .child(
                view()
                    .when(!self.stacked, |labels| labels.flex_1().min_w_0())
                    .gap(px(self.label_gap))
                    .child(title.number_of_lines(2).text_color(ink))
                    .children(subtitle.map(|label| label.text_color(meta).number_of_lines(1)))
                    .children(details),
            )
    }
}
