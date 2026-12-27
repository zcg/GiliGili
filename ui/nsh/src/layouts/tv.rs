use super::{Metrics, WindowClass};
use ui_model::design;

pub(super) const fn metrics(window: WindowClass) -> Metrics {
    let narrow = matches!(window, WindowClass::Compact);
    Metrics {
        rail_width: 68.,
        bar_height: 52.,
        grid_margin: if narrow {
            design::ITEM_GAP
        } else {
            design::PAGE_INSET
        },
        grid_spacing: 20.,
        compact_card_width: 174.,
        sheet_row_height: 60.,
        sheet_height_ratio: 1.,
        drawer_width: Some(380.),
    }
}
