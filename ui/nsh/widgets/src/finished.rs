use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub enum FinishedPanel {
    Mobile {
        card_width: f32,
        gap: f32,
        hover: Rgba,
    },
}

impl FinishedPanel {
    pub const HEADING: &'static str = "相关推荐";
    pub const REPLAY: &'static str = "重播";

    pub fn render(self, replay: impl Interactive, cards: Vec<View>) -> View {
        let Self::Mobile { gap, .. } = self;
        let overlay = view()
            .absolute()
            .inset_0()
            .pointer_events(PointerEvents::BoxNone)
            .bg(rgb(0).opacity(0.68))
            .items_center()
            .justify_center();
        let panel = view().test_id("finished-panel");
        let replay = replay.test_id("playback-replay");
        if cards.is_empty() {
            return overlay.child(panel.child(replay));
        }
        let heading = text(Self::HEADING)
            .test_id("finished-heading")
            .number_of_lines(1)
            .text_size(px(14.))
            .text_color(rgb(0xffffff));
        overlay.child(
            panel
                .gap(px(gap))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(heading)
                        .child(replay),
                )
                .child(view().flex_row().gap(px(gap)).children(cards)),
        )
    }

    pub fn card(
        self,
        index: usize,
        title: impl IntoReactive<SharedString>,
        metadata: impl IntoReactive<SharedString>,
        cover: impl Interactive + Styled,
        input: Option<impl IntoElement + Styled>,
    ) -> View {
        let Self::Mobile {
            card_width, hover, ..
        } = self;
        let title = title.into_reactive();
        let card = view().test_id(&format!("finished-related-{index}"));
        let card = if input.is_some() {
            card.accessibility_elements_hidden(true)
        } else {
            card.role(AccessibilityRole::Button).label(title.clone())
        };
        let cover = cover.test_id(&format!("finished-cover-{index}")).w_full();
        let title = text(title)
            .test_id(&format!("finished-title-{index}"))
            .number_of_lines(2)
            .text_color(rgb(0xffffff))
            .text_size(px(13.));
        let metadata = text(metadata)
            .test_id(&format!("finished-meta-{index}"))
            .number_of_lines(1)
            .text_size(px(12.))
            .text_color(rgb(0xcccccc));
        card.w(px(card_width))
            .gap(px(3.))
            .hover(|v| v.bg(hover))
            .child(cover)
            .child(view().gap(px(3.)).child(title).child(metadata))
            .children(input.map(|layer| {
                layer
                    .absolute()
                    .top(px(-1.))
                    .left(px(-1.))
                    .right(px(-1.))
                    .bottom(px(-1.))
            }))
    }
}
