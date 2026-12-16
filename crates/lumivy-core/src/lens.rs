//! Lumivy Lens: where reactive work comes from. Only with the `lens`
//! feature; without it this module does not exist and nothing else in the
//! runtime changes.
//!
//! With `lens`, [`signal`](crate::signal), [`Effect`](crate::Effect) and
//! [`Computed`](crate::Computed) remember the source location that created
//! them. [`trace`] records which signals changed and which effects and
//! computeds ran while a closure executes. Outside a trace, the only cost
//! is one thread-local flag check per signal write and per run.
//!
//! ```rust
//! use lumivy_core::{effect, lens, signal};
//!
//! let count = signal(0);
//! let _e = effect(move || {
//!     let _ = count.get();
//! });
//! let ((), trace) = lens::trace(|| count.set(1));
//! assert_eq!(trace.sets().count(), 1);
//! assert_eq!(trace.runs().count(), 1);
//! assert!(trace.to_json().contains("\"kind\":\"effect\""));
//! ```

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt;
use std::panic::Location;

/// Source location that created a signal, effect or computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin(&'static Location<'static>);

impl Origin {
    /// File path as the compiler saw it.
    pub fn file(&self) -> &'static str {
        self.0.file()
    }

    /// Line, counted from 1.
    pub fn line(&self) -> u32 {
        self.0.line()
    }

    /// Column, counted from 1.
    pub fn column(&self) -> u32 {
        self.0.column()
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.file(), self.line(), self.column())
    }
}

/// What ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    /// An [`Effect`](crate::Effect), including DOM bindings.
    Effect,
    /// A [`Computed`](crate::Computed) recomputing its value.
    Computed,
}

impl RunKind {
    fn as_str(self) -> &'static str {
        match self {
            RunKind::Effect => "effect",
            RunKind::Computed => "computed",
        }
    }
}

/// One step of a [`Trace`], in the order it happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TraceEvent {
    /// A signal changed and notified its readers. `origin` is `None` for
    /// a signal created before [`trace`] could see it (never with `lens`
    /// on from the start).
    Set { origin: Option<Origin> },
    /// An effect or computed ran.
    Run { kind: RunKind, origin: Origin },
}

/// Reactive work recorded by [`trace`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trace {
    events: Vec<TraceEvent>,
}

impl Trace {
    /// All events in order.
    pub fn events(&self) -> &[TraceEvent] {
        &self.events
    }

    /// Origins of the signals that changed, in order.
    pub fn sets(&self) -> impl Iterator<Item = Option<Origin>> + '_ {
        self.events.iter().filter_map(|e| match e {
            TraceEvent::Set { origin } => Some(*origin),
            TraceEvent::Run { .. } => None,
        })
    }

    /// Effects and computeds that ran, in order.
    pub fn runs(&self) -> impl Iterator<Item = (RunKind, Origin)> + '_ {
        self.events.iter().filter_map(|e| match e {
            TraceEvent::Run { kind, origin } => Some((*kind, *origin)),
            TraceEvent::Set { .. } => None,
        })
    }

    /// Stable JSON for tools and coding agents:
    /// `{"lens":1,"events":[{"event":"set","origin":"src/lib.rs:4:17"},
    /// {"event":"run","kind":"effect","origin":"src/lib.rs:5:14"}]}`.
    pub fn to_json(&self) -> String {
        let mut out = String::from("{\"lens\":1,\"events\":[");
        for (i, e) in self.events.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            match e {
                TraceEvent::Set { origin } => {
                    out.push_str("{\"event\":\"set\",\"origin\":");
                    push_origin(&mut out, *origin);
                    out.push('}');
                }
                TraceEvent::Run { kind, origin } => {
                    out.push_str("{\"event\":\"run\",\"kind\":\"");
                    out.push_str(kind.as_str());
                    out.push_str("\",\"origin\":");
                    push_origin(&mut out, Some(*origin));
                    out.push('}');
                }
            }
        }
        out.push_str("]}");
        out
    }
}

impl fmt::Display for Trace {
    /// One line per event, for test failure messages.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for e in &self.events {
            match e {
                TraceEvent::Set { origin: Some(o) } => writeln!(f, "set  signal   {o}")?,
                TraceEvent::Set { origin: None } => writeln!(f, "set  signal   (unknown)")?,
                TraceEvent::Run { kind, origin } => {
                    writeln!(f, "run  {:<8} {origin}", kind.as_str())?
                }
            }
        }
        Ok(())
    }
}

fn push_origin(out: &mut String, origin: Option<Origin>) {
    let Some(o) = origin else {
        out.push_str("null");
        return;
    };
    out.push('"');
    for c in o.file().chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push_str(&format!(":{}:{}\"", o.line(), o.column()));
}

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static EVENTS: RefCell<Vec<TraceEvent>> = const { RefCell::new(Vec::new()) };
    // Signal box address -> creation site. An address reused after a
    // signal is freed is overwritten by the next `signal()` there.
    static SIGNALS: RefCell<HashMap<usize, Origin>> = RefCell::new(HashMap::new());
}

/// Run `f` and record the reactive work it causes. Nested calls record
/// into the outermost trace and return an empty inner one.
pub fn trace<R>(f: impl FnOnce() -> R) -> (R, Trace) {
    if ACTIVE.with(Cell::get) {
        return (f(), Trace::default());
    }
    struct Stop;
    impl Drop for Stop {
        fn drop(&mut self) {
            ACTIVE.with(|a| a.set(false));
        }
    }
    EVENTS.with(|e| e.borrow_mut().clear());
    ACTIVE.with(|a| a.set(true));
    let stop = Stop;
    let out = f();
    drop(stop);
    let events = EVENTS.with(|e| std::mem::take(&mut *e.borrow_mut()));
    (out, Trace { events })
}

/// Creation site of the signal stored at `addr`, if `lens` saw it.
pub(crate) fn signal_created(addr: usize, at: &'static Location<'static>) {
    SIGNALS.with(|s| s.borrow_mut().insert(addr, Origin(at)));
}

#[inline]
pub(crate) fn signal_set(addr: usize) {
    if ACTIVE.with(Cell::get) {
        let origin = SIGNALS.with(|s| s.borrow().get(&addr).copied());
        EVENTS.with(|e| e.borrow_mut().push(TraceEvent::Set { origin }));
    }
}

/// Wrap an effect or computed body so each run is recorded while tracing.
pub(crate) fn wrap_run<F: FnMut()>(
    kind: RunKind,
    at: &'static Location<'static>,
    mut f: F,
) -> impl FnMut() {
    let origin = Origin(at);
    move || {
        if ACTIVE.with(Cell::get) {
            EVENTS.with(|e| e.borrow_mut().push(TraceEvent::Run { kind, origin }));
        }
        f()
    }
}
