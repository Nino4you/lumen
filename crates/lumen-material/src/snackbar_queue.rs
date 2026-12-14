//! Pure snackbar queue logic (`docs/snackbar.md` §5): FIFO state and
//! transitions only — no signals, timers, or `View`. The integration
//! ticket wraps this in `Rc<RefCell<…>>` behind the signal bindings
//! and the injected platform timer (§5.1, §5.3).

use std::collections::VecDeque;
use std::time::Duration;

/// Max entries waiting behind the visible one (§5.6).
pub const MAX_QUEUED_PENDING: usize = 5;

/// How long an entry stays before it dismisses itself (§5.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SnackbarDuration {
    /// 4 s — plain confirmations, no action.
    #[default]
    Short,
    /// 10 s — entry has an action, or long text.
    Long,
    /// Never auto-dismisses (discouraged, §5.3).
    Indefinite,
}

impl SnackbarDuration {
    /// Auto-dismiss delay; `None` means no timer is scheduled.
    pub fn span(self) -> Option<Duration> {
        match self {
            SnackbarDuration::Short => Some(Duration::from_secs(4)),
            SnackbarDuration::Long => Some(Duration::from_secs(10)),
            SnackbarDuration::Indefinite => None,
        }
    }
}

/// One queued snackbar. `action_label` is display text only; invoking
/// actions is the host's job (§5.4), not the queue's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    pub message: String,
    pub action_label: Option<String>,
    pub duration: SnackbarDuration,
}

/// FIFO queue with one visible entry. Ids are monotonic and never
/// reused, so an id doubles as the generation check (§5.3).
#[derive(Clone, Debug)]
pub struct SnackbarQueue {
    current: Option<Entry>,
    queue: VecDeque<Entry>,
    next_id: u64,
}

impl Default for SnackbarQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl SnackbarQueue {
    pub fn new() -> Self {
        Self {
            current: None,
            queue: VecDeque::new(),
            next_id: 1,
        }
    }

    /// Enqueue `entry`; becomes current immediately when idle (§5.5).
    /// Bounded to [`MAX_QUEUED_PENDING`] waiting entries: on overflow
    /// the oldest queued entry is dropped, never the visible one
    /// (§5.6). Returns the new entry's id.
    pub fn show(
        &mut self,
        message: impl Into<String>,
        action_label: Option<String>,
        duration: SnackbarDuration,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let entry = Entry {
            id,
            message: message.into(),
            action_label,
            duration,
        };
        if self.current.is_some() && self.queue.len() >= MAX_QUEUED_PENDING {
            self.queue.pop_front();
        }
        self.queue.push_back(entry);
        if self.current.is_none() {
            self.advance();
        }
        id
    }

    /// The visible entry, if any.
    pub fn current(&self) -> Option<&Entry> {
        self.current.as_ref()
    }

    /// Entries waiting behind the visible one (≤ [`MAX_QUEUED_PENDING`]).
    pub fn pending_len(&self) -> usize {
        self.queue.len()
    }

    /// Dismiss only if `id` is still current (§5.3 generation guard):
    /// stale timer firings and ids of merely queued entries are no-ops.
    /// Returns whether the current entry was dismissed.
    pub fn dismiss_if_current(&mut self, id: u64) -> bool {
        if self.current.as_ref().map(|e| e.id) == Some(id) {
            self.dismiss_current();
            true
        } else {
            false
        }
    }

    /// Dismiss the visible entry, promote the oldest pending one, and
    /// return the dismissed entry (`None` when idle).
    pub fn dismiss_current(&mut self) -> Option<Entry> {
        let dismissed = self.current.take();
        self.advance();
        dismissed
    }

    /// Advance step (§5.5): dismiss the visible entry and promote the
    /// oldest pending one, returning the new current entry.
    pub fn next_after_current(&mut self) -> Option<&Entry> {
        self.dismiss_current();
        self.current()
    }

    /// Promote the oldest pending entry to current.
    fn advance(&mut self) -> Option<&Entry> {
        self.current = self.queue.pop_front();
        self.current.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain_ids(q: &mut SnackbarQueue) -> Vec<u64> {
        let mut ids = Vec::new();
        while let Some(entry) = q.dismiss_current() {
            ids.push(entry.id);
        }
        ids
    }

    #[test]
    fn new_queue_is_idle() {
        let mut q = SnackbarQueue::new();
        assert!(q.current().is_none());
        assert_eq!(q.pending_len(), 0);
        assert!(q.dismiss_current().is_none());
        assert!(q.next_after_current().is_none());
        assert!(!q.dismiss_if_current(1));
    }

    #[test]
    fn first_show_becomes_current_later_shows_queue() {
        let mut q = SnackbarQueue::new();
        let a = q.show("Gespeichert", None, SnackbarDuration::Short);
        assert_eq!(q.current().map(|e| e.id), Some(a));
        assert_eq!(q.pending_len(), 0);

        let b = q.show(
            "Erledigt",
            Some("Rückgängig".to_string()),
            SnackbarDuration::Long,
        );
        assert_eq!(b, a + 1);
        assert_eq!(q.current().map(|e| e.id), Some(a)); // no preemption (§5.6)
        assert_eq!(q.pending_len(), 1);
    }

    #[test]
    fn entry_fields_are_preserved() {
        let mut q = SnackbarQueue::new();
        let id = q.show(
            "Gelöscht",
            Some("Rückgängig".to_string()),
            SnackbarDuration::Long,
        );
        let e = q.current().expect("current");
        assert_eq!(e.id, id);
        assert_eq!(e.message, "Gelöscht");
        assert_eq!(e.action_label.as_deref(), Some("Rückgängig"));
        assert_eq!(e.duration, SnackbarDuration::Long);
    }

    #[test]
    fn duration_span_mapping() {
        assert_eq!(SnackbarDuration::Short.span(), Some(Duration::from_secs(4)));
        assert_eq!(SnackbarDuration::Long.span(), Some(Duration::from_secs(10)));
        assert_eq!(SnackbarDuration::Indefinite.span(), None);
        assert_eq!(SnackbarDuration::default(), SnackbarDuration::Short);
    }

    #[test]
    fn fifo_order_on_dismiss() {
        let mut q = SnackbarQueue::new();
        q.show("a", None, SnackbarDuration::Short);
        q.show("b", None, SnackbarDuration::Short);
        q.show("c", None, SnackbarDuration::Short);

        assert_eq!(q.dismiss_current().unwrap().message, "a");
        assert_eq!(q.current().unwrap().message, "b");
        assert_eq!(
            q.next_after_current().map(|e| e.message.as_str()),
            Some("c")
        );
        assert_eq!(q.current().unwrap().message, "c");
        assert!(q.next_after_current().is_none());
        assert!(q.current().is_none());
    }

    #[test]
    fn generation_guard_stale_id_is_noop() {
        let mut q = SnackbarQueue::new();
        let a = q.show("a", None, SnackbarDuration::Short);
        let b = q.show("b", None, SnackbarDuration::Short);
        q.dismiss_current(); // b becomes current; a's timer firing is now stale

        assert!(!q.dismiss_if_current(a));
        assert_eq!(q.current().map(|e| e.id), Some(b));

        assert!(q.dismiss_if_current(b)); // matching id dismisses + advances
        assert!(q.current().is_none());
        assert!(!q.dismiss_if_current(b)); // already gone: no-op
    }

    #[test]
    fn generation_guard_queued_id_does_not_dismiss() {
        let mut q = SnackbarQueue::new();
        let a = q.show("a", None, SnackbarDuration::Short);
        let b = q.show("b", None, SnackbarDuration::Short);

        assert!(!q.dismiss_if_current(b)); // exists, but not current
        assert!(!q.dismiss_if_current(999));
        assert_eq!(q.current().map(|e| e.id), Some(a));
        assert_eq!(q.pending_len(), 1);

        q.dismiss_current();
        assert_eq!(q.current().map(|e| e.id), Some(b)); // queued entry intact
    }

    #[test]
    fn bound_drops_oldest_queued_never_current() {
        let mut q = SnackbarQueue::new();
        let current = q.show("current", None, SnackbarDuration::Short);
        let mut pending = Vec::new();
        for i in 0..MAX_QUEUED_PENDING {
            pending.push(q.show(format!("p{i}"), None, SnackbarDuration::Short));
        }
        assert_eq!(q.pending_len(), MAX_QUEUED_PENDING);

        let last = q.show("newest", None, SnackbarDuration::Short);
        assert_eq!(q.pending_len(), MAX_QUEUED_PENDING);
        assert_eq!(q.current().map(|e| e.id), Some(current));

        let dropped = pending[0];
        let mut expected = vec![current];
        expected.extend_from_slice(&pending[1..]);
        expected.push(last);
        assert_eq!(drain_ids(&mut q), expected);
        assert!(!expected.contains(&dropped));

        // Ids stay monotonic: the dropped id is never reused.
        let after = q.show("after", None, SnackbarDuration::Short);
        assert_eq!(after, last + 1);
    }

    #[test]
    fn ids_never_reused_after_dismiss() {
        let mut q = SnackbarQueue::new();
        let a = q.show("a", None, SnackbarDuration::Short);
        q.dismiss_current();
        let b = q.show("b", None, SnackbarDuration::Short);
        assert_eq!(b, a + 1);
    }

    #[test]
    fn duplicate_messages_enqueue_twice() {
        let mut q = SnackbarQueue::new();
        let a = q.show("same", None, SnackbarDuration::Short);
        let b = q.show("same", None, SnackbarDuration::Short);
        assert_eq!(drain_ids(&mut q), vec![a, b]); // no dedupe (§5.6)
    }
}
