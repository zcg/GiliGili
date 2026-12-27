use std::sync::OnceLock;

use nsh_core::{
    ApproxTextEngine, Core, Measurement,
    element::{EngineContext, Environment, Root, watch_measure},
    prelude::*,
};

use crate::RelatedStyle;

#[derive(Clone, Copy, Debug)]
enum Layout {
    Sidebar,
    Tile,
}

struct Sample {
    layout: Layout,
    parts: [OnceLock<Measurement>; 3],
}

#[component]
fn RelatedFixture() -> impl IntoElement {
    let Some(sample) = engine_context::<Sample>() else {
        return view();
    };
    let part = |index: usize| {
        let target = element_ref();
        let sample = sample.clone();
        watch_measure(
            move || target.node(),
            move |measurement, _| {
                let _ = sample.parts[index].set(*measurement);
            },
        );
        target
    };
    let cover = view().h(px(54.)).flex_none().element_ref(&part(0));
    let title = text("标题").element_ref(&part(1));
    let subtitle = text("作者").element_ref(&part(2));
    let colors = [rgb(0), rgb(0x555555)];
    match sample.layout {
        Layout::Sidebar => RelatedStyle {
            scale: 1.,
            ink: colors[0],
            meta: colors[1],
            gap: 12.,
            inset: 4.,
            menu: 30.,
            owner_size: 12.,
        }
        .row_with_labels(cover.w(px(96.)), title, Some(subtitle), None::<View>),
        Layout::Tile => RelatedStyle::tile(cover.w_full(), title, subtitle, colors, 8., [15., 13.]),
    }
}

fn measure(layout: Layout) -> Result<std::sync::Arc<Sample>, &'static str> {
    let context = EngineContext::default().with(Sample {
        layout,
        parts: Default::default(),
    });
    let _entered = context.enter();
    let mut core = Core::new(
        ApproxTextEngine,
        Size {
            width: px(320.),
            height: px(240.),
        },
    );
    core.set_environment(Environment {
        pixel_ratio: 4.,
        ..Default::default()
    });
    core.mount_root(&Root::of::<RelatedFixture>());
    assert!(core.commit().is_some());
    let sample = context.get::<Sample>().ok_or("missing related sample")?;
    Ok(sample)
}

#[test]
fn related_cards_keep_the_cover_text_and_menu_in_their_respective_columns()
-> Result<(), &'static str> {
    for (layout, inset, gap, menu) in [(Layout::Tile, 6., 8., 0.), (Layout::Sidebar, 4., 12., 30.)]
    {
        let sample = measure(layout)?;
        let [cover, title, subtitle] = sample.parts.each_ref().map(OnceLock::get);
        let (Some(cover), Some(title), Some(subtitle)) = (cover, title, subtitle) else {
            return Err("missing related content");
        };
        assert_eq!(cover.page.x, px(inset), "{layout:?}");
        if matches!(layout, Layout::Tile) {
            assert_eq!(cover.frame.size.width, px(320. - 2. * inset));
            assert_eq!(title.page.x, cover.page.x);
            assert_eq!(
                title.page.y,
                cover.page.y + cover.frame.size.height + px(gap)
            );
        } else {
            assert_eq!(title.page.x, px(inset + 96. + gap));
        }
        assert_eq!(subtitle.page.x, title.page.x);
        assert_eq!(subtitle.frame.size.width, title.frame.size.width - px(menu));
    }
    Ok(())
}
