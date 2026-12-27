use super::*;
use crate::kit::focus::{focus_chrome, shows_focus};

impl Browser {
    fn phone_tab(
        self,
        id: &str,
        title: &'static str,
        focus: Focus,
        selected: impl Fn() -> bool + Copy + 'static,
        press: impl Fn() + 'static,
    ) -> View {
        crate::kit::tabs::fixed_tab(
            self.shell,
            title,
            selected,
            move || self.focused(focus),
            press,
        )
        .test_id(id)
    }

    pub(super) fn phone_tabs(self, social: bool) -> View {
        let row = view().flex_1().min_w_0().h_full().flex_row().items_center();
        if social {
            row.child(
                scroll()
                    .horizontal()
                    .scrollbar(false)
                    .flex_1()
                    .h_full()
                    .child(
                        view().h_full().flex_row().children(
                            ["全部", "投稿", "图文", "转发", "番剧"]
                                .into_iter()
                                .enumerate()
                                .map(move |(i, title)| {
                                    self.phone_tab(
                                        &format!("social-tab-{i}"),
                                        title,
                                        Focus::Filter(i),
                                        move || self.route.with(social::phone_index) == Some(i),
                                        move || social::activate(self, i),
                                    )
                                    .min_w(px(52.))
                                }),
                        ),
                    ),
            )
        } else {
            row.children(PHONE_TABS.into_iter().map(move |tab| {
                let id = match tab {
                    Tab::Live => "home-tab-live".into(),
                    Tab::Feed(home) => format!("home-tab-{}", home as usize),
                };
                let tool = navigation::tool(tab);
                self.phone_tab(
                    &id,
                    tab.label(),
                    Focus::Tool(tool),
                    move || self.route.with(Tab::of).map(Tab::primary) == Some(tab),
                    move || self.select_tool(tool),
                )
            }))
        }
    }

    pub(super) fn popular_entries(self) -> View {
        let ctx = self.shell.ui_ctx;
        ui_nsh_widgets::browse::popular(
            ctx,
            CHARTS.map(|h| h.label()),
            |_| false,
            move |i| {
                self.shell.note_touch_input();
                self.open_grid(Browse::Home(CHARTS[i]), None);
            },
        )
    }

    pub(super) fn chart_header(self) -> View {
        let ctx = self.shell.ui_ctx;
        let back = crate::kit::controls::icon_button(
            ctx,
            BACK,
            "返回",
            move || self.focused(Focus::Tool(BACK_TOOL)),
            || false,
            move || {
                self.shell.note_touch_input();
                self.back();
            },
        )
        .test_id("chart-back");
        let title = dynamic(move || {
            let route = self.route.get();
            let title = match &route {
                Browse::Channel(Channel::Rank(category)) => {
                    format!("排行榜 · {}", category.label())
                }
                Browse::Channel(Channel::Weekly(issue)) => {
                    format!("每周必看 · 第{}期", issue.number)
                }
                Browse::Home(Home::Weekly) => "每周必看 · 最新一期".into(),
                Browse::Home(Home::Ranking) => "排行榜 · 全站".into(),
                _ => Home::Classics.label().to_owned(),
            };
            let row = view()
                .test_id("chart-title")
                .flex_row()
                .flex_shrink(1.)
                .min_w_0()
                .h(px(34.))
                .px(px(8.))
                .items_center()
                .gap(px(4.))
                .child(
                    text(title.clone())
                        .flex_shrink(1.)
                        .min_w_0()
                        .text_size(move || {
                            px(if ctx.get().safe_width() < 350. {
                                14.
                            } else {
                                16.
                            })
                        })
                        .text_color(tokens::INK)
                        .font_weight(FontWeight::MEDIUM)
                        .number_of_lines(1),
                );
            let inner = if channels::controls(&route).is_none() {
                row
            } else {
                let focused = move || self.focused(Focus::Filter(0));
                focus_chrome(
                    row.role(AccessibilityRole::Button)
                        .label(title)
                        .accessibility_state(move || selection(shows_focus(ctx.get(), focused())))
                        .on_press(move || {
                            self.shell.note_touch_input();
                            channels::open(self);
                        })
                        .child(icon(CHEVRON_DOWN, 15., || tokens::MUTED.rgba())),
                    ctx,
                    focused,
                    || false,
                    tokens::radius::SM,
                )
            };
            view()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex_row()
                .items_center()
                .child(inner)
        });
        view()
            .w_full()
            .flex_none()
            .bg(tokens::CHROME)
            .pt(move || px(ctx.get().overscan_padding().top))
            .pl(move || px(ctx.get().overscan_padding().left))
            .pr(move || px(ctx.get().overscan_padding().right + 4.))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .h(px(48.))
                    .child(back)
                    .child(title)
                    .child(when(
                        move || !self.route.with(Browse::portrait),
                        move || playlist::button(self, 1),
                    )),
            )
            .child(dynamic(move || {
                self.revision.get();
                let count = self.count.get();
                let subtitle = match self.route.get() {
                    Browse::Home(Home::Weekly) => self.rows.with(|rows| {
                        rows.issue
                            .as_ref()
                            .map(|issue| weekly_caption(issue, Some(count)))
                    }),
                    Browse::Channel(Channel::Weekly(issue)) => Some(weekly_caption(
                        &issue,
                        (count > 0 || self.load.with(|l| !l.is_loading() && l.error().is_none()))
                            .then_some(count),
                    )),
                    _ => None,
                };
                subtitle.map(|title| {
                    view()
                        .test_id("weekly-caption")
                        .h(px(28.))
                        .justify_center()
                        .px(px(12.))
                        .child(
                            text(title)
                                .text_size(px(12.))
                                .text_color(WEEKLY_CAPTION_TONE)
                                .number_of_lines(1),
                        )
                })
            }))
    }
}

const WEEKLY_CAPTION_TONE: tokens::Tone = tokens::MUTED;

fn weekly_caption(issue: &app_core::feed::WeeklyIssue, count: Option<usize>) -> String {
    let mut parts = vec![format!("第{}期", issue.number)];
    if let Some(dates) = issue.dates {
        parts.push(format!(
            "{} - {}",
            dates.start.format("%m.%d"),
            dates.end.format("%m.%d")
        ));
    }
    if let Some(n) = count {
        parts.push(format!("共{n}个视频"));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::{WEEKLY_CAPTION_TONE, tokens, weekly_caption};
    use app_core::feed::{WeeklyIssue, WeeklyIssueDates};

    #[test]
    fn captions_keep_zero_counts_distinct_from_missing_counts_and_dates() {
        let mut issue = WeeklyIssue {
            number: 35,
            name: String::new(),
            subject: String::new(),
            dates: None,
        };
        assert_eq!(weekly_caption(&issue, None), "第35期");
        assert_eq!(weekly_caption(&issue, Some(0)), "第35期 · 共0个视频");
        issue.dates = Some(WeeklyIssueDates {
            start: "2025-12-29".parse().unwrap(),
            end: "2026-01-04".parse().unwrap(),
        });
        assert_eq!(
            weekly_caption(&issue, Some(7)),
            "第35期 · 12.29 - 01.04 · 共7个视频"
        );
    }

    #[test]
    fn weekly_caption_uses_muted_theme_token() {
        assert_eq!(WEEKLY_CAPTION_TONE, tokens::MUTED);
    }
}
