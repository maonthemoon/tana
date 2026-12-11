//! フォルダーの変更をまとめ, 一覧に反映する.

use super::{Entry, Listing, Row};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::time::{Duration, Instant};

const BATCH_WINDOW: Duration = Duration::from_millis(150);
const MAX_CHANGES: usize = 256;

#[derive(Debug)]
pub enum Change {
    Created(Entry),
    Removed(OsString),
    Renamed { from: OsString, to: Entry },
    Modified(Entry),
}

#[derive(Debug)]
pub enum PendingChanges<T = Change> {
    Apply(Vec<T>),
    Reread,
}

pub struct ChangeBatcher<T = Change> {
    pending: Option<(Instant, PendingChanges<T>)>,
}

impl<T> Default for ChangeBatcher<T> {
    fn default() -> Self {
        Self { pending: None }
    }
}

impl<T> ChangeBatcher<T> {
    /// 次にまとめた知らせを取り出せる時刻.
    pub fn deadline(&self) -> Option<Instant> {
        self.pending.as_ref().map(|(deadline, _)| *deadline)
    }

    /// 先の150msが終わっていたら, その分を返して次の分を集め始める.
    pub fn push(&mut self, now: Instant, change: T) -> Option<PendingChanges<T>> {
        let ready = self.take_ready(now);
        let (_, pending) = self
            .pending
            .get_or_insert_with(|| (now + BATCH_WINDOW, PendingChanges::Apply(Vec::new())));
        if let PendingChanges::Apply(changes) = pending {
            if changes.len() == MAX_CHANGES {
                *pending = PendingChanges::Reread;
            } else {
                changes.push(change);
            }
        }
        ready
    }

    pub fn reread(&mut self, now: Instant) {
        let deadline = self.deadline().unwrap_or(now + BATCH_WINDOW);
        self.pending = Some((deadline, PendingChanges::Reread));
    }

    pub fn take_ready(&mut self, now: Instant) -> Option<PendingChanges<T>> {
        if now >= self.deadline()? {
            return self.pending.take().map(|(_, pending)| pending);
        }
        None
    }
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct AppliedChanges {
    pub added: Vec<OsString>,
    pub removed: usize,
    pub modified: usize,
}

impl AppliedChanges {
    /// 変わらない知らせだけなら, 一覧を描き直す必要はない.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed == 0 && self.modified == 0
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum Update {
    Applied(AppliedChanges),
    Reread,
}

impl Listing {
    pub fn apply(&mut self, pending: PendingChanges) -> Update {
        let PendingChanges::Apply(changes) = pending else {
            return Update::Reread;
        };
        // 1件ずつ反映し, 描き直しの判定にはまとまる前と後の項目だけを使う.
        let mut before = BTreeMap::new();
        let mut set_entry = |name: OsString, entry: Option<Entry>| {
            let previous = match entry {
                Some(entry) => self.entries.insert(name.clone(), Row::new(entry)),
                None => self.entries.remove(&name),
            };
            before.entry(name).or_insert(previous);
        };
        for change in changes {
            match change {
                Change::Created(entry) | Change::Modified(entry) => {
                    set_entry(entry.name.clone(), Some(entry));
                }
                Change::Removed(name) => set_entry(name, None),
                Change::Renamed { from, to } => {
                    set_entry(from, None);
                    set_entry(to.name.clone(), Some(to));
                }
            }
        }
        let mut summary = AppliedChanges::default();
        for (name, previous) in before {
            match (previous.as_ref(), self.entries.get(&name)) {
                (None, Some(_)) => summary.added.push(name),
                (Some(_), None) => summary.removed += 1,
                (Some(old), Some(new)) if old.entry() != new.entry() => summary.modified += 1,
                _ => {}
            }
        }
        Update::Applied(summary)
    }
}
