use super::*;

pub(super) const GROUPS: &[Group] = &[("键盘操作", &[Setting::Shortcuts])];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_category_exposes_only_shortcut_cheat_sheet_entry() {
        let items: Vec<_> = Category::Keys.items(Experience::Tablet).collect();
        assert_eq!(items, [Setting::Shortcuts]);
    }
}
