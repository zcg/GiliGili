use super::*;
use app_core::links::{Bvid, VideoId};
use mobile_client::catalog::engagement;

#[derive(Clone)]
enum Membership {
    Loading,
    Guest,
    Failed,
    Ready(NonZeroU64, Rc<HashSet<Bvid>>),
}

#[derive(Clone, Copy)]
pub(super) struct Later {
    request: Task,
    membership: Signal<Option<(u64, Membership)>>,
    pending: Signal<HashSet<(u64, Bvid)>>,
}

impl Later {
    pub(super) fn new() -> Self {
        Self {
            request: Task::new(),
            membership: signal_with(None, SignalEquals::Never),
            pending: signal(HashSet::new()),
        }
    }

    pub(super) fn invalidate(self) {
        self.request.cancel();
        self.membership.set(None);
    }

    fn load(self, b: Browser) {
        let shell = b.shell;
        let epoch = shell.identity_epoch.get();
        if self
            .membership
            .with(|state| matches!(state, Some((e, _)) if *e == epoch))
        {
            return;
        }
        self.membership.set(Some((epoch, Membership::Loading)));
        let client = shell.client.get();
        self.request.start(async move {
            let mut ids = HashSet::new();
            let mut cursor = None;
            let result = loop {
                let page = client
                    .read(Priority::Background, move |app| {
                        let loaded = mobile_client::library::page(
                            app,
                            &Default::default(),
                            cursor.as_ref(),
                        )?;
                        let keys = loaded
                            .watch_later_aids
                            .into_values()
                            .filter_map(Bvid::from_aid)
                            .collect::<Vec<_>>();
                        Ok((loaded.account, keys, loaded.next))
                    })
                    .await;
                if shell.identity_epoch.get_untracked() != epoch {
                    return;
                }
                if !b.route.with_untracked(posts) {
                    self.membership.set(None);
                    return;
                }
                match page {
                    Ok((uid, keys, next)) => {
                        ids.extend(keys);
                        if next.is_none() {
                            break Membership::Ready(uid, Rc::new(ids));
                        }
                        cursor = next;
                    }
                    Err(error) if error.needs_sign_in() => break Membership::Guest,
                    Err(error) => {
                        log::warn!("dynamic watch later: {}", error.diagnostic());
                        break Membership::Failed;
                    }
                }
            };
            self.membership.set(Some((epoch, result)));
        });
    }

    fn toggle(self, b: Browser, id: VideoId, key: Bvid) {
        let shell = b.shell;
        let epoch = shell.identity_epoch.get_untracked();
        let Some((loaded, state)) = self.membership.get_untracked() else {
            return;
        };
        if loaded != epoch {
            return;
        }
        let (uid, remove) = match state {
            Membership::Loading => return,
            Membership::Guest => return b.sheet.set(Some(Sheet::Account)),
            Membership::Failed => {
                b.notify("正在重新读取稍后再看");
                return self.invalidate();
            }
            Membership::Ready(uid, saved) => (uid, saved.contains(&key)),
        };
        let operation = (epoch, key.clone());
        if self
            .pending
            .with_untracked(|keys| keys.contains(&operation))
        {
            return;
        }
        self.pending.update(|keys| {
            keys.insert(operation.clone());
        });
        let client = shell.client.get();
        shell.owner.run(|| {
            spawn(async move {
                let result = client
                    .write(move |app| {
                        if remove {
                            engagement::remove_watch_later(app, &id, uid)
                        } else {
                            engagement::add_watch_later(app, &id, uid)
                        }
                    })
                    .await;
                self.pending.update(|keys| {
                    keys.remove(&operation);
                });
                if shell.identity_epoch.get_untracked() != epoch {
                    return;
                }
                match result {
                    Ok(()) => {
                        let current = self.membership.get_untracked();
                        if remove {
                            b.watch_later_removed_video(&key);
                        } else {
                            b.watch_later_changed();
                        }
                        if let Some((_, Membership::Ready(_, mut ids))) = current {
                            if remove {
                                Rc::make_mut(&mut ids).remove(&key);
                            } else {
                                Rc::make_mut(&mut ids).insert(key);
                            }
                            self.membership
                                .set(Some((epoch, Membership::Ready(uid, ids))));
                        }
                    }
                    Err(error) if error.needs_sign_in() => b.sheet.set(Some(Sheet::Account)),
                    Err(error) => b.notify(describe(&error)),
                }
            });
        });
    }
}

impl Header {
    pub(in crate::features::feed) fn invalidate_later(self) {
        self.later.invalidate();
    }

    pub(in crate::features::feed) fn later_button(
        self,
        b: Browser,
        index: usize,
        id: &str,
        video: &VideoId,
    ) -> Option<View> {
        if !b.shell.secure_storage {
            return None;
        }
        let key = stored(video.bvid()?.into_owned());
        let video = video.clone();
        let later = self.later;
        effect(move || {
            if b.route.with(posts) {
                later.load(b);
            }
        });
        let saved = move || {
            later.membership.with(|state| match state {
                Some((_, Membership::Ready(_, ids))) => key.with(|id| ids.contains(id)),
                _ => false,
            })
        };
        let busy = move || {
            later
                .membership
                .with(|state| matches!(state, None | Some((_, Membership::Loading))))
                || later
                    .pending
                    .with(|keys| keys.contains(&(b.shell.identity_epoch.get(), key.get())))
        };
        Some(ui_nsh_widgets::dynamics::watch_later_button(
            id,
            saved,
            busy,
            move || {
                b.shell.note_touch_input();
                b.focus.set(Focus::Card(index));
                later.toggle(b, video.clone(), key.get());
            },
        ))
    }
}
