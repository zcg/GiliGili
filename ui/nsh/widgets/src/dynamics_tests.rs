use crate::{
    article as a, dynamics as d, messages as m,
    rich_text::Run,
    test_support::{has_text as shows, node},
};
use nsh_core::{
    ApproxTextEngine, Core, EventKind, EventPayload, MountItem, element::Root, prelude::*,
};

#[component]
fn Family() -> impl IntoElement {
    let result = signal(String::new());
    let send = move |s: &'static str| result.set(s.into());
    let original = d::Card {
        runs: vec![Run::Plain("正文".into()), Run::link("链接", "link")],
        pictures: (0..10)
            .map(|_| d::Photo {
                url: "cover".into(),
                size: None,
                action: "photo",
            })
            .collect(),
        media: vec![d::Media {
            kind: d::Kind::Video,
            title: "视频".into(),
            cover: Some("video".into()),
            summary: String::new(),
            meta: String::new(),
            views: None,
            danmaku: None,
            badge: None,
            action: Some("video"),
        }],
        open: Some("original"),
        ..Default::default()
    };
    let card = d::Card {
        original: Some(Box::new(original)),
        ..Default::default()
    };
    view()
        .w_full()
        .child(text(move || result.get()))
        .child(card.render("42", d::Layout::default(), send))
        .child(
            m::Conversation {
                name: "私信".into(),
                unread: 108,
                ..Default::default()
            }
            .render(),
        )
        .child(
            m::Bubble {
                outgoing: true,
                body: vec![Run::Plain("消息".into())],
                timestamp: Some("10:02".into()),
                ..Default::default()
            }
            .render(|| 300., 14., send),
        )
        .child(
            m::Notice {
                heading: "提及".into(),
                body: vec![Run::link("目标", "target")],
                quote: vec![Run::Plain("引用".into())],
                ..Default::default()
            }
            .render(14., 46., send),
        )
        .child(
            a::Header {
                title: "专栏".into(),
                author: Some(("作者".into(), None)),
                ..Default::default()
            }
            .render(
                false,
                move || send("author"),
                Some(d::tools(&[d::Tool::new("关注", "follow")], send)),
            ),
        )
        .children(
            [
                a::Kind::Heading,
                a::Kind::Quote,
                a::Kind::Code,
                a::Kind::Paragraph,
            ]
            .into_iter()
            .map(move |kind| {
                a::paragraph(
                    kind,
                    vec![a::Span::new(Run::Plain(format!("{kind:?}")))],
                    || 16.,
                    send,
                )
            }),
        )
}

#[test]
fn forwarded_media_links_bubbles_notices_and_author_actions() -> Result<(), String> {
    let mut core = Core::new(
        ApproxTextEngine,
        Size {
            width: px(380.),
            height: px(3100.),
        },
    );
    core.mount_root(&Root::of::<Family>());
    let batch = core.commit().ok_or("mount")?;
    for want in [
        "正文链接",
        "视频",
        "99+",
        "消息",
        "10:02",
        "提及",
        "引用",
        "Heading",
        "Quote",
        "Code",
        "Paragraph",
    ] {
        assert!(shows(&batch, want), "{want}");
    }
    assert!(node(&batch, "social-picture-42-original-9").is_none());
    for (id, want) in [
        ("social-original-42", "original"),
        ("social-media-42-original", "video"),
        ("social-picture-42-original-8", "photo"),
        ("article-author", "author"),
        ("关注", "follow"),
    ] {
        core.component_event(
            node(&batch, id).ok_or(id)?,
            EventKind::Press,
            &EventPayload::None,
        );
        assert!(shows(&core.commit().ok_or(id)?, want), "{id}");
    }
    Ok(())
}

#[component]
fn DmSystemAndComposer() -> impl IntoElement {
    let draft = signal(String::new());
    let busy = signal(false);
    let sent = signal(String::new());
    let send = move |s: &'static str| sent.set(s.into());
    view()
        .w_full()
        .child(text(move || sent.get()))
        .child(
            m::Bubble {
                outgoing: true,
                system: true,
                timestamp: Some("12-27 12:29".into()),
                body: vec![
                    Run::Plain("对方主动回复或关注你前，最多发送1条消息".into()),
                    Run::link("了解更多", "help"),
                ],
                ..Default::default()
            }
            .render(|| 360., 14., send),
        )
        .child(m::composer(draft, busy, move || send("submit")))
}

#[test]
fn dm_system_notice_centers_without_outgoing_bubble_and_composer_pads_vertically()
-> Result<(), String> {
    let mut core = Core::new(
        ApproxTextEngine,
        Size {
            width: px(360.),
            height: px(600.),
        },
    );
    core.mount_root(&Root::of::<DmSystemAndComposer>());
    let batch = core.commit().ok_or("mount")?;
    let notice = node(&batch, "chat-system-notice").ok_or("chat-system-notice")?;
    assert!(node(&batch, "chat-bubble-outgoing").is_none());
    assert!(node(&batch, "chat-bubble-incoming").is_none());
    assert!(shows(
        &batch,
        "对方主动回复或关注你前，最多发送1条消息了解更多"
    ));
    let notice_frame = batch
        .items
        .iter()
        .find_map(|item| match item {
            MountItem::Frame { id, frame } if *id == notice => Some(*frame),
            _ => None,
        })
        .ok_or("notice frame")?;
    assert!((notice_frame.size.width.0 - 360.).abs() <= 1.);
    let input = node(&batch, "message-input").ok_or("message-input")?;
    let input_frame = batch
        .items
        .iter()
        .find_map(|item| match item {
            MountItem::Frame { id, frame } if *id == input => Some(*frame),
            _ => None,
        })
        .ok_or("input frame")?;
    assert!(input_frame.size.height.0 >= 38.);
    let input_content = batch
        .items
        .iter()
        .find_map(|item| match item {
            MountItem::InputContent { id, content } if *id == input => Some(*content),
            _ => None,
        })
        .ok_or("message-input content bounds")?;
    let top_inset = input_content.origin.y.0;
    let bottom_inset =
        input_frame.size.height.0 - (input_content.origin.y.0 + input_content.size.height.0);
    assert!(
        top_inset >= 8.5 && bottom_inset >= 8.5 && (top_inset - bottom_inset).abs() <= 1.,
        "message-input should center text vertically (top={top_inset}, bottom={bottom_inset})"
    );
    Ok(())
}
