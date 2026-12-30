use super::*;

fn push(stack: &mut VecDeque<Origin>, entry: Origin) {
    stack.push_front(entry);
    stack.truncate(24);
    let mut remaining = MAX_CARDS;
    for (i, page) in stack.iter_mut().enumerate() {
        let count = page.grid.rows.items.len();
        if i >= 3 || count > remaining {
            page.grid.rows = Rows::default();
            page.video = None;
        } else {
            remaining -= count;
        }
    }
}

impl Browser {
    pub(super) fn remember_visit(self, old: Browse, video: Option<detail::ReturnPath>) {
        let mut video = video.or_else(|| self.departed.replace(None));
        if let Some(path) = &mut video {
            path.clear_forward();
        }
        let entry = Origin {
            grid: self.capture(old),
            video,
        };
        self.forward.with(VecDeque::clear);
        self.detail.clear_forward();
        self.previous.with(|stack| push(stack, entry));
    }
    pub(super) fn can_travel(self, forward: bool) -> bool {
        self.route.get();
        self.shell.identity_epoch.get();
        self.chrome.get();
        let stack = if forward { self.forward } else { self.previous };
        (forward && self.detail.can_forward()) || stack.with(|s| !s.is_empty())
    }
    pub(super) fn travel(self, forward: bool) -> bool {
        if forward && self.detail.forward() {
            return true;
        }
        let (from, to) = if forward {
            (self.forward, self.previous)
        } else {
            (self.previous, self.forward)
        };
        let Some(entry) = from.with(VecDeque::pop_front) else {
            return false;
        };
        if self.shell.family == UiFamily::LargeScreen {
            let video = if self.detail.is_open_untracked() {
                self.detail.depart()
            } else {
                self.departed
                    .replace(None)
                    .or_else(|| self.detail.take_forward())
            };
            let current = self.capture(self.route.get_untracked());
            to.with(|stack| {
                push(
                    stack,
                    Origin {
                        grid: current,
                        video,
                    },
                )
            });
        }
        self.reset();
        let route = &entry.grid.route;
        self.route.set(route.clone());
        self.tabs.with(|tabs| tabs.enter(route, self.shell.family));
        if entry.grid.rows.items.is_empty() {
            self.fetch(Load::Open);
        } else {
            self.load_header(route, false);
            self.recall(entry.grid);
        }
        if let Some(path) = entry.video {
            self.detail.restore(path);
        }
        true
    }
}
