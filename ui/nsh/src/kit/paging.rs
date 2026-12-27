use nsh_core::prelude::{Stored, stored};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoadPhase {
    #[default]
    Idle,
    Loading,
    Failed,
}

impl LoadPhase {
    pub fn is_loading(self) -> bool {
        matches!(self, Self::Loading)
    }

    pub fn is_failed(self) -> bool {
        matches!(self, Self::Failed)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TailState<C> {
    #[default]
    Exhausted,
    Ready(C),
    Paused(C),
    LoadingMore(C),
    LoadMoreFailed {
        cursor: C,
        message: String,
    },
}

impl<C> TailState<C> {
    pub fn cursor(&self) -> Option<&C> {
        match self {
            Self::Exhausted => None,
            Self::Ready(cursor)
            | Self::Paused(cursor)
            | Self::LoadingMore(cursor)
            | Self::LoadMoreFailed { cursor, .. } => Some(cursor),
        }
    }

    pub fn cursor_mut(&mut self) -> Option<&mut C> {
        match self {
            Self::Exhausted => None,
            Self::Ready(cursor)
            | Self::Paused(cursor)
            | Self::LoadingMore(cursor)
            | Self::LoadMoreFailed { cursor, .. } => Some(cursor),
        }
    }

    pub fn has_more(&self) -> bool {
        self.cursor().is_some()
    }

    pub fn is_loading(&self) -> bool {
        matches!(self, Self::LoadingMore(_))
    }

    pub fn is_paused(&self) -> bool {
        matches!(self, Self::Paused(_))
    }

    pub fn error(&self) -> Option<&str> {
        match self {
            Self::LoadMoreFailed { message, .. } => Some(message.as_str()),
            Self::Exhausted | Self::Ready(_) | Self::Paused(_) | Self::LoadingMore(_) => None,
        }
    }

    pub fn is_failed(&self) -> bool {
        matches!(self, Self::LoadMoreFailed { .. })
    }

    pub fn begin_append(&mut self) -> Option<C>
    where
        C: Clone,
    {
        match std::mem::replace(self, Self::Exhausted) {
            Self::Exhausted => None,
            Self::LoadingMore(cursor) => {
                *self = Self::LoadingMore(cursor);
                None
            }
            Self::Ready(cursor) | Self::Paused(cursor) | Self::LoadMoreFailed { cursor, .. } => {
                *self = Self::LoadingMore(cursor.clone());
                Some(cursor)
            }
        }
    }

    pub fn finish_append(&mut self, next: Option<C>, paused: bool) {
        *self = match next {
            Some(cursor) if paused => Self::Paused(cursor),
            Some(cursor) => Self::Ready(cursor),
            None => Self::Exhausted,
        };
    }

    pub fn fail_append(&mut self, message: String) {
        if let Some(cursor) = match std::mem::replace(self, Self::Exhausted) {
            Self::Exhausted => None,
            Self::Ready(cursor)
            | Self::Paused(cursor)
            | Self::LoadingMore(cursor)
            | Self::LoadMoreFailed { cursor, .. } => Some(cursor),
        } {
            *self = Self::LoadMoreFailed { cursor, message };
        }
    }
}

#[derive(Clone, Copy)]
pub struct EpochGate {
    epoch: Stored<u64>,
}

impl EpochGate {
    pub fn new(initial: u64) -> Self {
        Self {
            epoch: stored(initial),
        }
    }

    pub fn current(self) -> u64 {
        self.epoch.get()
    }

    pub fn matches(self, observed: u64) -> bool {
        self.epoch.get() == observed
    }

    pub fn observe(self, next: u64) -> bool {
        self.epoch.replace(next) != next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_state_transitions_enforce_cursor_ownership_and_retry() {
        let mut tail: TailState<u32> = TailState::Exhausted;
        assert_eq!(tail.begin_append(), None);
        assert!(!tail.has_more());

        tail.finish_append(Some(2), true);
        assert!(tail.is_paused());
        assert_eq!(tail.cursor(), Some(&2));

        assert_eq!(tail.begin_append(), Some(2));
        assert!(tail.is_loading());
        assert_eq!(tail.begin_append(), None);

        tail.fail_append("network".into());
        assert!(tail.is_failed());
        assert_eq!(tail.error(), Some("network"));
        assert_eq!(tail.cursor(), Some(&2));

        assert_eq!(tail.begin_append(), Some(2));
        tail.finish_append(None, false);
        assert_eq!(tail, TailState::Exhausted);
        assert_eq!(tail.error(), None);
    }
}
