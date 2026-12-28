//! Compact values on video cards and in library and player controls.
use std::{borrow::Cow, time::Duration};
use app_core::list::Progress;
use app_core::pgc_browse::{BrowseKind, FollowedSeason};
use chrono::{DateTime, Datelike, Local};

pub fn search_matches(word: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    word.to_ascii_lowercase()
        .match_indices(&query.to_ascii_lowercase())
        .map(|(start, matched)| start..start + matched.len())
        .collect()
}

pub fn episode_unit(kind: BrowseKind) -> &'static str {
    match kind {
        BrowseKind::Anime => "话",
        BrowseKind::Film => "集",
    }
}

pub fn compact_follow_details(item: &FollowedSeason, kind: BrowseKind) -> String {
    let unit = episode_unit(kind);
    if item.is_complete() {
        return "已看完".into();
    }
    match (item.position(), item.total) {
        (Some(position), Some(total)) => {
            format!("第{}{unit} / 共{total}{unit}", position.episode)
        }
        (Some(position), None) => format!("第{}{unit}", position.episode),
        (None, Some(total)) => format!("共{total}{unit}"),
        (None, None) => String::new(),
    }
}

pub fn compact_pgc_details(details: &[String], kind: BrowseKind) -> String {
    if let [detail] = details
        && !detail.contains(" · ")
    {
        return compact_pgc_detail(detail, kind).into_owned();
    }
    details
        .iter()
        .flat_map(|detail| detail.split(" · "))
        .map(|detail| compact_pgc_detail(detail, kind))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn compact_pgc_detail(detail: &str, kind: BrowseKind) -> Cow<'_, str> {
    if kind == BrowseKind::Film
        && let Some((year, date)) = detail.strip_suffix("上映").and_then(|date| date.split_once('年'))
        && year.len() == 4
        && year.bytes().all(|digit| digit.is_ascii_digit())
        && (date.is_empty()
            || date
                .strip_suffix('日')
                .and_then(|date| date.split_once('月'))
                .is_some_and(|(month, day)| {
                    month.parse::<u8>().is_ok_and(|month| (1..=12).contains(&month))
                        && day.parse::<u8>().is_ok_and(|day| (1..=31).contains(&day))
                }))
    {
        return Cow::Borrowed(year);
    }
    if let Some(count) = detail.strip_suffix("次播放")
        && count.chars().next().is_some_and(|first| first.is_ascii_digit())
        && count
            .chars()
            .all(|digit| digit.is_ascii_digit() || matches!(digit, '.' | ',' | '万' | '亿'))
    {
        return Cow::Owned(format!("{count}播放"));
    }
    Cow::Borrowed(detail)
}

pub fn published_label(date: DateTime<Local>, now: DateTime<Local>) -> String {
    let age = now.signed_duration_since(date);
    match age.num_seconds() {
        0..60 => "刚刚".into(),
        60..3600 => format!("{}分钟前", age.num_minutes()),
        3600..86400 => format!("{}小时前", age.num_hours()),
        _ if date.year() == now.year() => date.format("%m-%d").to_string(),
        _ => date.format("%Y-%m-%d").to_string(),
    }
}

pub fn partial_source(available: Duration, total: Duration) -> String {
    let time = |d: Duration| clock(d.as_secs_f64().round() as u64);
    format!("片源 {} / 标注 {} · 不记进度", time(available), time(total))
}

pub fn clock(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = seconds / 60 % 60;
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

pub fn history_viewed(at: DateTime<Local>, today: chrono::NaiveDate, grid: bool) -> String {
    let date = at.date_naive();
    let format = if date == today {
        if grid { "今天 %H:%M" } else { "%H:%M" }
    } else if Some(date) == today.pred_opt() {
        if grid { "昨天 %H:%M" } else { "%H:%M" }
    } else {
        "%Y-%m-%d %H:%M"
    };
    at.format(format).to_string()
}

pub fn history_duration(duration: Option<Duration>, progress: Option<Progress>) -> Option<String> {
    let total = duration.filter(|time| !time.is_zero())?;
    let elapsed = match progress {
        Some(Progress::Completed) => total,
        Some(Progress::Elapsed(elapsed)) => elapsed.min(total),
        None => return Some(clock(total.as_secs())),
    };
    Some(format!("{}/{}", clock(elapsed.as_secs()), clock(total.as_secs())))
}

pub fn format_time(position: f64) -> String {
    let millis = (position.max(0.) * 1000.).round() as u64;
    let clock = clock(millis / 1000);
    let fraction = millis % 1000;
    if fraction == 0 {
        clock
    } else {
        format!("{clock}.{fraction:03}").trim_end_matches('0').to_owned()
    }
}

pub fn parse_time(value: &str) -> Option<f64> {
    let mut parts = value.trim().split([':', '：']).rev();
    let digits = parts.next()?.trim_start();
    let seconds = digits.parse::<f64>().ok()?;
    let Some(minutes) = parts.next() else {
        return (seconds.is_finite() && seconds >= 0.).then_some(seconds);
    };
    // A keyboard can insert a space after punctuation or reorder an
    // edit to "1：.02375". Require seconds before the decimal in a clock.
    if !digits.starts_with(|c: char| c.is_ascii_digit()) || !(0. ..60.).contains(&seconds) {
        return None;
    }
    let minutes = minutes.trim().parse::<u64>().ok()?;
    let hours = match parts.next() {
        Some(hours) if minutes < 60 => hours.trim().parse::<u64>().ok()?,
        Some(_) => return None,
        None => 0,
    };
    parts
        .next()
        .is_none()
        .then_some(hours as f64 * 3600. + minutes as f64 * 60. + seconds)
}

/// Interpret a user-entered position within a known playable interval.
pub fn seek_position(value: &str, duration: f64) -> Result<f64, &'static str> {
    let position = parse_time(value).ok_or("请输入秒数或时:分:秒，例如 1:23.5。")?;
    if !duration.is_finite() || duration <= 0. {
        return Err("当前无法确定播放时长。");
    }
    if position > duration {
        return Err("时间超过了播放时长。");
    }
    Ok(position)
}

pub fn abbreviated_count(count: u64) -> String {
    const WAN: u64 = 10_000;
    const YI: u64 = WAN * WAN;

    if count < WAN {
        return count.to_string();
    }
    let (step, unit) = if count >= YI - WAN / 20 {
        (YI / 10, "亿")
    } else {
        (WAN / 10, "万")
    };
    let tenths = count / step + u64::from(count % step >= step / 2);
    let whole = tenths / 10;
    match tenths % 10 {
        0 => format!("{whole}{unit}"),
        digit => format!("{whole}.{digit}{unit}"),
    }
}

pub fn format_bytes(value: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = KIB * 1024;
    const GIB: u64 = MIB * 1024;
    if value >= GIB {
        format!("{:.2} GiB", value as f64 / GIB as f64)
    } else if value >= MIB {
        format!("{:.1} MiB", value as f64 / MIB as f64)
    } else if value >= KIB {
        format!("{:.1} KiB", value as f64 / KIB as f64)
    } else {
        format!("{value} B")
    }
}

pub fn grouped_count(count: u64) -> String {
    let digits = count.to_string();
    let mut grouped = String::with_capacity(digits.len() + (digits.len() - 1) / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_highlights_repeated_matches_at_utf8_boundaries() {
        let word = "听绿光Live和绿光LIVE";
        let hits = search_matches(word, "绿光live");
        assert_eq!(
            hits.into_iter().map(|range| &word[range]).collect::<Vec<_>>(),
            ["绿光Live", "绿光LIVE"]
        );
        assert!(search_matches(word, "").is_empty());
    }

    #[test]
    fn parses_seconds_and_clock_values_to_the_same_time() {
        assert_eq!(parse_time("62.25"), Some(62.25));
        assert_eq!(parse_time("1:02.25"), Some(62.25));
        assert_eq!(parse_time("1: 02.375"), Some(62.375));
        assert_eq!(parse_time("0： 1： 02.375"), Some(62.375));
        assert_eq!(parse_time("1: .02375"), None);
        assert_eq!(parse_time("1：.02375"), None);
        assert_eq!(parse_time(".5"), Some(0.5));
        assert_eq!(parse_time("1:0 2.375"), None);
        assert_eq!(parse_time("1:01:02.25"), Some(3662.25));
        assert_eq!(parse_time(&format_time(59.9999)), Some(60.));
        assert_eq!(parse_time("0:60"), None);
        assert_eq!(parse_time("NaN"), None);
    }

    #[test]
    fn seek_entry_respects_the_current_media_limit() {
        assert_eq!(seek_position(" 0:59.875 ", 59.875), Ok(59.875));
        assert!(seek_position("60", 59.875).is_err());
        assert!(seek_position("2:60:00", 4.0 * 3600.).is_err());
        assert!(seek_position("-1", 62.).is_err());
        assert!(seek_position("1", f64::NAN).is_err());
    }

    #[test]
    fn partial_source_shows_nearest_seconds_and_preserves_hours() {
        let label = partial_source(Duration::from_millis(814998), Duration::from_secs(4500));
        assert_eq!(label, "片源 13:35 / 标注 1:15:00 · 不记进度");
    }

    #[test]
    fn elapsed_time_switches_to_hours_at_the_exact_boundary() {
        assert_eq!(clock(0), "00:00");
        assert_eq!(clock(3599), "59:59");
        assert_eq!(clock(3600), "1:00:00");
        assert_eq!(clock(90_000), "25:00:00");
    }

    #[test]
    fn counts_round_to_one_decimal_and_omit_trailing_zeroes() {
        for (count, expected) in [
            (0, "0"),
            (9_999, "9999"),
            (10_000, "1万"),
            (10_001, "1万"),
            (10_500, "1.1万"),
            (484_410, "48.4万"),
            (55_134_000, "5513.4万"),
            (99_999_499, "9999.9万"),
            (99_999_500, "1亿"),
            (100_000_000, "1亿"),
            (123_000_000, "1.2亿"),
        ] {
            assert_eq!(abbreviated_count(count), expected, "{count}");
        }
        assert_eq!(grouped_count(123_456_789), "123,456,789");
        assert_eq!(format_bytes(2048), "2.0 KiB");
        assert_eq!(format_bytes(1 << 20), "1.0 MiB");
        assert_eq!(format_bytes(1 << 30), "1.00 GiB");
    }
}
