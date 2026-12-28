use super::*;
use crate::kit::{
    controls::switch_row,
    sheet::{Popover, percent_slider},
};

#[derive(Clone, Copy)]
pub(super) struct Triggers {
    anchors: [ElementRef; 6],
    pub(super) more: ElementRef,
    pub(super) hover: Stored<Option<Tool>>,
    pub(super) parent: Stored<usize>,
    pub(super) feedback: Signal<&'static str>,
    pub(super) saving: Signal<bool>,
    pub(super) save: Task,
    leave: Task,
}

impl Triggers {
    pub(super) fn new() -> Self {
        Self {
            anchors: std::array::from_fn(|_| element_ref()),
            more: element_ref(),
            hover: stored(None),
            parent: stored(0),
            feedback: signal(""),
            saving: signal(false),
            save: Task::new(),
            leave: Task::new(),
        }
    }

    fn anchor(self, tool: Tool) -> ElementRef {
        self.anchors[match tool {
            Tool::More => return self.more,
            Tool::Video => 0,
            Tool::Rate => 1,
            Tool::Subtitles => 2,
            Tool::Sound => 3,
            Tool::Danmaku => 4,
            Tool::DanmakuSettings => 5,
            _ => unreachable!(),
        }]
    }

    pub(super) fn pin(self) {
        self.leave.cancel();
        self.hover.replace(None);
    }
}

impl Player {
    pub(super) fn use_popover(self) -> bool {
        (self.shell.tv || !self.is_fullscreen()) && self.can_anchor()
    }

    fn can_anchor(self) -> bool {
        self.shell.family == UiFamily::LargeScreen
            && self.width.get() >= COMPACT_WIDTH
            && (!self.shell.tv || self.is_fullscreen())
    }

    pub(super) fn popover_tool(self, menu: Menu) -> Option<Tool> {
        if !self.shell.tv && self.use_popover() && self.menu_parent_untracked().is_some() {
            return Some(Tool::More);
        }
        let tool = self.menu_tool(menu)?;
        let anchor =
            if self.shell.tv && matches!(menu, Menu::Speed | Menu::Sound | Menu::AudioDelay) {
                self.can_anchor()
            } else {
                self.use_popover()
            };
        (anchor && self.toolbar().visible(tool)).then_some(tool)
    }

    pub(super) fn menu_tool(self, menu: Menu) -> Option<Tool> {
        let tool = match menu {
            Menu::Video
            | Menu::Audio
            | Menu::VideoRoutes
            | Menu::AudioRoutes
            | Menu::Translation => Tool::Video,
            Menu::Speed => Tool::Rate,
            Menu::Caption(_) => Tool::Subtitles,
            Menu::Sound => Tool::Sound,
            Menu::AudioDelay => Tool::More,
            Menu::Comments(_)
                if self.toolbar().visible(Tool::DanmakuSettings)
                    || self.centered_danmaku_compose() =>
            {
                Tool::DanmakuSettings
            }
            Menu::Comments(_) => Tool::Danmaku,
            _ => return None,
        };
        Some(tool)
    }

    pub(super) fn menu_trigger(self, target: View, tool: Tool, menu: Menu) -> View {
        if self.shell.family != UiFamily::LargeScreen {
            return target;
        }
        target
            .element_ref(&self.triggers.anchor(tool))
            .on_mouse_enter(move |_: &MouseEvent| {
                if self.shell.tv
                    || self.popover_tool(menu) != Some(tool)
                    || self.shell.in_pip.get_untracked()
                {
                    return;
                }
                self.triggers.leave.cancel();
                if let Some(active) = self.active_menu_untracked() {
                    if self.popover_tool(active) == Some(tool)
                        || self.triggers.hover.get().is_none()
                    {
                        return;
                    }
                } else if self.selecting() {
                    return;
                }
                self.triggers.hover.replace(Some(tool));
                if tool == Tool::Subtitles {
                    self.subtitle_menu();
                } else {
                    self.show_menu(menu);
                }
                if self.active_menu_untracked().is_none() {
                    self.triggers.pin();
                }
            })
            .on_mouse_leave(move |_: &MouseEvent| self.hover_menu(tool, false))
    }

    fn hover_menu(self, tool: Tool, inside: bool) {
        if self.triggers.hover.get() != Some(tool) {
            return;
        }
        self.triggers.leave.cancel();
        if !inside {
            self.triggers.leave.start(async move {
                timer(Duration::from_millis(260)).await;
                if self.triggers.hover.get() == Some(tool)
                    && self
                        .active_menu_untracked()
                        .and_then(|m| self.popover_tool(m))
                        == Some(tool)
                {
                    self.triggers.hover.replace(None);
                    self.set_surface(PlayerSurface::None);
                    self.reveal();
                }
            });
        }
    }

    pub(super) fn option_rows(self, menu: Menu) -> usize {
        match menu {
            Menu::Sound if self.shell.tv => 2,
            Menu::AudioDelay => {
                if self.shell.tv {
                    3
                } else {
                    4
                }
            }
            Menu::Sound => 1 + usize::from(self.light_available()),
            Menu::Comments(None) if !self.shell.tv => {
                9 + usize::from(!self.danmaku.get_untracked().enabled())
            }
            Menu::Speed if !self.shell.tv => self.menu_labels.with(|v| v.len().div_ceil(4).max(1)),
            _ => self.menu_labels.with(|v| v.len()),
        }
    }

    pub(super) fn option_popover(
        self,
        menu: Menu,
        title: &'static str,
        tool: Tool,
        body: impl IntoElement + 'static,
    ) -> View {
        let sound = menu == Menu::Sound;
        let tv = self.shell.tv;
        let width = match menu {
            Menu::Speed if tv => 194.,
            Menu::Sound if tv => 300.,
            Menu::AudioDelay if tv => 380.,
            Menu::AudioDelay => 300.,
            _ if tv => 352.,
            Menu::Comments(_) => 332.,
            _ if tool == Tool::More => 276.,
            Menu::Speed => 272.,
            Menu::Sound => 256.,
            Menu::Video
            | Menu::Audio
            | Menu::VideoRoutes
            | Menu::AudioRoutes
            | Menu::Translation => 252.,
            _ => 264.,
        };
        let rows = self.option_rows(menu);
        let back = self.parent_title(menu).is_some();
        let title = if tv {
            title
        } else {
            self.parent_title(menu).unwrap_or(title)
        };
        let body = if tv && sound {
            self.volume_controls().into_element()
        } else if menu == Menu::AudioDelay {
            self.audio_delay_controls().into_element()
        } else {
            body.into_element()
        };
        Popover {
            id: "player-options",
            anchor: self.triggers.anchor(tool),
            title: title.into(),
            back,
            width,
            rows: rows + 1,
        }
        .view_with_row_height(
            self.shell.ui_ctx,
            (!tv).then_some(if matches!(menu, Menu::Sound | Menu::Comments(None)) {
                36.5
            } else {
                36.
            }),
            body,
            move |inside| self.hover_menu(tool, inside),
            move || self.menu_back(menu),
        )
    }

    pub(super) fn rate_index(self) -> usize {
        let rate = (self.speed.get() * 100.).round() as u16;
        self.rates.with(|rates| {
            rates
                .iter()
                .enumerate()
                .min_by_key(|(_, r)| r.abs_diff(rate))
                .map_or(0, |(i, _)| i)
        })
    }

    fn can_reset_light(self) -> bool {
        self.levels.light.get_untracked().is_some() && !self.audio_only() && !self.shell.tv
    }

    pub(super) fn volume_row(self) -> usize {
        1 + usize::from(self.can_reset_light())
    }

    fn volume_controls(self) -> View {
        let ctx = self.shell.ui_ctx;
        view()
            .px(px(4.))
            .child(
                switch_row(
                    ctx,
                    None,
                    "静音",
                    None,
                    move || self.item.get() == 0,
                    move || self.silent(),
                    || true,
                    move || {
                        self.shell.note_touch_input();
                        self.toggle_mute();
                    },
                )
                .test_id("player-choice-0"),
            )
            .child(
                percent_slider(
                    ctx,
                    "播放器音量",
                    move || self.levels.volume.get().level,
                    move || self.item.get() == self.volume_row(),
                    move |v| {
                        self.shell.note_touch_input();
                        self.set_level(v);
                    },
                )
                .test_id("player-volume"),
            )
    }

    pub(super) fn volume_key(self, key: &str) {
        let at = self.item.get_untracked();
        match key {
            "up" | "shiftTab" => self.item.set(at.saturating_sub(1)),
            "pageUp" => self.item.set(0),
            "down" | "tab" | "pageDown" => self.item.set((at + 1).min(self.volume_row())),
            "left" | "right" if at == self.volume_row() => {
                let level = self.levels.volume.get_untracked().level;
                self.set_level(if key == "left" {
                    level.saturating_sub(5)
                } else {
                    (level + 5).min(100)
                });
            }
            "ok" if at == 0 => self.toggle_mute(),
            "ok" if at == 1 && self.can_reset_light() => self.choose(Menu::Sound, 1),
            "back" | "menu" | "ok" | "left" => self.menu_back(Menu::Sound),
            _ => {}
        }
    }

    pub(super) fn set_audio_delay(self, ms: i32) {
        let next = media_core::playback::normalize_audio_delay_ms(ms);
        if self.shell.preferences.with_untracked(|p| p.audio_delay_ms) == next {
            return;
        }
        self.shell.preferences.update(|p| p.audio_delay_ms = next);
        self.audio_delay_dirty.replace(Some(next));
        let client = self.shell.client.get();
        self.audio_delay_save.start(async move {
            timer(Duration::from_millis(250)).await;
            if self.audio_delay_dirty.get() == Some(next) {
                self.audio_delay_dirty.replace(None);
                let _ = client.set_audio_delay_ms(next).await;
            }
        });
    }

    pub(super) fn step_audio_delay(self, delta: i32) {
        let current = self.shell.preferences.with_untracked(|p| p.audio_delay_ms);
        self.set_audio_delay(current.saturating_add(delta));
    }

    pub(super) fn flush_audio_delay(self) {
        self.audio_delay_save.cancel();
        if let Some(ms) = self.audio_delay_dirty.replace(None) {
            let client = self.shell.client.get();
            self.shell.owner.run(|| {
                spawn(async move {
                    let _ = client.set_audio_delay_ms(ms).await;
                });
            });
        }
    }

    pub(super) fn audio_delay_controls(self) -> View {
        use crate::kit::sheet::step_slider;
        use crate::tokens::TypeScale;
        use media_core::playback::{
            AUDIO_DELAY_COARSE_STEP_MS, AUDIO_DELAY_MAX_MS, AUDIO_DELAY_MIN_MS,
            AUDIO_DELAY_STEP_MS, format_audio_delay_ms, normalize_audio_delay_ms,
        };
        let ctx = self.shell.ui_ctx;
        let steps = ((AUDIO_DELAY_MAX_MS - AUDIO_DELAY_MIN_MS) / AUDIO_DELAY_STEP_MS) as u16;
        let current = move || self.shell.preferences.with(|p| p.audio_delay_ms);
        let step_buttons = (!self.shell.tv).then(|| {
            let btn = |id: &'static str, label: &'static str, delta: i32| {
                kit::controls::button(
                    ctx,
                    None,
                    label,
                    kit::controls::ButtonVariant::Ghost,
                    || false,
                    || false,
                    move || {
                        let cur = current();
                        normalize_audio_delay_ms(cur.saturating_add(delta)) != cur
                    },
                    move || {
                        self.shell.note_touch_input();
                        self.step_audio_delay(delta);
                    },
                )
                .test_id(id)
                .h(px(32.))
            };
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(4.))
                .px(px(12.))
                .pb(px(6.))
                .child(btn(
                    "player-audio-delay-minus-100",
                    "-100",
                    -AUDIO_DELAY_COARSE_STEP_MS,
                ))
                .child(btn(
                    "player-audio-delay-minus-25",
                    "-25",
                    -AUDIO_DELAY_STEP_MS,
                ))
                .child(btn(
                    "player-audio-delay-plus-25",
                    "+25",
                    AUDIO_DELAY_STEP_MS,
                ))
                .child(btn(
                    "player-audio-delay-plus-100",
                    "+100",
                    AUDIO_DELAY_COARSE_STEP_MS,
                ))
        });
        view()
            .px(px(4.))
            .child(
                step_slider(
                    ctx,
                    "音画同步",
                    steps,
                    move || {
                        ((current() - AUDIO_DELAY_MIN_MS) / AUDIO_DELAY_STEP_MS)
                            .clamp(0, i32::from(steps)) as u16
                    },
                    move || format_audio_delay_ms(current()),
                    move || self.item.get() == 0,
                    move |step| {
                        self.shell.note_touch_input();
                        self.set_audio_delay(
                            AUDIO_DELAY_MIN_MS + i32::from(step) * AUDIO_DELAY_STEP_MS,
                        );
                    },
                )
                .test_id("player-audio-delay"),
            )
            .children(step_buttons)
            .child(
                view().px(px(12.)).pb(px(6.)).child(
                    text("声音偏慢调负值 (−)，声音偏快调正值 (+)")
                        .text_size(move || px(TypeScale::for_distance(ctx.get().distance).meta))
                        .text_color(tokens::MUTED),
                ),
            )
            .child(
                kit::sheet::sheet_row(
                    ctx,
                    None,
                    "恢复同步",
                    Some(SharedString::from("0 ms")),
                    move || self.item.get() == 1,
                    || false,
                    false,
                    true,
                    move || {
                        self.shell.note_touch_input();
                        self.set_audio_delay(0);
                        self.message("音画同步已重置");
                    },
                )
                .test_id("player-audio-delay-reset"),
            )
    }

    pub(super) fn audio_delay_key(self, key: &str) {
        use media_core::playback::{AUDIO_DELAY_COARSE_STEP_MS, AUDIO_DELAY_STEP_MS};
        let at = self.item.get_untracked();
        match key {
            "up" | "shiftTab" => self.item.set(0),
            "down" | "tab" => self.item.set(1),
            "left" if at == 0 => self.step_audio_delay(-AUDIO_DELAY_STEP_MS),
            "right" if at == 0 => self.step_audio_delay(AUDIO_DELAY_STEP_MS),
            "pageUp" => self.step_audio_delay(-AUDIO_DELAY_COARSE_STEP_MS),
            "pageDown" => self.step_audio_delay(AUDIO_DELAY_COARSE_STEP_MS),
            "ok" if at == 1 => {
                self.set_audio_delay(0);
                self.message("音画同步已重置");
            }
            "back" | "menu" | "ok" => self.menu_back(Menu::AudioDelay),
            _ => {}
        }
    }
}
