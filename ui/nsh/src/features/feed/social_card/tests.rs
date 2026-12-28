use super::*;
use app_core::{
    article::ArticleSource,
    dynamics::{DynamicId, Person},
    links::{VideoId, VideoLink},
};
use mobile_client::article::Source;
use nsh_core::platform::Os;
use nsh_engine::EngineConfig;
use nsh_testing::{Headless, windowed_root};
use std::num::NonZeroU64;

fn sample() -> PostPreview {
    PostPreview {
        source: Source::post(DynamicId(NonZeroU64::MIN)),
        author: Some(Person {
            id: NonZeroU64::MIN,
            name: "自然观察员".repeat(12),
            avatar: None,
        }),
        published: "昨天 19:30".into(),
        action: None,
        title: "雨后".into(),
        text: "春雨过后，山间的溪水涨了。".into(),
        spans: vec![],
        pictures: vec![],
        media: None,
        original: None,
        stats: Default::default(),
        commercial: false,
        folded: None,
        pinned: false,
        private: false,
        owned: false,
        topic: None,
        vote: None,
        reservation: None,
        post: None,
    }
}

fn media(label: &str, target: Target) -> PostMedia {
    PostMedia {
        label: label.into(),
        target: Some(target),
        cover: Some("https://i0.hdslb.com/fixture.jpg".into()),
        duration: None,
        views: None,
        danmaku: None,
    }
}

#[component]
fn Fixture() -> impl IntoElement {
    let ctx = crate::policy::reactive_context(
        crate::policy::DeviceKind::Handheld,
        signal(false),
        Some(320.),
    );
    let saved = signal(false);
    let selected = signal("");
    let activate = move |action| {
        selected.set(match action {
            Action::Open(Target::Creator(_)) => "作者空间",
            Action::Open(Target::Online(_)) => "视频播放",
            Action::Open(Target::Live(_)) => "进入直播",
            Action::Open(Target::Reading(s)) if s == sample().source => "原动态",
            Action::Open(Target::Reading(_)) => "专栏阅读",
            Action::Pictures(items, 2) if items.len() == 4 => "大图三",
            Action::Read => "动态阅读",
            Action::Menu => "动态菜单",
            _ => "未知目标",
        });
    };
    let mut video = sample();
    video.title = "溪流实录".into();
    video.media = Some(media(
        "溪流实录",
        Target::Online(VideoLink {
            id: VideoId::Av(NonZeroU64::MIN),
            part: None,
            start: None,
        }),
    ));
    let mut photos = sample();
    photos.pictures = (0..4)
        .map(|i| Picture {
            url: format!("https://i0.hdslb.com/fixture-{i}.jpg"),
            size: Some((640, 480)),
        })
        .collect();
    let mut repost = sample();
    repost.source = Source::post(DynamicId(NonZeroU64::new(2).unwrap()));
    repost.text = "转发给朋友".into();
    repost.original = Some(Box::new(photos));
    let mut article = sample();
    article.media = Some(media(
        "山间日记",
        Target::Reading(ArticleSource::Read(NonZeroU64::MIN).into()),
    ));
    let mut live = sample();
    live.media = Some(media("溪边直播", Target::Live(NonZeroU64::MIN)));
    let mut long = sample();
    long.text = "没有配图的长文。".repeat(48);
    view()
        .size_full()
        .flex_col()
        .child(text(move || selected.get()))
        .children(
            [video, repost, article, live, long]
                .iter()
                .enumerate()
                .map(move |(i, item)| {
                    view()
                        .w_full()
                        .p(px(16.))
                        .on_press(move || activate(Action::Read))
                        .child(post_view(
                            ctx,
                            &i.to_string(),
                            item,
                            activate,
                            move |id, video| {
                                assert_eq!(video, &VideoId::Av(NonZeroU64::MIN));
                                Some(d::watch_later_button(
                                    id,
                                    move || saved.get(),
                                    || false,
                                    move || {
                                        saved.update(|value| *value = !*value);
                                        selected.set(if saved.get_untracked() {
                                            "已加入"
                                        } else {
                                            "已移出"
                                        });
                                    },
                                ))
                            },
                        ))
                }),
        )
}

#[test]
fn narrow_feed_routes_each_tap_and_reserves_picture_space() -> Result<(), String> {
    let mut cfg = EngineConfig::new(windowed_root::<Fixture>());
    cfg.environment.os = Os::Android;
    cfg.viewport = Size {
        width: px(320.),
        height: px(2300.),
    };
    let mut ui = Headless::start(cfg).map_err(|e| e.to_string())?;
    ui.first_render()?;
    let height = |ui: &Headless| {
        ui.screen()
            .layout("id:social-body-4")
            .unwrap()
            .unwrap()
            .bounds
            .size
            .height
            .0
    };
    for id in ["1-original", "2", "3", "4"] {
        assert!(ui.screen().id(&format!("id:social-later-{id}")).is_err());
    }
    let button = "id:social-later-0";
    let bounds = ui.screen().layout(button)?.ok_or(button)?.bounds;
    let cover = ui
        .screen()
        .layout("id:social-cover-0")?
        .ok_or("cover")?
        .bounds;
    assert!((bounds.origin.y.0 - cover.origin.y.0).abs() < 1.);
    assert!(
        (bounds.origin.x.0 + bounds.size.width.0 - cover.origin.x.0 - cover.size.width.0).abs()
            < 1.
    );
    assert!(!ui.shows("更多"));
    ui.long_press("id:social-cover-0")?;
    assert!(ui.shows("动态菜单") && !ui.shows("视频播放"));
    for (state, title) in [(true, "已加入"), (false, "已移出")] {
        ui.press(button)?;
        assert!(ui.shows(title));
        assert_eq!(ui.screen().accessibility_state(button)?.selected, state);
    }
    let collapsed = height(&ui);
    ui.press("text:展开全文")?;
    assert!(height(&ui) > collapsed);
    ui.press("text:收起")?;
    assert_eq!(height(&ui), collapsed);
    assert_eq!(
        ui.screen()
            .texts()
            .iter()
            .filter(|s| **s == "溪流实录")
            .count(),
        1
    );
    for (id, expected) in [
        ("id:social-author-0", "作者空间"),
        ("id:social-body-0", "动态阅读"),
        ("id:social-cover-0", "视频播放"),
        ("id:social-body-1-original", "原动态"),
        ("id:social-picture-1-original-2", "大图三"),
        ("id:social-summary-2", "专栏阅读"),
        ("id:social-media-3", "进入直播"),
        ("id:social-body-4", "动态阅读"),
        ("text:溪流实录", "视频播放"),
    ] {
        let bounds = ui.screen().layout(id)?.ok_or(id)?.bounds;
        assert!(
            bounds.size.width.0 > 0. && bounds.origin.x.0 + bounds.size.width.0 <= 320.,
            "{id}: {bounds:?}"
        );
        ui.press(id)?;
        assert!(ui.shows(expected), "{id} should open {expected}");
    }
    let left = ui
        .screen()
        .layout("id:social-picture-1-original-0")?
        .ok_or("image")?
        .bounds;
    let right = ui
        .screen()
        .layout("id:social-picture-1-original-1")?
        .ok_or("image")?
        .bounds;
    assert!(left.size.width.0 > 100. && (left.size.width.0 - left.size.height.0).abs() < 1.);
    assert!(right.origin.x.0 >= left.origin.x.0 + left.size.width.0);
    Ok(())
}

#[component]
fn DesktopPost() -> impl IntoElement {
    let selected = signal("");
    let activate = move |action| {
        selected.set(match action {
            Action::Open(Target::Online(_)) => "打开视频",
            Action::Open(Target::Creator(_)) => "打开作者",
            _ => "阅读正文",
        })
    };
    let mut video = sample();
    video.title = "溪流实录".into();
    video.media = Some(media(
        "溪流实录",
        Target::Online(VideoLink {
            id: VideoId::Av(NonZeroU64::MIN),
            part: None,
            start: None,
        }),
    ));
    view()
        .size_full()
        .child(text(move || selected.get()))
        .child(
            view()
                .w_full()
                .on_press(move || activate(Action::Read))
                .child(large_post(
                    "0",
                    &video,
                    crate::policy::reactive_context(
                        crate::policy::DeviceKind::AndroidTv,
                        signal(false),
                        Some(540.),
                    ),
                    610.,
                    activate,
                )),
        )
}

#[test]
fn desktop_attachment_and_author_are_distinct_targets() -> Result<(), String> {
    let mut cfg = EngineConfig::new(windowed_root::<DesktopPost>());
    cfg.environment.os = Os::Android;
    cfg.viewport = Size {
        width: px(610.),
        height: px(640.),
    };
    let mut ui = Headless::start(cfg).map_err(|e| e.to_string())?;
    ui.first_render()?;
    for (id, title) in [
        ("id:social-media-0", "打开视频"),
        ("id:social-author-0", "打开作者"),
        ("id:social-body-0", "阅读正文"),
    ] {
        ui.press(id)?;
        assert!(ui.shows(title));
    }
    assert!(
        ui.screen()
            .layout("id:social-cover-0")?
            .unwrap()
            .bounds
            .size
            .width
            .0
            < 300.
    );
    Ok(())
}

#[component]
fn InteractiveDynamicCardFixture() -> impl IntoElement {
    let ctx = crate::policy::reactive_context(
        crate::policy::DeviceKind::Handheld,
        signal(false),
        Some(412.),
    );
    let selected = signal("none");
    let activate = move |action| {
        selected.set(match action {
            Action::Like => "liked",
            Action::Repost => "reposted",
            Action::Menu => "menu",
            Action::Vote(..) => "vote",
            Action::Reservation(..) => "reservation",
            _ => "other",
        });
    };
    let mut post = sample();
    post.pinned = true;
    post.vote = Some((NonZeroU64::new(11).unwrap(), Some("选择封面".into())));
    post.reservation = Some(app_core::dynamics::Reservation {
        id: NonZeroU64::new(22).unwrap(),
        title: "新品发布会".into(),
        time: Some("明晚 19:00".into()),
        participation: Some("520 人预约".into()),
        total: Some(520),
        control: app_core::dynamics::ReservationControl::Toggle(
            app_core::dynamics::ReservationToggle {
                status: 0,
                checked_status: 1,
                check_label: "已预约".into(),
                uncheck_label: "预约".into(),
            },
        ),
    });
    view()
        .size_full()
        .p(px(12.))
        .gap(px(8.))
        .child(text(move || selected.get()))
        .child(post_view(ctx, "0", &post, activate, |_, _| None))
        .child(inline_attachments("0", &post, false, activate))
}

#[test]
fn social_card_exposes_pinned_badge_vote_reservation_and_more_actions() -> Result<(), String> {
    let mut cfg = EngineConfig::new(windowed_root::<InteractiveDynamicCardFixture>());
    cfg.environment.os = Os::Android;
    cfg.viewport = Size {
        width: px(412.),
        height: px(900.),
    };
    let mut ui = Headless::start(cfg).map_err(|e| e.to_string())?;
    ui.first_render()?;
    assert!(ui.screen().texts().iter().any(|text| text.contains("置顶")));
    assert!(ui.shows("选择封面"));
    assert!(ui.shows("新品发布会"));
    ui.press("id:dynamic-vote-card-0")?;
    assert!(ui.shows("vote"));
    ui.press("id:dynamic-reservation-toggle-0")?;
    assert!(ui.shows("reservation"));
    assert!(!ui.shows("更多"));
    ui.long_press("id:social-author-0")?;
    assert!(ui.shows("menu"));
    Ok(())
}
