use super::*;
use crate::kit::controls::switch_row;
use crate::kit::sheet::{SheetConfig, adaptive_sheet, styled_row};
use app_core::streams::AudioTranslation;
use media_core::playback::{HardwareDecode, SuperResolution};
use mobile_client::preferences::{SuperResolutionMode, hardware_decode_label};

const DECODE_MODES: [HardwareDecode; 3] = [
    HardwareDecode::Auto,
    HardwareDecode::AutoCopy,
    HardwareDecode::Off,
];

impl Player {
    pub(super) fn active_hardware_decode(self) -> HardwareDecode {
        if self.shell.policy_untracked().is_phone() {
            return HardwareDecode::Auto;
        }
        self.decode_override
            .get_untracked()
            .unwrap_or_else(|| self.shell.preferences.with_untracked(|p| p.hardware_decode))
    }

    pub(super) fn active_super_resolution_mode(self) -> SuperResolutionMode {
        if !self.shell.policy_untracked().is_tablet() {
            return SuperResolutionMode::Off;
        }
        self.sr_override.get_untracked().unwrap_or_else(|| {
            self.shell
                .preferences
                .with_untracked(|p| p.super_resolution)
        })
    }

    pub(super) fn active_super_resolution(self) -> SuperResolution {
        let anime = self.detail.get().is_anime();
        self.active_super_resolution_mode().resolve(anime)
    }

    pub(super) fn decode_labels() -> Vec<String> {
        DECODE_MODES
            .into_iter()
            .map(|mode| hardware_decode_label(mode).to_owned())
            .collect()
    }

    pub(super) fn decode_index(self) -> usize {
        let active = self.active_hardware_decode();
        DECODE_MODES
            .iter()
            .position(|&mode| mode == active)
            .unwrap_or(0)
    }

    pub(super) fn choose_decode(self, index: usize) {
        let Some(&mode) = DECODE_MODES.get(index) else {
            return;
        };
        if self.active_hardware_decode() == mode {
            return;
        }
        self.decode_override.set(Some(mode));
        self.message(format!("解码方式：{}", hardware_decode_label(mode)));
        self.reload_video();
    }

    pub(super) fn super_resolution_labels(self) -> Vec<String> {
        let kind = if self.detail.get().is_anime() {
            "Anime4K"
        } else {
            "通用增强"
        };
        vec![
            "关闭（原画）".to_owned(),
            format!("性能 · {kind}"),
            format!("质量 · {kind}"),
        ]
    }

    pub(super) fn super_resolution_index(self) -> usize {
        let active = self.active_super_resolution_mode();
        SuperResolutionMode::ALL
            .iter()
            .position(|&mode| mode == active)
            .unwrap_or(0)
    }

    pub(super) fn choose_super_resolution(self, index: usize) {
        let Some(&mode) = SuperResolutionMode::ALL.get(index) else {
            return;
        };
        if self.active_super_resolution_mode() == mode {
            return;
        }
        self.sr_override.set(Some(mode));
        self.message(if mode == SuperResolutionMode::Off {
            "超分辨率已关闭".to_owned()
        } else {
            format!("超分辨率：{}", mode.label())
        });
        self.reload_video();
    }

    pub(super) fn has_video_routes(self) -> bool {
        !self.audio_only() && self.with_catalog(|c| c.is_some_and(|p| p.video_routes().len() > 1))
    }

    pub(super) fn has_audio_routes(self) -> bool {
        self.with_catalog(|c| c.is_some_and(|p| p.audio_routes().len() > 1))
    }

    pub(super) fn video_route_summary(self) -> String {
        self.with_catalog(|c| {
            c.and_then(|p| p.video_route().map(str::to_owned))
                .unwrap_or_else(|| "自动".into())
        })
    }

    pub(super) fn audio_route_summary(self) -> String {
        self.with_catalog(|c| {
            c.and_then(|p| p.audio_route().map(str::to_owned))
                .unwrap_or_else(|| "自动".into())
        })
    }

    pub(super) fn video_route_labels(self) -> Vec<String> {
        self.with_catalog(|c| {
            let Some(playback) = c else {
                return vec![];
            };
            let mut rows = vec!["自动选择".to_owned()];
            rows.extend(playback.video_routes().into_iter().map(|host| {
                if app_core::streams::is_pcdn_host(&host) {
                    format!("{host}  ·  PCDN")
                } else {
                    host
                }
            }));
            rows
        })
    }

    pub(super) fn audio_route_labels(self) -> Vec<String> {
        self.with_catalog(|c| {
            let Some(playback) = c else {
                return vec![];
            };
            let mut rows = vec!["自动选择".to_owned()];
            rows.extend(playback.audio_routes().into_iter().map(|host| {
                if app_core::streams::is_pcdn_host(&host) {
                    format!("{host}  ·  PCDN")
                } else {
                    host
                }
            }));
            rows
        })
    }

    pub(super) fn video_route_index(self) -> usize {
        self.with_catalog(|c| {
            let Some(playback) = c else { return 0 };
            let Some(current) = playback.video_route() else {
                return 0;
            };
            playback
                .video_routes()
                .iter()
                .position(|host| host == current)
                .map_or(0, |i| i + 1)
        })
    }

    pub(super) fn audio_route_index(self) -> usize {
        self.with_catalog(|c| {
            let Some(playback) = c else { return 0 };
            let Some(current) = playback.audio_route() else {
                return 0;
            };
            playback
                .audio_routes()
                .iter()
                .position(|host| host == current)
                .map_or(0, |i| i + 1)
        })
    }

    pub(super) fn choose_video_route(self, index: usize) {
        let host = if index == 0 {
            None
        } else {
            let Some(host) = self.with_catalog(|c| c?.video_routes().into_iter().nth(index - 1))
            else {
                self.message("视频线路已失效");
                return;
            };
            Some(host)
        };
        let position = Duration::from_millis(self.position());
        let playing = self
            .session
            .with_untracked(|state| state.is_requested() || state.is_playing());
        let label = host.clone().unwrap_or_else(|| "自动".to_owned());
        let result = self.with_catalog_mut(|c| {
            let Some(playback) = c else {
                return Err(RequestError::Unavailable("播放轨道已经失效。".into()));
            };
            playback.set_video_route(host, position)
        });
        match result {
            Ok(Some(source)) => {
                self.message(format!("视频线路：{label}"));
                self.present(source, playing);
            }
            Ok(None) => {}
            Err(error) => self.message(describe(&error)),
        }
    }

    pub(super) fn choose_audio_route(self, index: usize) {
        let host = if index == 0 {
            None
        } else {
            let Some(host) = self.with_catalog(|c| c?.audio_routes().into_iter().nth(index - 1))
            else {
                self.message("音频线路已失效");
                return;
            };
            Some(host)
        };
        let position = Duration::from_millis(self.position());
        let playing = self
            .session
            .with_untracked(|state| state.is_requested() || state.is_playing());
        let label = host.clone().unwrap_or_else(|| "自动".to_owned());
        let result = self.with_catalog_mut(|c| {
            let Some(playback) = c else {
                return Err(RequestError::Unavailable("播放轨道已经失效。".into()));
            };
            playback.set_audio_route(host, position)
        });
        match result {
            Ok(Some(source)) => {
                self.message(format!("音频线路：{label}"));
                self.present(source, playing);
            }
            Ok(None) => {}
            Err(error) => self.message(describe(&error)),
        }
    }

    pub(super) fn has_translations(self) -> bool {
        !self.shell.tv && self.with_catalog(|c| c.is_some_and(Playback::has_translations))
    }

    pub(super) fn translation_summary(self) -> String {
        self.with_catalog(|c| {
            let Some(playback) = c else {
                return "关闭".into();
            };
            match playback.translation() {
                AudioTranslation::Off => "关闭".into(),
                AudioTranslation::Language(code) => playback
                    .translations()
                    .iter()
                    .find(|lang| lang.code == *code)
                    .map_or_else(|| "已开启".to_owned(), |lang| lang.label.clone()),
            }
        })
    }

    pub(super) fn translation_labels(self) -> Vec<String> {
        self.with_catalog(|c| {
            let Some(playback) = c else {
                return vec![];
            };
            std::iter::once("关闭翻译".to_owned())
                .chain(playback.translations().iter().map(|lang| {
                    if lang.automatic {
                        format!("{}（AI）", lang.label)
                    } else {
                        lang.label.clone()
                    }
                }))
                .collect()
        })
    }

    pub(super) fn translation_index(self) -> usize {
        self.with_catalog(|c| {
            let Some(playback) = c else { return 0 };
            match playback.translation() {
                AudioTranslation::Off => 0,
                AudioTranslation::Language(code) => playback
                    .translations()
                    .iter()
                    .position(|lang| lang.code == *code)
                    .map_or(0, |i| i + 1),
            }
        })
    }

    pub(super) fn choose_translation(self, index: usize) {
        let next = if index == 0 {
            AudioTranslation::Off
        } else {
            let Some(code) = self.with_catalog(|c| {
                c?.translations()
                    .get(index - 1)
                    .map(|lang| lang.code.clone())
            }) else {
                return;
            };
            AudioTranslation::Language(code)
        };
        let unchanged = self.with_catalog(|c| c.is_some_and(|p| *p.translation() == next));
        if unchanged {
            return;
        }
        let detail = self.detail.get();
        let clip = self.active_clip();
        let playing = self
            .session
            .with_untracked(|state| state.is_requested() || state.is_playing());
        let target_label = if index == 0 {
            "原声".to_owned()
        } else {
            self.with_catalog(|c| {
                c.and_then(|p| p.translations().get(index - 1).map(|l| l.label.clone()))
                    .unwrap_or_else(|| "翻译".to_owned())
            })
        };
        self.message("正在切换原声翻译…");
        self.shell.load(
            self.translation_task,
            Priority::Playback,
            move |app| Playback::fetch_translation(app, &detail, &clip, next),
            move |result| match result {
                Ok(catalog) => {
                    let position = Duration::from_millis(self.position());
                    let applied = self.with_catalog_mut(|c| {
                        let Some(playback) = c else {
                            return Err(RequestError::Unavailable("播放轨道已经失效。".into()));
                        };
                        playback.apply_translation(catalog, position)
                    });
                    match applied {
                        Ok(source) => {
                            self.message(format!("原声翻译：{target_label}"));
                            self.present(source, playing);
                        }
                        Err(error) => self.message(describe(&error)),
                    }
                }
                Err(error) => self.message(format!("无法切换原声翻译：{}", describe(&error))),
            },
        );
    }

    pub(super) fn parent_title(self, menu: Menu) -> Option<&'static str> {
        match menu {
            Menu::Audio => Some("画质与音频"),
            Menu::VideoRoutes | Menu::AudioRoutes | Menu::Translation => self
                .menu_parent_untracked()
                .map(|_| "返回播放工具")
                .or(Some("画质与音频")),
            Menu::Order => Some("播完后"),
            Menu::Caption(c) if c != captions::Panel::Tracks => Some("字幕"),
            Menu::Comments(Some(_)) => Some("弹幕"),
            _ => self.menu_parent_untracked().map(|_| "返回播放工具"),
        }
    }
    pub(super) fn popup_sheet(self, menu: Menu, tool: Option<Tool>) -> View {
        let ctx = self.shell.ui_ctx;
        let options = self.menu_labels;
        let selected = self.checked.get();
        let title = match menu {
            Menu::Video if self.audio_only() => "音质与画面",
            Menu::Video if self.can_listen() => "画质与音频",
            Menu::Sound if self.levels.light.get_untracked().is_some() && !self.audio_only() => {
                "声音与亮度"
            }
            _ => menu.title(),
        };
        let is_sub = self.menu_parent_untracked().is_some()
            || matches!(
                menu,
                Menu::Audio
                    | Menu::VideoRoutes
                    | Menu::AudioRoutes
                    | Menu::Translation
                    | Menu::Order
                    | Menu::Comments(Some(_))
            );
        let mut config = SheetConfig::new("player-options", title).translucent();
        if is_sub {
            config = config.with_back();
        }
        let dismiss = move || {
            self.menu_back(menu);
        };
        let compact = !self.shell.tv;
        let body = match menu {
            Menu::Comments(None) if compact => self.inline_comments(),
            Menu::Sound if compact => self.inline_sound(),
            Menu::AudioDelay => self.audio_delay_controls(),
            Menu::Speed if compact => {
                let labels = options.with(|o| o.clone());
                view()
                    .w_full()
                    .p(px(tokens::space::XS))
                    .child(kit::controls::speed_chip_grid(
                        ctx,
                        "player-choice",
                        labels,
                        move |index| {
                            self.rates.with(|rates| {
                                rates
                                    .get(index)
                                    .is_some_and(|&r| f64::from(r) / 100. == self.speed.get())
                            })
                        },
                        move |index| self.shell.keys.get() && self.item.get() == index,
                        || true,
                        move |index| {
                            self.shell.note_touch_input();
                            self.choose(menu, index);
                        },
                    ))
            }
            _ => {
                let body = list(options.with(|o| o.len()), move |at| {
                    dynamic(move || {
                        let index = at.index();
                        let focused = move || self.item.get() == index;
                        let press = move || {
                            self.shell.note_touch_input();
                            self.choose(menu, index);
                        };
                        let title =
                            options.with(|rows| rows.get(index).cloned().unwrap_or_default());
                        let audio_menu = matches!(menu, Menu::Video | Menu::Audio)
                            && self.stream_actions.with(|a| {
                                matches!(
                                    a.get(index),
                                    Some(
                                        audio::Item::AudioMenu
                                            | audio::Item::VideoRoutesMenu
                                            | audio::Item::AudioRoutesMenu
                                            | audio::Item::TranslationMenu
                                    )
                                )
                            });
                        let (caption_group, caption_link) =
                            if menu == Menu::Caption(captions::Panel::Tracks) {
                                self.captions.entry(index)
                            } else {
                                (false, false)
                            };
                        let divider = compact
                            && (audio_menu
                                || caption_group
                                || (menu == Menu::Video
                                    && index == 1
                                    && self.can_listen()
                                    && !self.audio_only()));
                        let control = if menu == Menu::Comments(None) {
                            Control::ALL.get(index).copied()
                        } else {
                            None
                        };
                        let row = if let Some(c) = control.filter(|c| c.toggle()) {
                            let status =
                                if c == Control::Subjects && self.danmaku.get().avoid_subjects() {
                                    self.layers.subjects.status().map(SharedString::from)
                                } else {
                                    None
                                };
                            switch_row(
                                ctx,
                                None,
                                title,
                                status,
                                focused,
                                move || c.selected(&self.danmaku.get()) == 1,
                                || true,
                                press,
                            )
                        } else if menu == Menu::Fit && index == picture::MIRROR {
                            switch_row(
                                ctx,
                                None,
                                title,
                                None,
                                focused,
                                move || self.picture.get().mirrored(),
                                || true,
                                press,
                            )
                        } else if menu == Menu::Sound && index == 0 {
                            switch_row(
                                ctx,
                                None,
                                title,
                                None,
                                focused,
                                move || self.silent(),
                                || true,
                                press,
                            )
                        } else {
                            let (title, codec) = if menu == Menu::Video && !self.shell.tv {
                                match title.rsplit_once(' ') {
                                    Some((quality, codec @ ("AVC" | "HEVC" | "AV1" | "Dolby"))) => {
                                        (
                                            quality.trim_end().replace("  ·  ", " · "),
                                            Some(SharedString::from(codec.to_owned())),
                                        )
                                    }
                                    _ => (title, None),
                                }
                            } else {
                                (title, None)
                            };
                            let detail = control
                                .map(|c| SharedString::from(c.value(&self.danmaku.get())))
                                .or(codec);
                            let checked = move || {
                                if menu == Menu::Speed && compact {
                                    self.rates.with(|rates| {
                                        rates.get(index).is_some_and(|&r| {
                                            f64::from(r) / 100. == self.speed.get()
                                        })
                                    })
                                } else {
                                    !matches!(
                                        menu,
                                        Menu::Comments(None) | Menu::Time | Menu::Markers
                                    ) && index == selected
                                }
                            };
                            styled_row(
                                ctx,
                                None,
                                title,
                                detail.unwrap_or_default(),
                                focused,
                                checked,
                                control.is_some() || (compact && (audio_menu || caption_link)),
                                || true,
                                press,
                                compact,
                                compact && menu == Menu::Speed,
                            )
                            .bg(move || {
                                if crate::kit::focus::shows_focus(ctx.get(), focused()) {
                                    tokens::FOCUS_SURFACE.rgba()
                                } else if checked() {
                                    tokens::INK.rgba().opacity(0.07)
                                } else {
                                    tokens::transparent()
                                }
                            })
                        };
                        row.when(compact, |v| {
                            v.min_h(|| px(36.)).h(px(36.)).px(px(6.)).gap(px(6.)).when(
                                divider,
                                |v| {
                                    v.border_t(move || px(1. / pixel_ratio().max(1.)))
                                        .border_color(tokens::hairline)
                                },
                            )
                        })
                        .test_id(&format!("player-choice-{index}"))
                    })
                })
                .flex_1()
                .element_ref(&self.menu_list)
                .initial_scroll_index(self.item.get_untracked())
                .content_padding(px(if compact { 0. } else { tokens::space::SM }))
                .row_gap(px(if compact { 0. } else { tokens::space::XS }))
                .estimated_item_size(px(if compact {
                    36.
                } else {
                    ctx.get_untracked().sheet_row_height()
                }));

                view().flex_1().min_h_0().child(body)
            }
        };
        if let Some(tool) = tool {
            self.option_popover(menu, title, tool, body)
        } else if compact {
            let rows = self.option_rows(menu);
            let row_height = if menu == Menu::Speed { 44. } else { 36. };
            config.content_height = Some(
                row_height * (rows + usize::from(self.parent_title(menu).is_some())) as f32 + 46.,
            );
            adaptive_sheet(
                ctx,
                config.without_header(),
                dismiss,
                view()
                    .flex_1()
                    .min_h_0()
                    .p(px(8.))
                    .children(
                        self.parent_title(menu)
                            .map(|label| kit::sheet::back_row(label.into(), dismiss)),
                    )
                    .child(body),
            )
        } else {
            adaptive_sheet(ctx, config, dismiss, body)
        }
    }
}
