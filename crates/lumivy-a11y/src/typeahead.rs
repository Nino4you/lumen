//! Type-to-select search for menus, listboxes and trees.

/// Accumulates typed characters and finds the next matching item label.
///
/// Time comes from the caller (e.g. `event.timeStamp` in milliseconds), so the
/// state machine also works on `wasm32` where `std::time::Instant` is missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typeahead {
    buffer: String,
    last_ms: u64,
    timeout_ms: u64,
}

impl Default for Typeahead {
    fn default() -> Self {
        Self::new()
    }
}

impl Typeahead {
    /// Default pause after which typing starts a new search.
    pub const DEFAULT_TIMEOUT_MS: u64 = 500;

    pub const fn new() -> Self {
        Self {
            buffer: String::new(),
            last_ms: 0,
            timeout_ms: Self::DEFAULT_TIMEOUT_MS,
        }
    }

    pub const fn with_timeout(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }

    /// The characters typed since the last pause, lowercased.
    pub fn query(&self) -> &str {
        &self.buffer
    }

    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// Add `ch` typed at `now_ms` and return the index of the item to focus.
    ///
    /// The search starts after `current` for a new search and at `current`
    /// while extending one, wraps around, and compares case-insensitively.
    /// Repeating one character (`"a"`, `"aa"`) cycles through the items that
    /// start with it. Returns `None` for whitespace-only input at the start of
    /// a search (so Space can still activate) or when nothing matches.
    pub fn search<S: AsRef<str>>(
        &mut self,
        ch: char,
        now_ms: u64,
        current: Option<usize>,
        labels: &[S],
    ) -> Option<usize> {
        if now_ms.saturating_sub(self.last_ms) > self.timeout_ms {
            self.buffer.clear();
        }
        self.last_ms = now_ms;
        if self.buffer.is_empty() && ch.is_whitespace() {
            return None;
        }
        self.buffer.extend(ch.to_lowercase());
        if labels.is_empty() {
            return None;
        }

        let mut chars = self.buffer.chars();
        let first = chars.next()?;
        let repeated = chars.all(|c| c == first);
        let (needle, inclusive) = if repeated {
            (&self.buffer[..first.len_utf8()], false)
        } else {
            (self.buffer.as_str(), true)
        };
        let n = labels.len();
        let start = match current {
            Some(i) if inclusive => i.min(n - 1),
            Some(i) => (i.min(n - 1) + 1) % n,
            None => 0,
        };
        (0..n)
            .map(|k| (start + k) % n)
            .find(|&i| starts_with_ignore_case(labels[i].as_ref(), needle))
    }
}

fn starts_with_ignore_case(label: &str, lower_prefix: &str) -> bool {
    let mut label = label.trim_start().chars().flat_map(char::to_lowercase);
    lower_prefix.chars().all(|p| label.next() == Some(p))
}
