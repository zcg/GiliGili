use super::*;
use crate::kit::controls::{pill_button, sized_icon_button};

pub(super) const RECENT: usize = 5;

impl Search {
    pub(super) fn search_page(self, panel: View) -> View {
        let ctx = self.shell.ui_ctx;
        crate::kit::transition::page(ctx)
            .absolute()
            .inset_0()
            .bg(tokens::BG)
            .child(
                view()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .pt(move || px(ctx.get().overscan_padding().top))
                    .pb(move || px(ctx.get().overscan_padding().bottom.max(keyboard_height().0)))
                    .pl(move || px(ctx.get().overscan_padding().left))
                    .pr(move || px(ctx.get().overscan_padding().right))
                    .child(
                        panel
                            .test_id("search-panel")
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .max_w(px(840.))
                            .pt(px(6.))
                            .px(px(8.))
                            .gap(px(6.))
                            .overflow_hidden(),
                    ),
            )
            .child(when(self.recording_open, move || {
                settings::recording(self.shell, move || {
                    self.recording_open.set(false);
                    if self.shell.preferences.with_untracked(|p| p.remember()) {
                        self.read_history();
                    } else {
                        self.read.cancel();
                        self.history.set(vec![]);
                    }
                })
            }))
    }

    pub(super) fn overlay(self, panel: View) -> View {
        let ctx = self.shell.ui_ctx;
        let tablet = ctx.get_untracked().is_tablet();
        let gap = if tablet { 10. } else { 0. };
        let bottom = move || ctx.get().overscan_padding().bottom.max(keyboard_height().0);
        let height = move || {
            let p = ctx.get();
            let room = (p.viewport.height.0 - p.overscan_padding().top - bottom() - gap).max(0.);
            px(room.min(156.))
        };
        ui_nsh_widgets::sheet::modal_backdrop(rgb(tokens::player::SCRIM).opacity(0.42), move || {
            self.shell.note_touch_input();
            self.back();
        })
        .items_center()
        .when(!tablet, |v| v.justify_end())
        .pt(move || px(ctx.get().overscan_padding().top + gap))
        .pb(move || px(bottom()))
        .pl(move || px(ctx.get().overscan_padding().left + gap))
        .pr(move || px(ctx.get().overscan_padding().right + gap))
        .child(
            panel
                .test_id("search-panel")
                .w_full()
                .h(height)
                .when(tablet, |v| {
                    v.max_w(px(548.)).rounded(px(tokens::radius::LG))
                })
                .when(!tablet, |v| v.rounded_t(px(tokens::radius::SHEET)))
                .pt(px(10.))
                .px(px(8.))
                .gap(px(6.))
                .bg(tokens::POPOVER)
                .overflow_hidden()
                .on_press(|| {}),
        )
    }

    pub(super) fn paste_query(self) {
        let previous = self.term.get_untracked();
        self.paste.start(async move {
            let text = nsh_core::element::clipboard_text().await;
            if self.pending.get_untracked()
                || self.term.get_untracked() != previous
                || lifecycle() == Lifecycle::Background
            {
                return;
            }
            let term = text.trim();
            if term.is_empty() {
                self.error.set("未读取到剪贴板文字".into());
            } else if term.chars().count() > 2048 {
                self.error.set("剪贴板文字超过 2048 字".into());
            } else {
                self.edit(term);
                self.input.focus();
            }
        });
    }

    pub(super) fn directory(self) -> View {
        let ctx = self.shell.ui_ctx;
        let tools = view()
            .flex_row()
            .items_center()
            .flex_wrap()
            .gap(px(5.))
            .child(self.visible(Tab::Suggestions).then(|| {
                pill_button(
                    ctx,
                    None,
                    "在线联想",
                    move || self.active(Item::Switch(Tab::Suggestions)),
                    move || self.words.tab.get() == Tab::Suggestions,
                    move || self.change_tab(Tab::Suggestions, true),
                )
                .test_id(Tab::Suggestions.id())
            }))
            .child(
                pill_button(
                    ctx,
                    None,
                    "话题",
                    move || self.active(Item::Topics),
                    || false,
                    move || self.activate(Item::Topics),
                )
                .test_id("search-topics"),
            )
            .child(view().flex_1())
            .child(self.shell.clipboard.then(|| {
                sized_icon_button(
                    ctx,
                    COPY,
                    "粘贴剪贴板文字",
                    36.,
                    move || self.active(Item::Paste),
                    || false,
                    move || self.activate(Item::Paste),
                )
                .test_id("search-paste")
            }))
            .child(
                (self.visible(Tab::Hot) || self.visible(Tab::Discovery)).then(|| {
                    sized_icon_button(
                        ctx,
                        REFRESH,
                        "刷新搜索推荐",
                        36.,
                        move || self.active(Item::Refresh),
                        || false,
                        move || self.activate(Item::Refresh),
                    )
                    .test_id("search-refresh")
                }),
            )
            .child(ctx.get_untracked().is_tablet().then(|| {
                dynamic(move || {
                    let hidden = !self.shell.preferences.with(|p| p.remember());
                    sized_icon_button(
                        ctx,
                        if hidden { HIDDEN } else { EYE },
                        "本机观看和搜索记录",
                        36.,
                        move || self.active(Item::Recording),
                        move || hidden,
                        move || self.activate(Item::Recording),
                    )
                    .test_id("search-recording")
                })
            }));
        view().flex_1().min_h_0().child(
            scroll()
                .test_id("search-directory")
                .flex_1()
                .keyboard_taps(KeyboardTaps::Handled)
                .on_scroll_drag_start(move |_: &Point<Points>| self.shell.note_touch_input())
                .child(
                    view()
                        .w_full()
                        .px(px(6.))
                        .pb(px(12.))
                        .gap(px(6.))
                        .child(tools)
                        .child(when(
                            move || self.words.tab.get() == Tab::Suggestions,
                            move || self.group(Tab::Suggestions),
                        ))
                        .child(when(
                            move || !self.history.with(Vec::is_empty),
                            move || self.group(Tab::History),
                        ))
                        .children(
                            [Tab::Hot, Tab::Discovery]
                                .into_iter()
                                .filter(|tab| self.visible(*tab))
                                .map(|tab| self.group(tab)),
                        ),
                ),
        )
    }

    pub(super) fn panel_step(self, focus: Item, key: &str) -> Item {
        let current = self.words.tab.get_untracked();
        let mut stops = vec![
            (current, Item::Back),
            (current, Item::Field),
            (current, Item::Submit),
        ];
        if self.visible(Tab::Suggestions) {
            stops.push((current, Item::Switch(Tab::Suggestions)));
        }
        stops.push((current, Item::Topics));
        if self.shell.clipboard {
            stops.push((current, Item::Paste));
        }
        if self.visible(Tab::Hot) || self.visible(Tab::Discovery) {
            stops.push((current, Item::Refresh));
        }
        if self.shell.policy_untracked().is_tablet() {
            stops.push((current, Item::Recording));
        }
        for tab in [Tab::Suggestions, Tab::History, Tab::Hot, Tab::Discovery] {
            if !self.visible(tab) || (tab == Tab::Suggestions && current != tab) {
                continue;
            }
            let mut n = self.rows(tab).with_untracked(Vec::len);
            if tab == Tab::History {
                if n == 0 {
                    continue;
                }
                if n > RECENT {
                    stops.push((current, Item::Expand));
                }
                if !self.expanded.get_untracked() {
                    n = n.min(RECENT);
                }
                stops.push((current, Item::Clear));
            }
            for i in 0..n {
                stops.push((tab, Item::Row(i)));
                if tab == Tab::History {
                    stops.push((tab, Item::Delete(i)));
                }
            }
        }
        let index = stops
            .iter()
            .position(|&s| s == (current, focus))
            .unwrap_or(1);
        let next = match key {
            "tab" | "right" => (index + 1) % stops.len(),
            "shiftTab" | "left" => (index + stops.len() - 1) % stops.len(),
            "down" => stops
                .iter()
                .enumerate()
                .skip(index + 1)
                .find(|(_, (_, item))| matches!(item, Item::Row(_)))
                .map_or(index, |(i, _)| i),
            "up" => stops[..index]
                .iter()
                .rposition(|(_, item)| matches!(item, Item::Row(_)))
                .unwrap_or(1),
            _ => return focus,
        };
        let (tab, item) = stops[next];
        if tab != current {
            self.words.tab.set(tab);
            self.words.request.cancel();
            self.words.loading.set(false);
        }
        item
    }
}
