#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoinChoice {
    Waiting,
    Available,
    Insufficient,
    Limit { remaining: u8 },
}

impl CoinChoice {
    pub fn subtitle(self, count: u8) -> &'static str {
        match self {
            Self::Waiting => "正在确认额度…",
            Self::Limit { remaining: 1 } => "还可补投 1 枚",
            Self::Limit { .. } => "已达投币上限",
            Self::Insufficient => "余额不足",
            Self::Available if count == 1 => "小小心意",
            Self::Available => "大力支持 · 推荐",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coin_choice_subtitles_cover_all_states() {
        assert_eq!(CoinChoice::Waiting.subtitle(1), "正在确认额度…");
        assert_eq!(CoinChoice::Limit { remaining: 1 }.subtitle(2), "还可补投 1 枚");
        assert_eq!(CoinChoice::Limit { remaining: 0 }.subtitle(1), "已达投币上限");
        assert_eq!(CoinChoice::Insufficient.subtitle(2), "余额不足");
        assert_eq!(CoinChoice::Available.subtitle(1), "小小心意");
        assert_eq!(CoinChoice::Available.subtitle(2), "大力支持 · 推荐");
    }
}
