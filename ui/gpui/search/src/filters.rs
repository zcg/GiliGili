use chrono::{Local, NaiveDate};

use gpui_kit::{
    Anchor, App, Context, Entity, Rems, Subscription, Window,
    component::{
        Sizable,
        calendar::Date,
        date_picker::{DatePicker, DatePickerEvent, DatePickerState},
        menu::{DropdownMenu, PopupMenuItem},
    },
    div,
    prelude::*,
    px, rems,
};

use app_core::search::UserSort as UserSortOrder;
use app_core::search::{
    ArticleRegion, Category, ContentSort, Filters, PublishedRange, UserKind, VideoDuration, VideoRegion,
};

use ui_kit::ui::browse::{FilterBar, FilterSelection, filter_select, reset_filters, sort_select};

use super::SearchView;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Default,
    Sort(ContentSort),
    Duration(VideoDuration),
    VideoZone(VideoRegion),
    Recent(u64),
    DateRange,
    UserType(UserKind),
    UserSort(UserSortOrder),
    ArticleZone(ArticleRegion),
}

use Choice::*;

#[derive(Clone, Copy)]
enum Options {
    Static(&'static [(&'static str, Choice)]),
    Duration,
    VideoZone,
    UserType,
    UserSort,
    ArticleZone,
}

impl Options {
    fn placeholder(self) -> &'static str {
        match self {
            Self::Static(choices) => choices[0].0,
            Self::Duration => "全部时长",
            Self::VideoZone | Self::ArticleZone => "全部分区",
            Self::UserType => "全部用户",
            Self::UserSort => "默认排序",
        }
    }

    fn selected_label(self, selected: Choice) -> Option<&'static str> {
        if selected == Default {
            return None;
        }
        match (self, selected) {
            (Self::Static(choices), _) => choices
                .iter()
                .find_map(|&(title, choice)| (choice == selected).then_some(title)),
            (Self::Duration, Duration(value)) => Some(value.label()),
            (Self::VideoZone, VideoZone(value)) => Some(value.label()),
            (Self::UserType, UserType(value)) => Some(value.label()),
            (Self::UserSort, UserSort(value)) => Some(value.label()),
            (Self::ArticleZone, ArticleZone(value)) => Some(value.label()),
            _ => None,
        }
    }

    fn entries(self) -> Vec<(&'static str, Choice)> {
        let mut items = Vec::new();
        match self {
            Self::Static(choices) => items.extend_from_slice(choices),
            Self::Duration => {
                items.push((self.placeholder(), Default));
                items.extend(VideoDuration::ALL.into_iter().map(|v| (v.label(), Duration(v))));
            }
            Self::VideoZone => {
                items.push((self.placeholder(), Default));
                items.extend(VideoRegion::ALL.into_iter().map(|v| (v.label(), VideoZone(v))));
            }
            Self::UserType => {
                items.push((self.placeholder(), Default));
                items.extend(UserKind::ALL.into_iter().map(|v| (v.label(), UserType(v))));
            }
            Self::UserSort => {
                items.push((self.placeholder(), Default));
                items.extend(UserSortOrder::ALL.into_iter().map(|v| (v.label(), UserSort(v))));
            }
            Self::ArticleZone => {
                items.push((self.placeholder(), Default));
                items.extend(ArticleRegion::ALL.into_iter().map(|v| (v.label(), ArticleZone(v))));
            }
        }
        items
    }

    fn has_date_range(self) -> bool {
        matches!(self, Self::Static(choices) if choices.iter().any(|(_, option)| *option == DateRange))
    }
}

#[derive(Clone, Copy)]
enum Control {
    Filter(&'static str),
    Sort,
}

const FILTERS: &[(Category, Control, Options)] = &[
    (
        Category::All,
        Control::Sort,
        Options::Static(&[
            ("默认排序", Default),
            ("播放量", Sort(ContentSort::Views)),
            ("发布时间", Sort(ContentSort::Published)),
            ("弹幕量", Sort(ContentSort::Danmaku)),
            ("收藏量", Sort(ContentSort::Favorites)),
            ("评论量", Sort(ContentSort::Comments)),
        ]),
    ),
    (Category::All, Control::Filter("视频时长"), Options::Duration),
    (Category::All, Control::Filter("视频分区"), Options::VideoZone),
    (
        Category::All,
        Control::Filter("发布时间"),
        Options::Static(&[
            ("全部日期", Default),
            ("最近一天", Recent(1)),
            ("最近一周", Recent(7)),
            ("最近半年", Recent(180)),
            ("自定义日期", DateRange),
        ]),
    ),
    (Category::User, Control::Filter("用户类型"), Options::UserType),
    (Category::User, Control::Sort, Options::UserSort),
    (Category::Article, Control::Filter("专栏分区"), Options::ArticleZone),
    (
        Category::Article,
        Control::Sort,
        Options::Static(&[
            ("综合排序", Default),
            ("最新发布", Sort(ContentSort::Published)),
            ("最多点击", Sort(ContentSort::Views)),
            ("最多喜欢", Sort(ContentSort::Likes)),
            ("最多评论", Sort(ContentSort::Comments)),
        ]),
    ),
];

pub(super) struct SearchFilters {
    selected: [Choice; FILTERS.len()],
    dates: Entity<DatePickerState>,
    _dates_subscription: Subscription,
}

#[derive(Clone)]
pub(super) struct FilterVisit {
    selected: [Choice; FILTERS.len()],
    dates: Date,
}

impl SearchFilters {
    pub(super) const TAB_WIDTH: Rems = rems(22.);
    const DATE_WIDTH: Rems = rems(14.);

    pub(super) fn visit(&self, cx: &App) -> FilterVisit {
        FilterVisit {
            selected: self.selected,
            dates: self.dates.read(cx).date(),
        }
    }

    pub(super) fn restore(&mut self, visit: FilterVisit, window: &mut Window, cx: &mut App) {
        self.selected = visit.selected;
        self.dates
            .update(cx, |dates, cx| dates.set_date(visit.dates, window, cx));
    }

    pub(super) fn new(window: &mut Window, cx: &mut Context<SearchView>) -> Self {
        let dates = cx.new(|cx| DatePickerState::range(window, cx));
        let dates_subscription =
            cx.subscribe_in(&dates, window, |view, _, DatePickerEvent::Change(date), _, cx| {
                if date.start().is_none() && date.end().is_none() {
                    for choice in &mut view.filters.selected {
                        if *choice == DateRange {
                            *choice = Default;
                        }
                    }
                }
                view.reload_results(cx);
            });
        Self {
            selected: [Default; FILTERS.len()],
            dates,
            _dates_subscription: dates_subscription,
        }
    }

    pub(super) fn available(category: Category) -> bool {
        FILTERS.iter().any(|(group, _, _)| *group == category)
    }

    fn has_changes(&self, category: Category) -> bool {
        FILTERS
            .iter()
            .zip(self.selected)
            .any(|((group, _, _), choice)| *group == category && choice != Default)
    }

    pub(super) fn inline_width(&self, category: Category) -> Rems {
        let controls = match category {
            Category::All => 28.,
            Category::User => 19.,
            Category::Article => 16.,
            _ => 0.,
        };
        let reset = if self.has_changes(category) { 4. } else { 0. };
        let date = if category == Category::All && self.selected.contains(&DateRange) {
            Self::DATE_WIDTH + rems(0.5)
        } else {
            rems(0.)
        };
        Self::TAB_WIDTH + rems(controls + reset) + date
    }

    fn reset(&mut self, category: Category, window: &mut Window, cx: &mut App) {
        for ((group, _, options), choice) in FILTERS.iter().zip(&mut self.selected) {
            if *group == category {
                *choice = Default;
                if options.has_date_range() {
                    self.dates.update(cx, |dates, cx| {
                        dates.set_date(Date::Range(None, None), window, cx);
                    });
                }
            }
        }
    }

    pub(super) fn read(&self, category: Category, cx: &App) -> Result<Filters, &'static str> {
        let mut filters = Filters::default();
        for ((group, _, _), choice) in FILTERS.iter().zip(self.selected) {
            if *group != category {
                continue;
            }
            match choice {
                Default => {}
                Sort(order) => filters.order = Some(order),
                Duration(duration) => filters.duration = Some(duration),
                VideoZone(zone) => filters.video_region = Some(zone),
                Recent(days) => {
                    filters.published = Some(
                        PublishedRange::recent_local_days(Local::now(), days).ok_or("系统日期无效。")?,
                    );
                }
                DateRange => {
                    filters.published = Some(self.date_range(cx).ok_or("请选择完整的日期区间。")?);
                }
                UserSort(order) => filters.user_sort = Some(order),
                UserType(kind) => filters.user_kind = Some(kind),
                ArticleZone(zone) => filters.article_region = Some(zone),
            }
        }
        Ok(filters)
    }

    fn date_range(&self, cx: &App) -> Option<PublishedRange> {
        let dates = self.dates.read(cx).date();
        let start = dates.start()?;
        let end = dates.end()?;
        let start = NaiveDate::from_ymd_opt(
            start.year().into(),
            start.month().try_into().ok()?,
            start.day().try_into().ok()?,
        )?;
        let end = NaiveDate::from_ymd_opt(
            end.year().into(),
            end.month().try_into().ok()?,
            end.day().try_into().ok()?,
        )?;
        PublishedRange::for_local_dates(start, end, &Local)
    }

    pub(super) fn render(
        &self,
        category: Category,
        palette: ui_kit::ui::Palette,
        cx: &Context<SearchView>,
    ) -> FilterBar {
        let mut row = FilterBar::wrapping();
        let mut sort = None;
        for (index, &(group, control, options)) in FILTERS.iter().enumerate() {
            if group != category {
                continue;
            }
            let selected = self.selected[index];
            let selection = FilterSelection::ValueOnly {
                placeholder: options.placeholder(),
                selected: options.selected_label(selected),
            };
            let id = ("search-filter", index);
            let button = match control {
                Control::Filter(label) => filter_select(id, selection, palette, cx)
                    .accessibility_label(format!("{label} · {}", selection.label())),
                Control::Sort => sort_select(id, &selection.label(), palette, cx),
            };
            let anchor = Anchor::TopCenter;
            let view = cx.weak_entity();
            let button = button.dropdown_menu_with_anchor(anchor, move |mut menu, _, _| {
                menu = menu.scrollable(true).max_h(px(288.));
                for (title, choice) in options.entries() {
                    let view = view.clone();
                    menu = menu.item(PopupMenuItem::new(title).checked(choice == selected).on_click(
                        move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| {
                                if view.category == group && view.filters.selected[index] != choice {
                                    view.filters.selected[index] = choice;
                                    view.reload_results(cx);
                                }
                            });
                        },
                    ));
                }
                menu
            });
            match control {
                Control::Filter(_) => row = row.filter(button),
                Control::Sort => sort = Some(button),
            }
            if selected == DateRange {
                row = row.filter(
                    DatePicker::new(&self.dates)
                        .small()
                        .w(Self::DATE_WIDTH)
                        .max_w_full()
                        .placeholder("选择日期区间")
                        .cleanable(true),
                );
            }
        }
        let reset = self.has_changes(category).then(|| {
            reset_filters("reset-search-filters", palette, cx).on_click(cx.listener(
                move |view, _, window, cx| {
                    view.filters.reset(category, window, cx);
                    view.reload_results(cx);
                },
            ))
        });
        row.actions(sort.map(|sort| {
            div()
                .ml_auto()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .children(reset)
                .child(sort)
        }))
    }
}
