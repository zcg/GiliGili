//! Comments and caption text are read independently. A delayed comment
//! segment must not hold the catalog, cancel a track, or suppress captions.
use std::{
    collections::{HashSet, VecDeque},
    num::NonZeroU64,
    ops::Range,
    sync::Arc,
};

use app_core::{
    Application,
    accounts::{Identity, Purpose},
    danmaku::{Advanced, Coordinate, Danmaku, Mode, Segment, Trajectory, UserHash},
    links::Bvid,
};
use serde::Serialize;

use crate::{
    captions::{Captions, Subtitle},
    comments::Comments,
    preferences::subtitles::CaptionStyle,
};

// Bound both the unfiltered search space and the much smaller display list.
// 12 s fixed speed across a viewport plus a 1.5-viewport glyph, with seek
// headroom. The earliest possible 5 s group start is held in the raw range.
const HISTORY_MS: u64 = 36_000;
const CANDIDATES_PER_SECOND: usize = 64;
const ADVANCED_CANDIDATES_PER_SECOND: usize = 64;
const ADMITTED_PER_SECOND: usize = 8;
const MAX_REGULAR: usize = 800;
const MAX_ADVANCED: usize = 256;

struct Chunk {
    data: Arc<[Danmaku]>,
    range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TrajectoryPayload {
    Line {
        #[serde(rename = "fromX")]
        from_x: f32,
        #[serde(rename = "fromXRel")]
        from_x_rel: bool,
        #[serde(rename = "fromY")]
        from_y: f32,
        #[serde(rename = "fromYRel")]
        from_y_rel: bool,
        #[serde(rename = "toX")]
        to_x: f32,
        #[serde(rename = "toXRel")]
        to_x_rel: bool,
        #[serde(rename = "toY")]
        to_y: f32,
        #[serde(rename = "toYRel")]
        to_y_rel: bool,
    },
    Path {
        points: Vec<[f32; 2]>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvancedPayload {
    pub duration_ms: u64,
    pub travel_ms: u64,
    pub delay_ms: u64,
    pub alpha_start: f32,
    pub alpha_end: f32,
    pub ease_in: bool,
    pub outline: bool,
    pub rotate_z: f32,
    pub horizontal_scale: f32,
    pub font_size: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    pub layer_segment: u64,
    pub layer_order: usize,
    pub trajectory: TrajectoryPayload,
}

impl AdvancedPayload {
    fn from_row(row: &Danmaku, motion: &Advanced) -> Option<Self> {
        if !motion.duration.is_finite() || motion.duration <= 0. {
            return None;
        }
        let duration_ms = ((motion.duration * 1000.).round().clamp(1., 60_000.)) as u64;
        let travel_ms = if motion.travel.is_finite() {
            (motion.travel * 1000.).round().clamp(0., 60_000.) as u64
        } else {
            0
        };
        let delay_ms = if motion.delay.is_finite() {
            (motion.delay * 1000.).round().clamp(0., 60_000.) as u64
        } else {
            0
        };
        let coord = |c: Coordinate| match c {
            Coordinate::Absolute(v) => (v, false),
            Coordinate::Relative(v) => (v, true),
        };
        let trajectory = match &motion.trajectory {
            Trajectory::Line { from, to } => {
                let (from_x, from_x_rel) = coord(from[0]);
                let (from_y, from_y_rel) = coord(from[1]);
                let (to_x, to_x_rel) = coord(to[0]);
                let (to_y, to_y_rel) = coord(to[1]);
                TrajectoryPayload::Line {
                    from_x,
                    from_x_rel,
                    from_y,
                    from_y_rel,
                    to_x,
                    to_x_rel,
                    to_y,
                    to_y_rel,
                }
            }
            Trajectory::Path(path) => TrajectoryPayload::Path {
                points: path.points().take(128).collect(),
            },
        };
        let alpha_start = if motion.alpha.0.is_finite() {
            motion.alpha.0.clamp(0., 1.)
        } else {
            1.
        };
        let alpha_end = if motion.alpha.1.is_finite() {
            motion.alpha.1.clamp(0., 1.)
        } else {
            alpha_start
        };
        let rotate_z = if motion.rotation.is_finite() {
            motion.rotation
        } else {
            0.
        };
        let horizontal_scale = if motion.horizontal_scale.is_finite() {
            motion.horizontal_scale
        } else {
            1.
        };
        Some(Self {
            duration_ms,
            travel_ms,
            delay_ms,
            alpha_start,
            alpha_end,
            ease_in: motion.ease_in,
            outline: motion.outline,
            rotate_z,
            horizontal_scale,
            font_size: row.font_size.map_or(36, |s| s.get().min(256)),
            family: motion.family.clone(),
            layer_segment: motion.layer.segment,
            layer_order: motion.layer.order,
            trajectory,
        })
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    #[serde(skip)]
    pub id: NonZeroU64,
    pub time_ms: u64,
    pub mode: &'static str,
    pub text: String,
    pub color: u32,
    pub own: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advanced: Option<AdvancedPayload>,
}

#[cfg(feature = "test-fixtures")]
impl Comment {
    pub fn fixture(id: NonZeroU64, time_ms: u64, text: impl Into<String>) -> Self {
        Self {
            id,
            time_ms,
            mode: "scroll",
            text: text.into(),
            color: 0xffffff,
            own: false,
            advanced: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    pub scale: u16,
    pub weight: u16,
    pub line_height: u16,
    pub outline: u16,
    pub opacity: u16,
    pub area: u16,
    scroll_ms: u16,
    fixed_ms: u16,
    fixed_speed: bool,
    massive: bool,
}

impl Style {
    pub fn new(settings: &Comments, fullscreen: bool) -> Self {
        let p = settings.prefs();
        let standard = danmaku_core::preferences::Prefs::default();
        let (size, default) = if fullscreen {
            (p.fullscreen_font_size, standard.fullscreen_font_size)
        } else {
            (p.font_size, standard.font_size)
        };
        Self {
            scale: size * 100 / default,
            weight: p.font_weight,
            line_height: p.line_height,
            outline: p.outline,
            opacity: p.opacity,
            area: p.area,
            scroll_ms: p.scroll_duration * 100,
            fixed_ms: p.fixed_duration * 100,
            fixed_speed: p.fixed_speed,
            massive: p.massive,
        }
    }
}

pub struct Window {
    start_ms: u64,
    end_ms: u64,
    chunks: Vec<Chunk>,
    owner: Option<NonZeroU64>,
    recalled: HashSet<NonZeroU64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Timeline<'a> {
    id: i64,
    start_ms: u64,
    end_ms: u64,
    danmaku: &'a [Comment],
    style: Style,
    caption_scale: u16,
    caption_style: CaptionStyle,
    subtitles: Vec<Subtitle>,
}

#[derive(Clone)]
pub struct Display {
    pub settings: Comments,
    pub cloud: Option<Arc<crate::comments::cloud::CloudRules>>,
    pub fullscreen: bool,
    pub advanced: bool,
    pub offset_ms: i32,
    pub caption_scale: u16,
    pub caption_style: CaptionStyle,
}

pub struct Frame {
    pub json: String,
    pub comments: Arc<[Comment]>,
    pub captions: usize,
    pub refresh_ms: u64,
}

impl Window {
    pub fn at(position: u64) -> Self {
        Self {
            start_ms: position.saturating_sub(HISTORY_MS),
            end_ms: position.saturating_add(60_000),
            chunks: Vec::new(),
            owner: None,
            recalled: HashSet::new(),
        }
    }

    pub fn with_recalled(&self, id: NonZeroU64) -> Self {
        let mut recalled = self.recalled.clone();
        recalled.insert(id);
        Self {
            start_ms: self.start_ms,
            end_ms: self.end_ms,
            chunks: self
                .chunks
                .iter()
                .map(|c| Chunk {
                    data: c.data.clone(),
                    range: c.range.clone(),
                })
                .collect(),
            owner: self.owner,
            recalled,
        }
    }

    pub fn covers(&self, position: u64) -> bool {
        self.start_ms <= position && position < self.end_ms
    }

    pub fn frame(
        &self,
        id: i64,
        position: u64,
        captions: Option<&Captions>,
        display: Display,
    ) -> Result<Frame, String> {
        let Display {
            offset_ms,
            settings,
            cloud,
            fullscreen,
            advanced,
            caption_scale,
            caption_style,
        } = display;
        let start_ms = position.saturating_sub(10_000);
        let end_ms = position.saturating_add(60_000);
        let mut subtitles =
            captions.map_or_else(Vec::new, |c| c.window(start_ms, end_ms, offset_ms));
        // Dense karaoke or malformed input may fill the platform budget
        // within the look-behind. Prioritize the actual playback position.
        if let Some(captions) = captions
            && subtitles.len() == crate::captions::MAX_WINDOW
            && subtitles.last().is_some_and(|c| c.end_ms <= position)
        {
            subtitles = captions.window(position, end_ms, offset_ms);
        }
        let mut refresh_ms = position.saturating_add(45_000);
        if subtitles.len() == crate::captions::MAX_WINDOW
            && let Some(last) = subtitles.last()
        {
            refresh_ms = refresh_ms.min(
                last.end_ms
                    .saturating_sub(1_000)
                    .max(position.saturating_add(1)),
            );
        }
        let danmaku = if self.covers(position) {
            self.display_comments(&settings, cloud.as_deref(), advanced)
        } else {
            Vec::new()
        };
        let mut timeline = Timeline {
            id,
            start_ms: start_ms.min(self.start_ms),
            end_ms,
            danmaku: &danmaku,
            style: Style::new(&settings, fullscreen),
            caption_scale,
            caption_style,
            subtitles,
        };
        let encode = |timeline: &Timeline<'_>| {
            serde_json::to_string(timeline).map_err(|_| "无法生成字幕时间轴")
        };
        let mut json = encode(&timeline)?;
        // Keep both native overlay decoders within one MiB even for text
        // that expands during JSON escaping. The reader keeps full lines.
        if json.len() > 1 << 20 {
            for cue in &mut timeline.subtitles {
                if let Some((at, _)) = cue.text.char_indices().nth(180) {
                    cue.text.truncate(at);
                }
            }
            json = encode(&timeline)?;
        }
        if json.len() > 1 << 20 {
            return Err("字幕窗口过大".into());
        }
        Ok(Frame {
            json,
            captions: timeline.subtitles.len(),
            comments: danmaku.into(),
            refresh_ms,
        })
    }
}

enum Origin {
    Network {
        bvid: Bvid,
        cid: NonZeroU64,
    },
    Offline {
        queue: crate::downloads::Downloads,
        key: app_core::offline::Key,
        comments: Option<Arc<[Danmaku]>>,
    },
}

pub struct OverlayLoader {
    origin: Origin,
    segments: VecDeque<(u64, Arc<[Danmaku]>)>,
    sent: Vec<Danmaku>,
    recalled: HashSet<NonZeroU64>,
}

impl OverlayLoader {
    pub fn new(bvid: Bvid, cid: NonZeroU64) -> Self {
        Self {
            origin: Origin::Network { bvid, cid },
            segments: VecDeque::new(),
            sent: Vec::new(),
            recalled: HashSet::new(),
        }
    }

    pub fn local(queue: crate::downloads::Downloads, local: &crate::catalog::Local) -> Self {
        Self {
            origin: Origin::Offline {
                queue,
                key: local.key.clone(),
                comments: None,
            },
            segments: VecDeque::new(),
            sent: Vec::new(),
            recalled: HashSet::new(),
        }
    }

    pub fn recall(&mut self, id: NonZeroU64) {
        self.recalled.insert(id);
        self.sent.retain(|row| row.id != id);
    }

    pub fn record_sent(&mut self, row: Danmaku) {
        self.recalled.remove(&row.id);
        if !self.sent.iter().any(|existing| existing.id == row.id) {
            self.sent.push(row);
            self.sent.sort_by_key(|c| (c.position, c.id));
        }
    }

    pub fn window(&mut self, app: &Application, position_ms: u64) -> Result<Window, String> {
        let mut timeline = Window::at(position_ms);
        timeline.recalled = self.recalled.clone();
        if let Some(Identity::Saved(id)) = app
            .accounts()
            .ok()
            .and_then(|accounts| accounts.selected(Purpose::Main).ok())
        {
            timeline.owner = Some(id);
        }
        let (bvid, cid) = match &mut self.origin {
            Origin::Offline {
                queue,
                key,
                comments,
                ..
            } => {
                let items = comments.get_or_insert_with(|| {
                    queue
                        .danmaku(key)
                        .map(|segment| normalize(segment, None, 72_000))
                        .unwrap_or_default()
                });
                extend_window(&mut timeline, items);
                return Ok(timeline);
            }
            Origin::Network { bvid, cid, .. } => (bvid, *cid),
        };
        let first = timeline.start_ms.saturating_sub(5000) / 360_000 + 1;
        let last = (timeline.end_ms - 1) / 360_000 + 1;
        for index in first..=last {
            if let Some((_, items)) = self.segments.iter().find(|(cached, _)| *cached == index) {
                extend_window(&mut timeline, items);
                continue;
            }
            let account = app.playback_account().map_err(|e| e.to_string())?;
            let result = app
                .danmaku()
                .danmaku_segment(bvid, cid, index, account.cookie.as_ref());
            let items = match result {
                Ok(Some(segment)) => normalize(segment, Some(index), 360 * CANDIDATES_PER_SECOND),
                Ok(None) => Arc::from([]),
                Err(_) if !timeline.chunks.is_empty() => {
                    continue;
                }
                Err(error) => return Err(error.to_string()),
            };
            extend_window(&mut timeline, &items);
            if self.segments.len() == 2 {
                self.segments.pop_front();
            }
            self.segments.push_back((index, items));
        }
        if !self.sent.is_empty() {
            let sent: Arc<[Danmaku]> = self.sent.clone().into();
            extend_window(&mut timeline, &sent);
        }
        Ok(timeline)
    }
}

fn normalize(mut segment: Segment, index: Option<u64>, limit: usize) -> Arc<[Danmaku]> {
    segment
        .comments
        .sort_by_key(|c| (c.position, std::cmp::Reverse(c.weight), c.id));
    let mut bucket = u64::MAX;
    let mut regular_count = 0;
    let mut advanced_count = 0;
    segment
        .comments
        .into_iter()
        .filter(|row| {
            let is_advanced = matches!(row.mode, Mode::Advanced) && row.advanced.is_some();
            if !is_advanced
                && !matches!(
                    row.mode,
                    Mode::Scroll | Mode::Top | Mode::Bottom | Mode::Reverse
                )
            {
                return false;
            }
            let second = row.position.as_secs();
            if index.is_some_and(|n| second / 360 + 1 != n) {
                return false;
            }
            if second != bucket {
                bucket = second;
                regular_count = 0;
                advanced_count = 0;
            }
            if is_advanced {
                advanced_count += 1;
                advanced_count <= ADVANCED_CANDIDATES_PER_SECOND
            } else {
                regular_count += 1;
                regular_count <= CANDIDATES_PER_SECOND
            }
        })
        .take(limit)
        .collect()
}

fn extend_window(window: &mut Window, items: &Arc<[Danmaku]>) {
    let start = window.start_ms.saturating_sub(5000);
    let first = items.partition_point(|c| c.position.as_millis() < u128::from(start));
    let last = items.partition_point(|c| c.position.as_millis() < u128::from(window.end_ms));
    if first < last {
        window.chunks.push(Chunk {
            data: items.clone(),
            range: first..last,
        });
    }
}

impl Window {
    fn display_comments(
        &self,
        settings: &Comments,
        cloud: Option<&crate::comments::cloud::CloudRules>,
        allow_advanced: bool,
    ) -> Vec<Comment> {
        let prefs = settings.prefs();
        let rows = self
            .chunks
            .iter()
            .flat_map(|chunk| &chunk.data[chunk.range.clone()])
            .filter(|row| !self.recalled.contains(&row.id));
        let cloud =
            cloud.filter(|rules| settings.sync_rules() && Some(rules.data.owner) == self.owner);
        let cues = settings.filter().select_with_cloud(
            rows,
            prefs,
            self.owner.map(UserHash::from_uid),
            cloud,
        );
        let mut second = u64::MAX;
        let mut count = 0;
        let mut regular_total = 0;
        let mut advanced_total = 0;
        cues.into_iter()
            .filter_map(|group| {
                let row = group.row;
                let time_ms = u64::try_from(row.position.as_millis()).ok()?;
                if row.mode == Mode::Advanced {
                    if !allow_advanced || advanced_total >= MAX_ADVANCED {
                        return None;
                    }
                    let motion = row.advanced.as_deref()?;
                    let payload = AdvancedPayload::from_row(row, motion)?;
                    if time_ms.saturating_add(payload.duration_ms) <= self.start_ms {
                        return None;
                    }
                    advanced_total += 1;
                    let text: String = row.display_text().chars().take(240).collect();
                    if text.is_empty() {
                        return None;
                    }
                    return Some(Comment {
                        id: row.id,
                        time_ms,
                        mode: "advanced",
                        text,
                        color: row.color & 0xffffff,
                        own: group.own,
                        advanced: Some(payload),
                    });
                }
                if regular_total >= MAX_REGULAR || time_ms < self.start_ms {
                    return None;
                }
                let mode = match row.mode {
                    Mode::Top | Mode::Bottom if prefs.fixed_to_scroll => "scroll",
                    Mode::Top => "top",
                    Mode::Bottom => "bottom",
                    Mode::Reverse => "reverse",
                    Mode::Scroll => "scroll",
                    _ => return None,
                };
                if time_ms / 1000 != second {
                    second = time_ms / 1000;
                    count = 0;
                }
                if count >= ADMITTED_PER_SECOND {
                    return None;
                }
                count += 1;
                regular_total += 1;
                let mut text: String = row.display_text().chars().take(120).collect();
                if group.count > 1 {
                    text.push_str(&format!("  ×{}", group.count));
                }
                Some(Comment {
                    id: row.id,
                    time_ms,
                    mode,
                    text,
                    color: row.color & 0xffffff,
                    own: group.own,
                    advanced: None,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::{Control, Rule};
    use std::time::Duration;

    fn row(id: u64, ms: u64, text: &str) -> Danmaku {
        Danmaku {
            id: NonZeroU64::new(id).unwrap(),
            position: Duration::from_millis(ms),
            mode: Mode::Scroll,
            font_size: None,
            color: 0xffffff,
            colorful: false,
            likes: 0,
            user_hash: None,
            text: text.into(),
            advanced: None,
            picture: None,
            weight: 1,
        }
    }
    fn rows(items: Vec<Danmaku>, segment: u64) -> Arc<[Danmaku]> {
        normalize(
            Segment {
                closed: false,
                comments: items,
            },
            Some(segment),
            360 * CANDIDATES_PER_SECOND,
        )
    }

    #[test]
    fn adjacent_segments_merge_once_and_changes_reuse_the_same_input() {
        let before = rows(vec![row(2, 360000, "overlap"), row(1, 359999, "same")], 1);
        let after = rows(
            vec![
                row(2, 360000, "same"),
                row(3, 365000, "same"),
                row(4, 420000, "outside"),
            ],
            2,
        );
        let mut window = Window::at(360000);
        extend_window(&mut window, &before);
        extend_window(&mut window, &after);
        let mut config = Comments::default();
        assert_eq!(window.display_comments(&config, None, true).len(), 3);
        Control::Merge.apply(&mut config, 1);
        let selected = window.display_comments(&config, None, true);
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].text, "same  ×2");
        assert_eq!(selected[1].time_ms, 365000);
        config
            .edit_rule(None, Some(Rule::Keyword("same".into())))
            .unwrap();
        assert!(window.display_comments(&config, None, true).is_empty());
        config.edit_rule(Some(0), None).unwrap();
        assert_eq!(window.display_comments(&config, None, true).len(), 2);
        assert_eq!(Arc::strong_count(&before), 2);
    }

    #[test]
    fn cloud_rules_are_applied_before_merge_and_never_cross_account_boundaries() {
        use crate::comments::cloud::CloudRules;
        use app_core::danmaku::{AccountRule, BlockRule, BlockRules};
        let uid = NonZeroU64::MIN;
        let hidden = UserHash::new(100);
        let mut user = row(4, 4, "by user");
        user.user_hash = Some(hidden);
        let mut window = Window::at(0);
        window.owner = Some(uid);
        extend_window(
            &mut window,
            &rows(
                vec![
                    row(1, 1, "LOCAL"),
                    row(2, 2, "Spoiler"),
                    row(3, 3, "kept"),
                    user,
                ],
                1,
            ),
        );
        let mut settings = Comments::default();
        settings
            .edit_rule(None, Some(Rule::Keyword("LOCAL".into())))
            .unwrap();
        let rules = CloudRules::compile(BlockRules {
            owner: uid,
            rules: [
                BlockRule::Regex("/spoiler/i".into()),
                BlockRule::User(hidden),
            ]
            .map(|value| AccountRule { id: None, value })
            .into(),
            synced_at: std::time::SystemTime::now(),
            valid_for: std::time::Duration::from_secs(30),
        });
        assert_eq!(
            window.display_comments(&settings, Some(&rules), true).len(),
            3
        );
        settings.set_sync_rules(true);
        let result = window.display_comments(&settings, Some(&rules), true);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].text, "kept");
        window.owner = NonZeroU64::new(2);
        assert_eq!(
            window.display_comments(&settings, Some(&rules), true).len(),
            3
        );
        window.owner = None;
        assert_eq!(
            window.display_comments(&settings, Some(&rules), true).len(),
            3
        );
    }

    #[test]
    fn filtering_before_admission_and_conversion_do_not_leak_private_fields() {
        let mut items: Vec<_> = (1..=20).map(|n| row(n, n, "hidden")).collect();
        let mut own = row(21, 25, "visible");
        let uid = NonZeroU64::new(123456789).unwrap();
        own.user_hash = Some(UserHash::from_uid(uid));
        own.mode = Mode::Top;
        items.push(own);
        let mut window = Window::at(0);
        window.owner = Some(uid);
        extend_window(&mut window, &rows(items, 1));
        let mut settings = Comments::default();
        assert_eq!(window.display_comments(&settings, None, true).len(), 8);
        settings
            .edit_rule(None, Some(Rule::Regex("^hid".into())))
            .unwrap();
        Control::Convert.apply(&mut settings, 1);
        Control::Opacity.apply(&mut settings, 1);
        let frame = window
            .frame(
                1,
                0,
                None,
                Display {
                    settings: settings.clone(),
                    cloud: None,
                    fullscreen: false,
                    advanced: true,
                    offset_ms: 0,
                    caption_scale: 100,
                    caption_style: Default::default(),
                },
            )
            .unwrap();
        assert_eq!(frame.comments.len(), 1);
        assert_eq!(frame.comments[0].time_ms, 25);
        assert_eq!(frame.comments[0].text, "visible");
        assert_eq!(frame.comments[0].mode, "scroll");
        assert!(!frame.json.contains("123456789") && !frame.json.contains("hid"));
        let data: serde_json::Value = serde_json::from_str(&frame.json).unwrap();
        assert_eq!(data["style"]["opacity"], 40);
        assert_eq!(data["style"]["scrollMs"], 7000);
        assert_eq!(data["danmaku"][0]["mode"], "scroll");
        assert_eq!(data["danmaku"][0]["own"], true);
        assert!(data["danmaku"][0].get("advanced").is_none());
        Control::Top.apply(&mut settings, 1);
        assert!(window.display_comments(&settings, None, true).is_empty());
    }

    #[test]
    fn advanced_danmaku_preserves_mode7_fields_and_respects_block_and_gating() {
        use app_core::danmaku::{Layer, Polyline};
        use std::num::NonZeroU32;
        let line_motion = Advanced {
            layer: Layer {
                segment: 1,
                order: 7,
            },
            text: "第一行\n第二行".into(),
            family: Some("SimHei".into()),
            trajectory: Trajectory::Line {
                from: [Coordinate::Relative(0.2), Coordinate::Absolute(40.)],
                to: [Coordinate::Relative(0.85), Coordinate::Absolute(200.)],
            },
            alpha: (0.25, 1.0),
            duration: 4.5,
            travel: 1.5,
            delay: 0.5,
            ease_in: true,
            outline: false,
            rotation: 45.,
            horizontal_scale: 0.5,
        };
        let path_motion = Advanced {
            layer: Layer {
                segment: 1,
                order: 8,
            },
            text: "轨迹".into(),
            family: None,
            trajectory: Trajectory::Path(
                Polyline::new([[10., 20.], [110., 20.], [110., 120.]]).unwrap(),
            ),
            alpha: (1.0, 0.0),
            duration: 3.0,
            travel: 2.0,
            delay: 0.0,
            ease_in: false,
            outline: true,
            rotation: 0.,
            horizontal_scale: 1.0,
        };
        let mut first = row(10, 1000, "raw");
        first.mode = Mode::Advanced;
        first.font_size = NonZeroU32::new(48);
        first.color = 0x123456;
        first.advanced = Some(Arc::new(line_motion));
        let mut second = row(11, 1000, "raw2");
        second.mode = Mode::Advanced;
        second.advanced = Some(Arc::new(path_motion));
        let mut malformed = row(12, 1000, "broken");
        malformed.mode = Mode::Advanced;
        let normal = row(13, 1000, "普通");

        let mut window = Window::at(1000);
        extend_window(
            &mut window,
            &rows(vec![first, second, malformed, normal], 1),
        );
        let mut settings = Comments::default();

        let enabled_frame = window
            .frame(
                1,
                1000,
                None,
                Display {
                    settings: settings.clone(),
                    cloud: None,
                    fullscreen: false,
                    advanced: true,
                    offset_ms: 0,
                    caption_scale: 100,
                    caption_style: Default::default(),
                },
            )
            .unwrap();
        assert_eq!(enabled_frame.comments.len(), 3);
        let data: serde_json::Value = serde_json::from_str(&enabled_frame.json).unwrap();
        let list = data["danmaku"].as_array().unwrap();
        let adv0 = list.iter().find(|v| v["text"] == "第一行\n第二行").unwrap();
        assert_eq!(adv0["mode"], "advanced");
        assert_eq!(adv0["color"], 0x123456);
        assert_eq!(adv0["advanced"]["durationMs"], 4500);
        assert_eq!(adv0["advanced"]["travelMs"], 1500);
        assert_eq!(adv0["advanced"]["delayMs"], 500);
        assert_eq!(adv0["advanced"]["alphaStart"], 0.25);
        assert_eq!(adv0["advanced"]["alphaEnd"], 1.0);
        assert_eq!(adv0["advanced"]["easeIn"], true);
        assert_eq!(adv0["advanced"]["outline"], false);
        assert_eq!(adv0["advanced"]["rotateZ"], 45.0);
        assert_eq!(adv0["advanced"]["horizontalScale"], 0.5);
        assert_eq!(adv0["advanced"]["fontSize"], 48);
        assert_eq!(adv0["advanced"]["family"], "SimHei");
        assert_eq!(adv0["advanced"]["layerSegment"], 1);
        assert_eq!(adv0["advanced"]["layerOrder"], 7);
        assert_eq!(adv0["advanced"]["trajectory"]["kind"], "line");
        assert_eq!(adv0["advanced"]["trajectory"]["fromXRel"], true);
        assert_eq!(adv0["advanced"]["trajectory"]["fromYRel"], false);

        let adv1 = list.iter().find(|v| v["text"] == "轨迹").unwrap();
        assert_eq!(adv1["advanced"]["trajectory"]["kind"], "path");
        assert_eq!(
            adv1["advanced"]["trajectory"]["points"],
            serde_json::json!([[10.0, 20.0], [110.0, 20.0], [110.0, 120.0]])
        );

        let reg = list.iter().find(|v| v["text"] == "普通").unwrap();
        assert_eq!(reg["mode"], "scroll");
        assert!(reg.get("advanced").is_none());

        let gated = window.display_comments(&settings, None, false);
        assert_eq!(gated.len(), 1);
        assert_eq!(gated[0].mode, "scroll");

        Control::Advanced.apply(&mut settings, 1);
        let blocked = window.display_comments(&settings, None, true);
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0].mode, "scroll");
    }
}
