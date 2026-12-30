//! Session geometry. Keep transformed video separate from captions, input
//! and the physical orientation of the window.
use super::*;
use crate::features::output::{PinchAction, fit_index};
use media_core::playback::{FITS, PictureFit};

const RESET: usize = 0;
pub(super) const MIRROR: usize = 1;
const ROTATE: usize = 2;
pub(super) const FIT_START: usize = 3;

impl Player {
    pub(super) fn active_picture(self) -> Picture {
        if self.shell.in_pip.get() || self.showing_story() || self.audio_only() {
            Picture::default()
        } else {
            self.picture.get()
        }
    }

    pub(in crate::features) fn inline_aspect(self) -> f32 {
        if self.audio_only() || self.showing_story() {
            return media_core::playback::ASPECT_RATIO;
        }
        let picture = self.active_picture();
        match picture.fit {
            PictureFit::FourThree => 4. / 3.,
            PictureFit::SixteenNine => 16. / 9.,
            _ if picture.rotation() % 180 == 90 => self.source_aspect.get().recip(),
            _ => self.source_aspect.get(),
        }
    }

    pub(super) fn active_fit(self) -> usize {
        fit_index(self.active_picture().fit)
    }

    pub(super) fn picture_choice(self) -> usize {
        FIT_START + fit_index(self.picture.get_untracked().fit)
    }

    pub(super) fn picture_labels(self) -> Vec<String> {
        let picture = self.picture.get_untracked();
        let mut rows = vec![
            "恢复原始方向".into(),
            "水平镜像".into(),
            format!("顺时针旋转 90°  ·  当前 {}°", picture.rotation()),
        ];
        rows.extend(FITS.iter().map(|&(fit, label)| {
            let hint = match fit {
                PictureFit::Auto => "完整画面",
                PictureFit::Stretch => "铺满窗口",
                PictureFit::Crop => "等比填满",
                PictureFit::Width => "贴合左右",
                PictureFit::Height => "贴合上下",
                PictureFit::Original => "1:1 像素",
                PictureFit::ScaleDown => "只缩小",
                PictureFit::FourThree | PictureFit::SixteenNine => return label.to_owned(),
            };
            format!("{label}  ·  {hint}")
        }));
        rows
    }

    pub(super) fn rotate_picture(self, clockwise: bool) {
        self.picture.update(if clockwise {
            Picture::rotate_clockwise
        } else {
            Picture::rotate_counterclockwise
        });
        self.message(format!(
            "画面旋转  ·  {}°",
            self.picture.get_untracked().rotation()
        ));
    }

    pub(super) fn choose_picture(self, index: usize) {
        match index {
            RESET => {
                self.picture.update(Picture::reset_orientation);
                self.message("已恢复原始方向");
            }
            MIRROR => {
                self.picture.update(Picture::toggle_mirror);
                self.message(if self.picture.get_untracked().mirrored() {
                    "水平镜像已开启"
                } else {
                    "水平镜像已关闭"
                });
            }
            ROTATE => self.rotate_picture(true),
            _ => {
                if let Some(&(fit, label)) = FITS.get(index - FIT_START) {
                    self.picture.update(|p| p.fit = fit);
                    self.message(format!("画面比例  ·  {label}"));
                }
            }
        }
    }

    pub(super) fn can_stage_pinch(self) -> bool {
        self.shell.policy_untracked().touch_gestures_enabled()
            && !self.audio_only()
            && !self.shell.in_pip.get_untracked()
            && !self.has_error_untracked()
            && !self.is_locked_untracked()
            && !self.showing_story()
            && self.surface.get_untracked() == PlayerSurface::None
    }

    pub(super) fn handle_pinch(self, action: PinchAction) {
        if !self.can_stage_pinch() {
            return;
        }
        self.shell.note_touch_input();
        self.tool.set(None);
        if !self.is_fullscreen_untracked() {
            match action {
                PinchAction::Spread => {
                    crate::kit::trigger_haptic(
                        self.shell.policy_untracked(),
                        Haptic::Impact(HapticImpact::Light),
                    );
                    self.set_full(true);
                }
                PinchAction::Pinch if self.is_theater_untracked() => {
                    crate::kit::trigger_haptic(
                        self.shell.policy_untracked(),
                        Haptic::Impact(HapticImpact::Light),
                    );
                    self.set_theater(false);
                    self.message("已退出影院模式");
                }
                PinchAction::Pinch => {}
            }
            return;
        }
        match action {
            PinchAction::Spread => {
                if self.picture.get_untracked().fit != PictureFit::Crop {
                    self.picture.update(|p| p.fit = PictureFit::Crop);
                    crate::kit::trigger_haptic(
                        self.shell.policy_untracked(),
                        Haptic::Impact(HapticImpact::Light),
                    );
                    self.message("画面比例  ·  铺满全屏");
                } else {
                    self.message("已是铺满画面");
                }
            }
            PinchAction::Pinch => {
                if self.picture.get_untracked().fit != PictureFit::Auto {
                    self.picture.update(|p| p.fit = PictureFit::Auto);
                    crate::kit::trigger_haptic(
                        self.shell.policy_untracked(),
                        Haptic::Impact(HapticImpact::Light),
                    );
                    self.message("画面比例  ·  完整画面");
                } else {
                    crate::kit::trigger_haptic(
                        self.shell.policy_untracked(),
                        Haptic::Impact(HapticImpact::Light),
                    );
                    self.set_full(false);
                }
            }
        }
    }
}
