use crate::{
    UserCard, VideoCard,
    controls::{self, ButtonVariant},
    sheet,
    status::Notice,
    tabs::{ScrollableTabs, TabItem},
    tokens::*,
};
use nsh_core::prelude::*;
use std::num::NonZeroU64;

#[path = "live_chat.rs"]
mod chat;
#[path = "emote_picker.rs"]
mod emote_picker;
pub use chat::*;

pub fn sidebar(width: f32, landscape: bool) -> Option<f32> {
    (landscape && width >= 820.).then(|| (width * 0.31).clamp(292., 480.))
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Follow {
    #[default]
    Hidden,
    Available {
        following: bool,
        busy: bool,
    },
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct Header {
    pub title: String,
    pub name: String,
    pub avatar: Option<String>,
    pub space: Option<NonZeroU64>,
    pub status: String,
    pub area: String,
    pub follow: Follow,
    pub audio_only: Option<bool>,
    pub share: bool,
    pub details_open: bool,
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct RoomInfo {
    pub room: Option<NonZeroU64>,
    pub description: String,
    pub notice: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Action {
    Follow,
    AudioOnly,
    Share,
    ToggleDetails,
    Space(NonZeroU64),
    CopyLink,
    CopyRoom,
    Browser,
    Related(bool),
    Open(NonZeroU64),
    CopyRelated(NonZeroU64, bool),
    ToggleEmotes,
    Close,
    Retry,
    Send(String),
    SendEmote(String),
    Message(u64),
    Feedback(String),
}

type Style = Memo<ControlStyle>;

fn button(
    style: Style,
    label: impl IntoReactive<SharedString>,
    action: Action,
    send: impl Fn(Action) + Copy + 'static,
) -> View {
    controls::button(
        style,
        None,
        label,
        ButtonVariant::Ghost,
        || false,
        || false,
        || true,
        move || send(action.clone()),
    )
    .px(|| px(6.))
}

fn line() -> View {
    view().flex_row().items_center().gap(px(4.)).min_w_0()
}
fn caption(s: impl IntoReactive<SharedString>) -> Text {
    text(s)
        .text_color(MUTED)
        .text_size(px(12.))
        .number_of_lines(1)
}

pub fn anchor_bar(style: Style, h: Header, send: impl Fn(Action) + Copy + 'static) -> View {
    let follow = match h.follow {
        Follow::Hidden => None,
        Follow::Available { following, busy } => Some(
            UserCard::follow_button(
                style,
                move || following,
                move || busy,
                || true,
                move || send(Action::Follow),
            )
            .test_id("live-follow"),
        ),
    };
    let open = h.details_open;
    let title = view()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .role(AccessibilityRole::Button)
        .label(if open { "收起详情" } else { "展开详情" })
        .test_id("live-details-toggle")
        .on_press(move || send(Action::ToggleDetails))
        .child(
            text(h.title)
                .flex_1()
                .min_w_0()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(INK)
                .when(!open, |t| t.number_of_lines(1)),
        )
        .child(
            view()
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(2.))
                .child(caption(if open { "收起" } else { "详情" }))
                .child(icons::icon(
                    if open {
                        icons::CHEVRON_UP
                    } else {
                        icons::CHEVRON_DOWN
                    },
                    13.,
                    || MUTED.rgba(),
                )),
        );
    let byline = UserCard::new(34., 14., 12.)
        .identity(
            UserCard::avatar(h.avatar, 34.),
            h.name,
            Some(caption(h.area)),
            None,
            (!h.status.is_empty()).then(|| UserCard::badge(h.status, ACCENT)),
        )
        .flex_1()
        .when_some(h.space, |v, id| v.on_press(move || send(Action::Space(id))));
    let mut identity = line().child(byline).child(follow);
    if let Some(active) = h.audio_only {
        identity = identity.child(
            controls::sized_icon_button(
                style,
                icons::HEADSET,
                if active {
                    "恢复画面"
                } else {
                    "仅听直播"
                },
                34.,
                || false,
                move || active,
                move || send(Action::AudioOnly),
            )
            .test_id("live-listen"),
        );
    }
    if h.share {
        identity = identity.child(
            controls::sized_icon_button(
                style,
                icons::SHARE,
                "分享",
                34.,
                || false,
                || false,
                move || send(Action::Share),
            )
            .test_id("live-share"),
        );
    }
    view()
        .w_full()
        .flex_none()
        .gap(px(5.))
        .px(px(10.))
        .pt(px(8.))
        .pb(px(6.))
        .child(identity)
        .child(title)
}

pub fn details_drawer(
    style: Style,
    info: RoomInfo,
    related: Option<Related>,
    send: impl Fn(Action) + Copy + 'static,
) -> View {
    view()
        .test_id("live-details-drawer")
        .w_full()
        .flex_none()
        .child(
            scroll().w_full().max_h(px(300.)).child(
                view()
                    .w_full()
                    .flex_none()
                    .gap(px(10.))
                    .pb(px(10.))
                    .child(room_info(style, info, send))
                    .child(related.map(|m| related_strip(style, m, send))),
            ),
        )
}

fn room_info(style: Style, info: RoomInfo, send: impl Fn(Action) + Copy + 'static) -> View {
    let notice = info.notice.filter(|s| !s.trim().is_empty()).map(|s| {
        view().gap(px(3.)).child(caption("直播公告")).child(
            text(s)
                .text_color(INK)
                .text_size(px(13.))
                .line_height(px(19.)),
        )
    });
    let bio = (!info.description.trim().is_empty()).then(|| {
        view().gap(px(3.)).child(caption("主播简介")).child(
            text(info.description)
                .text_color(INK)
                .text_size(px(13.))
                .line_height(px(19.)),
        )
    });
    let room = info.room.map(|id| {
        controls::button(
            style,
            Some(icons::COPY),
            format!("房间 {id}"),
            ButtonVariant::Subtle,
            || false,
            || false,
            || true,
            move || send(Action::CopyRoom),
        )
        .h(|| px(28.))
        .px(|| px(6.))
        .gap(px(4.))
    });
    view().w_full().flex_none().px(px(10.)).child(
        view()
            .w_full()
            .rounded(px(radius::MD))
            .border_1()
            .border_color(hairline)
            .bg(BG)
            .p(px(10.))
            .gap(px(8.))
            .child(notice)
            .child(bio)
            .child(room.map(|btn| line().child(btn))),
    )
}

#[derive(Clone, PartialEq, Eq)]
pub struct RoomCard {
    pub id: NonZeroU64,
    pub title: String,
    pub cover: Option<String>,
    pub streamer: String,
    pub online: Option<String>,
}
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Related {
    pub nearby: String,
    pub following: bool,
    pub status: Option<String>,
    pub retry: bool,
    pub cards: Vec<RoomCard>,
}

fn related_strip(style: Style, model: Related, send: impl Fn(Action) + Copy + 'static) -> View {
    let following = model.following;
    let nearby = stored(model.nearby);
    let tabs = ScrollableTabs::new().view(
        style,
        move || vec![TabItem::new(nearby.get()), TabItem::new("关注在播")],
        move || usize::from(following),
        || None,
        move |i| send(Action::Related(i == 1)),
    );
    let mut body = view()
        .w_full()
        .flex_none()
        .gap(px(6.))
        .child(line().child(tabs));
    if let Some(status) = model.status {
        body = body.child(
            line()
                .px(px(10.))
                .child(Notice::Empty.inline(style, status))
                .child(
                    model
                        .retry
                        .then(|| button(style, "重试", Action::Related(following), send)),
                ),
        );
    }
    if !model.cards.is_empty() {
        body = body.child(
            line()
                .items_start()
                .flex_none()
                .gap(px(8.))
                .px(px(10.))
                .pb(px(12.))
                .children(model.cards.into_iter().map(|card| {
                    let cover = stored(card.cover);
                    let id = card.id;
                    let art = view()
                        .w_full()
                        .overflow_hidden()
                        .rounded(px(6.))
                        .child(view().w_full().aspect_ratio(16. / 9.))
                        .child(VideoCard::image(
                            move || cover.get(),
                            || view().size_full().bg(CHROME),
                        ))
                        .child(card.online.map(|s| {
                            VideoCard::duration(s, || 1., rgb(0).opacity(0.64), rgb(0xffffff))
                        }));
                    let tile = VideoCard::content(
                        card.title.clone(),
                        art.flex_none(),
                        view()
                            .flex_none()
                            .pt(px(4.))
                            .gap(px(3.))
                            .child(
                                text(card.title)
                                    .number_of_lines(2)
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(INK),
                            )
                            .child(
                                caption(card.streamer)
                                    .text_size(px(12.))
                                    .line_height(px(16.)),
                            ),
                    );
                    let options = signal(false);
                    let anchor = element_ref();
                    let choose = move |action| {
                        options.set(false);
                        send(action)
                    };
                    let menu = when(options, move || {
                        let body = view()
                            .p(px(5.))
                            .gap(px(3.))
                            .child(button(style, "进入直播间", Action::Open(id), choose))
                            .child(button(
                                style,
                                "复制直播间链接",
                                Action::CopyRelated(id, false),
                                choose,
                            ))
                            .child(button(
                                style,
                                "复制房间号",
                                Action::CopyRelated(id, true),
                                choose,
                            ));
                        sheet::anchored_popover(
                            anchor,
                            body,
                            || px(6.),
                            signal(None),
                            |_| {},
                            move || options.set(false),
                        )
                    });
                    VideoCard::interactive(
                        tile,
                        || false,
                        transparent,
                        move || send(Action::Open(id)),
                        move || options.set(true),
                    )
                    .element_ref(&anchor)
                    .child(menu)
                    .flex_1()
                })),
        );
    }
    body
}
