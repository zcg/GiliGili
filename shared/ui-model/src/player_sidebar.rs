use serde::{Deserialize, Serialize};

use crate::design;

pub const SPLIT_MIN: f32 = 480.;
pub const PANE_MIN: f32 = 200.;
pub const SNAP_HEIGHT: f32 = 64.;
pub const DRAG_DISTANCE: f32 = 16.;
pub const DEFAULT_WIDTH: f32 = 360.;
pub const THEATER_PUSH_MIN_VIEWPORT: f32 = 960.;
pub const FULLSCREEN_SURFACE: u32 = 0x16181deb;
pub const COMPACT_EPISODE_ROWS: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerSidebarTab {
    #[default]
    #[serde(alias = "episodes", alias = "Episodes")]
    Intro,
    Comments,
    Subtitles,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Tab(PlayerSidebarTab),
    Episodes,
}

impl Pane {
    pub fn tab(self) -> PlayerSidebarTab {
        match self {
            Self::Tab(tab) => tab,
            Self::Episodes => PlayerSidebarTab::Intro,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Tab(PlayerSidebarTab::Intro) => "简介",
            Self::Tab(PlayerSidebarTab::Comments) => "评论",
            Self::Tab(PlayerSidebarTab::Subtitles) => "字幕",
            Self::Episodes => "选集",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TheaterDrawerMode {
    Push,
    Overlay,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExpandedSidebar {
    pub width: f32,
    pub visible_width: f32,
    pub mode: TheaterDrawerMode,
}

impl ExpandedSidebar {
    pub fn can_push_theater(viewport: f32) -> bool {
        viewport >= THEATER_PUSH_MIN_VIEWPORT
    }

    pub fn width_limits(viewport: f32, mode: TheaterDrawerMode) -> (f32, f32) {
        let min = f32::from(design::PLAYER_DRAWER_MIN);
        let max_cap = f32::from(design::PLAYER_DRAWER_MAX);
        let max = match mode {
            TheaterDrawerMode::Push => (viewport - design::VIDEO_STAGE_MIN).min(max_cap).max(min),
            TheaterDrawerMode::Overlay => (viewport * 0.5).min(max_cap),
        };
        (min, max.floor())
    }

    pub fn can_resize(viewport: f32, mode: TheaterDrawerMode) -> bool {
        let (min, max) = Self::width_limits(viewport, mode);
        max > min
    }

    pub fn fit_width(viewport: f32, preferred: Option<u16>, mode: TheaterDrawerMode) -> f32 {
        let min = f32::from(design::PLAYER_DRAWER_MIN);
        let raw = preferred.map_or(DEFAULT_WIDTH, f32::from);
        let (_, max) = Self::width_limits(viewport, mode);
        if mode == TheaterDrawerMode::Overlay && max < min {
            (viewport * 0.5)
                .max(280.)
                .min((viewport - 24.).max(240.))
                .min(viewport.max(1.))
        } else {
            raw.clamp(min, max.max(min))
        }
    }

    pub fn new(viewport: f32, preferred: Option<u16>, reveal: f32, theater: bool) -> Self {
        let mode = if theater && Self::can_push_theater(viewport) {
            TheaterDrawerMode::Push
        } else {
            TheaterDrawerMode::Overlay
        };
        let width = Self::fit_width(viewport, preferred, mode);
        let reveal = reveal.clamp(0., 1.);
        Self { width, visible_width: width * reveal, mode }
    }

    pub fn pushes_stage(self) -> bool {
        self.mode == TheaterDrawerMode::Push
    }

    pub fn stage_width(viewport: f32, drawer: Option<Self>) -> f32 {
        let reserved = drawer
            .filter(|drawer| drawer.pushes_stage())
            .map_or(0., |drawer| drawer.visible_width);
        (viewport - reserved).max(1.)
    }

    pub fn right_offset(self) -> f32 {
        self.visible_width - self.width
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerSidebar {
    pub lower_tabs: Vec<Pane>,
    pub open: bool,
    pub top: Pane,
    pub lower: Option<Pane>,
    pub collapsed: bool,
    pub episode_columns: usize,
    pub ratio: f32,
    pub pending_theater_restore: bool,
}

impl Default for PlayerSidebar {
    fn default() -> Self {
        Self {
            lower_tabs: Vec::new(),
            open: false,
            top: Pane::Tab(PlayerSidebarTab::Intro),
            lower: None,
            collapsed: false,
            episode_columns: 1,
            ratio: 0.5,
            pending_theater_restore: true,
        }
    }
}

impl PlayerSidebar {
    pub fn from_tab(tab: PlayerSidebarTab) -> Self {
        Self { top: Pane::Tab(tab), ..Self::default() }
    }

    pub fn visible(&self, pane: Pane) -> bool {
        self.open && (self.top == pane || (self.lower == Some(pane) && !self.collapsed))
    }

    pub fn has_pane(&self, pane: Pane) -> bool {
        self.open && (self.top == pane || self.lower == Some(pane))
    }

    pub fn episodes_detached(&self) -> bool {
        self.lower_tabs.contains(&Pane::Episodes)
    }

    pub fn owner(&self, pane: Pane) -> Pane {
        if pane == Pane::Episodes && !self.episodes_detached() {
            Pane::Tab(PlayerSidebarTab::Intro)
        } else {
            pane
        }
    }

    pub fn upper_tabs(&self, available: &[PlayerSidebarTab]) -> Vec<Pane> {
        let mut tabs = available.to_vec();
        let selected_tab = self.top.tab();
        if !tabs.contains(&selected_tab) {
            tabs.push(selected_tab);
        }
        tabs.into_iter()
            .map(Pane::Tab)
            .filter(|pane| !self.lower_tabs.contains(pane))
            .collect()
    }

    pub fn select(&mut self, pane: Pane) {
        if self.lower_tabs.contains(&self.owner(pane)) {
            self.lower = Some(pane);
            self.collapsed = false;
        } else {
            self.top = pane;
        }
    }

    pub fn merge(&mut self) {
        self.lower_tabs.clear();
        self.lower = None;
        self.collapsed = false;
    }

    pub fn can_move(&self, pane: Pane, tabs: &[PlayerSidebarTab]) -> bool {
        if self.lower_tabs.contains(&pane) {
            return true;
        }
        match pane {
            Pane::Episodes => self.top == Pane::Tab(PlayerSidebarTab::Intro),
            Pane::Tab(tab) => {
                tabs.contains(&tab)
                    && tabs
                        .iter()
                        .any(|&other| other != tab && !self.lower_tabs.contains(&Pane::Tab(other)))
            }
        }
    }

    pub fn move_tab(&mut self, pane: Pane, tabs: &[PlayerSidebarTab]) {
        if !self.can_move(pane, tabs) {
            return;
        }
        if self.lower_tabs.contains(&pane) {
            let target = Pane::Tab(pane.tab());
            self.lower_tabs.retain(|item| *item != pane && *item != target);
            if self
                .lower
                .is_some_and(|active| !self.lower_tabs.contains(&self.owner(active)))
            {
                self.lower = self.lower_tabs.first().copied();
            }
            self.top = target;
            if self.lower_tabs.is_empty() {
                self.merge();
            }
        } else {
            if self.owner(self.top) == pane {
                let Some(next) = tabs
                    .iter()
                    .copied()
                    .map(Pane::Tab)
                    .find(|other| *other != pane && !self.lower_tabs.contains(other))
                else {
                    return;
                };
                self.top = next;
            }
            self.lower_tabs.push(pane);
            self.select(pane);
        }
    }

    pub fn fit_height(&mut self, height: f32) -> bool {
        if height < SPLIT_MIN && (!self.lower_tabs.is_empty() || self.lower.is_some()) {
            self.merge();
            true
        } else {
            false
        }
    }

    pub fn reconcile(&mut self, available: impl Fn(Pane) -> bool) {
        self.lower_tabs.retain(|pane| available(*pane));
        if self
            .lower
            .is_some_and(|pane| !available(pane) || !self.lower_tabs.contains(&self.owner(pane)))
        {
            self.lower = self.lower_tabs.first().copied();
        }
        if !available(self.top) || self.lower_tabs.contains(&self.owner(self.top)) {
            if let Some(top) = [
                PlayerSidebarTab::Intro,
                PlayerSidebarTab::Comments,
                PlayerSidebarTab::Subtitles,
            ]
            .into_iter()
            .map(Pane::Tab)
            .find(|pane| available(*pane) && !self.lower_tabs.contains(pane))
            {
                self.top = top;
            } else {
                self.move_tab(Pane::Tab(PlayerSidebarTab::Intro), &[]);
            }
        }
        if self.lower_tabs.is_empty() {
            self.collapsed = false;
        }
    }

    pub fn top_height(&self, height: f32) -> f32 {
        if self.lower.is_some() && !self.collapsed && height >= SPLIT_MIN {
            (height * self.ratio).clamp(PANE_MIN, (height - PANE_MIN).max(PANE_MIN))
        } else {
            height
        }
    }

    pub fn resize(&mut self, top: f32, height: f32) {
        self.collapsed = height - top <= SNAP_HEIGHT;
        if !self.collapsed && height > 0. {
            self.ratio = top.clamp(PANE_MIN, (height - PANE_MIN).max(PANE_MIN)) / height;
        }
    }

    pub fn reset_ratio(&mut self) {
        self.collapsed = false;
        self.ratio = 0.5;
    }

    pub fn toggle_collapsed(&mut self) {
        if self.lower.is_some() {
            self.collapsed = !self.collapsed;
        }
    }

    pub fn request_theater_restore(&mut self) {
        self.pending_theater_restore = true;
    }

    pub fn show_episodes(&mut self) {
        self.select(Pane::Episodes);
        self.open = true;
        self.pending_theater_restore = false;
    }

    pub fn show_intro(&mut self) {
        self.select(Pane::Tab(PlayerSidebarTab::Intro));
        self.open = true;
        self.pending_theater_restore = false;
    }

    pub fn close(&mut self) -> bool {
        self.pending_theater_restore = false;
        std::mem::take(&mut self.open)
    }

    pub fn continuation(&self) -> Self {
        Self { pending_theater_restore: false, ..self.clone() }
    }

    pub fn apply_theater_restore(
        &mut self,
        saved_open: bool,
        saved_tab: PlayerSidebarTab,
        can_push: bool,
    ) {
        if !self.pending_theater_restore {
            return;
        }
        self.pending_theater_restore = false;
        self.select(Pane::Tab(saved_tab));
        self.open = saved_open && can_push;
    }

    pub fn grid_columns(width: f32) -> usize {
        (((width - 20.).max(0.) / 56.).floor() as usize).max(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Pane::{Episodes, Tab};
    use PlayerSidebarTab::{Comments, Intro, Subtitles};

    #[test]
    fn moving_tabs_preserves_one_upper_tab_and_returns_the_last_lower_tab() {
        let mut sidebar = PlayerSidebar::default();
        let tabs = [Intro, Comments, Subtitles];
        sidebar.show_intro();
        sidebar.move_tab(Tab(Comments), &tabs);
        sidebar.move_tab(Tab(Subtitles), &tabs);
        assert_eq!(&sidebar.lower_tabs[..], &[Tab(Comments), Tab(Subtitles)]);
        sidebar.move_tab(Tab(Intro), &tabs);
        assert_eq!(sidebar.top, Tab(Intro));
        assert_eq!(sidebar.lower, Some(Tab(Subtitles)));
        sidebar.select(Tab(Comments));
        assert!(sidebar.visible(Tab(Comments)));
        assert!(!sidebar.visible(Tab(Subtitles)));
        sidebar.move_tab(Tab(Comments), &tabs);
        assert_eq!(sidebar.top, Tab(Comments));
        assert_eq!(sidebar.lower, Some(Tab(Subtitles)));
        sidebar.move_tab(Tab(Subtitles), &tabs);
        assert_eq!(sidebar.top, Tab(Subtitles));
        assert!(sidebar.lower.is_none() && sidebar.lower_tabs.is_empty());
    }

    #[test]
    fn detached_episodes_stay_out_of_intro_until_merged() {
        let mut sidebar = PlayerSidebar::default();
        sidebar.show_intro();
        sidebar.move_tab(Episodes, &[Intro]);
        sidebar.move_tab(Tab(Comments), &[Intro, Comments]);
        assert!(sidebar.episodes_detached());
        sidebar.show_episodes();
        assert_eq!(sidebar.lower, Some(Episodes));
        assert_eq!(sidebar.top, Tab(Intro));
        sidebar.merge();
        assert!(!sidebar.episodes_detached());
        assert!(sidebar.lower_tabs.is_empty());
    }

    #[test]
    fn returning_episodes_brings_their_intro_card_back_to_the_top() {
        let mut sidebar = PlayerSidebar::default();
        let tabs = [Intro, Comments, Subtitles];
        sidebar.move_tab(Episodes, &tabs);
        sidebar.move_tab(Tab(Intro), &tabs);
        sidebar.move_tab(Episodes, &tabs);
        assert_eq!(sidebar.top, Tab(Intro));
        assert!(sidebar.lower_tabs.is_empty());
        assert!(sidebar.lower.is_none());
    }

    #[test]
    fn unavailable_selection_falls_back_within_its_group() {
        let mut sidebar = PlayerSidebar::default();
        let tabs = [Intro, Comments, Subtitles];
        sidebar.move_tab(Tab(Comments), &tabs);
        sidebar.move_tab(Tab(Subtitles), &tabs);
        sidebar.reconcile(|pane| pane != Tab(Subtitles));
        assert_eq!(sidebar.lower, Some(Tab(Comments)));
        assert_eq!(&sidebar.lower_tabs[..], &[Tab(Comments)]);
        sidebar.merge();
        sidebar.move_tab(Tab(Intro), &tabs);
        sidebar.reconcile(|pane| pane != Tab(Comments));
        assert_eq!(sidebar.top, Tab(Subtitles));
        assert_eq!(sidebar.lower, Some(Tab(Intro)));
    }

    #[test]
    fn resizing_snaps_to_a_preview_and_short_windows_merge() {
        let mut sidebar = PlayerSidebar::default();
        sidebar.show_intro();
        sidebar.move_tab(Episodes, &[Intro]);
        sidebar.resize(350., 600.);
        let ratio = sidebar.ratio;
        sidebar.resize(536., 600.);
        assert!(sidebar.collapsed);
        assert!(!sidebar.visible(Episodes));
        assert_eq!(sidebar.ratio, ratio);
        assert!(!sidebar.fit_height(480.));
        assert_eq!(sidebar.lower, Some(Episodes));
        assert!(sidebar.fit_height(479.));
        assert_eq!(sidebar.lower, None);
        assert!(sidebar.visible(Tab(Intro)));
    }

    #[test]
    fn switching_videos_removes_only_unavailable_modules() {
        let mut sidebar = PlayerSidebar::default();
        sidebar.show_episodes();
        sidebar.move_tab(Tab(Subtitles), &[Intro, Comments, Subtitles]);
        let mut next = sidebar.continuation();
        next.reconcile(|pane| pane != Tab(Subtitles));
        assert!(next.visible(Episodes));
        assert_eq!(next.lower, None);
        next.move_tab(Tab(Intro), &[Intro, Comments]);
        next.reconcile(|pane| pane == Tab(Intro));
        assert!(next.visible(Tab(Intro)));
        assert_eq!(next.lower, None);
    }

    #[test]
    fn theater_restore_opens_saved_tab_only_when_viewport_can_push() {
        let mut narrow = PlayerSidebar::from_tab(Intro);
        narrow.apply_theater_restore(true, Comments, false);
        assert!(!narrow.open);
        assert_eq!(narrow.top, Tab(Comments));
        assert!(!narrow.pending_theater_restore);

        let mut wide = PlayerSidebar::from_tab(Intro);
        wide.apply_theater_restore(true, Comments, true);
        assert!(wide.open);
        assert_eq!(wide.top, Tab(Comments));

        let mut closed_pref = PlayerSidebar::from_tab(Intro);
        closed_pref.apply_theater_restore(false, Comments, true);
        assert!(!closed_pref.open);
        assert_eq!(closed_pref.top, Tab(Comments));
    }

    #[test]
    fn theater_restore_preserves_split_tabs_after_close_and_reactivate() {
        let mut sidebar = PlayerSidebar::from_tab(Intro);
        sidebar.apply_theater_restore(true, Intro, true);
        sidebar.move_tab(Tab(Comments), &[Intro, Comments, Subtitles]);
        assert!(sidebar.open);
        assert_eq!(sidebar.top, Tab(Intro));
        assert_eq!(sidebar.lower, Some(Tab(Comments)));

        assert!(sidebar.close());
        assert!(!sidebar.open);

        sidebar.request_theater_restore();
        sidebar.apply_theater_restore(true, Intro, true);
        assert!(sidebar.open);
        assert_eq!(sidebar.top, Tab(Intro));
        assert_eq!(sidebar.lower, Some(Tab(Comments)));
    }

    #[test]
    fn expanded_sidebar_push_and_overlay_geometry_never_flips_while_dragging() {
        for width in [Some(320), Some(420), Some(520)] {
            let push = ExpandedSidebar::new(1280., width, 1., true);
            assert_eq!(push.mode, TheaterDrawerMode::Push);
            assert_eq!(ExpandedSidebar::stage_width(1280., Some(push)), 1280. - push.width);
            assert!(ExpandedSidebar::stage_width(1280., Some(push)) >= design::VIDEO_STAGE_MIN);

            let overlay = ExpandedSidebar::new(800., width, 1., true);
            assert_eq!(overlay.mode, TheaterDrawerMode::Overlay);
            assert_eq!(ExpandedSidebar::stage_width(800., Some(overlay)), 800.);
        }
        let sliding = ExpandedSidebar::new(1280., Some(400), 0.5, true);
        assert_eq!(sliding.visible_width, 200.);
        assert_eq!(sliding.right_offset(), -200.);
        assert_eq!(ExpandedSidebar::stage_width(1280., Some(sliding)), 1080.);
    }

    #[test]
    fn tab_serde_matches_desktop_schema_and_legacy_aliases() -> Result<(), serde_json::Error> {
        assert_eq!(serde_json::to_value(Intro)?, serde_json::json!("intro"));
        assert_eq!(serde_json::to_value(Comments)?, serde_json::json!("comments"));
        assert_eq!(serde_json::to_value(Subtitles)?, serde_json::json!("subtitles"));
        assert_eq!(serde_json::from_str::<PlayerSidebarTab>("\"episodes\"")?, Intro);
        assert_eq!(serde_json::from_str::<PlayerSidebarTab>("\"Episodes\"")?, Intro);
        Ok(())
    }
}
