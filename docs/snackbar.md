# Snackbar design: transient feedback with queue and timeout

Status: **design only, nothing implemented** (ROADMAP_100 ticket #39,
"Snackbar Design passend zu Mitschrift"). This document defines the target
API and behaviour so the implementation tickets in §8 can be worked in
parallel (each exactly one file, per `AGENTS.md`). Priorities follow
`AGENTS.md`: **Performance > Readability > Design** (Material 3, seed
`#4F5BD5`, tokens from Mitschrift — see `docs/components.md` for the
existing component conventions this design follows).

## 1. What Mitschrift does today (and what Lumen inherits)

Mitschrift (`/root/projects/mitschrift/src`) has **no snackbar and no
toast** — a search for `snackbar|toast` finds nothing. User feedback
there splits into three patterns, by urgency:

| Pattern | Where | Behaviour |
|---|---|---|
| Blocking `Alert.alert(...)` | `timetable.tsx:115-134`, `lesson/[id].tsx`, `SubjectForm.tsx`, `PrivacySection.tsx`, `WhisperSection.tsx`, … | Modal native dialog. Used for info ("In Untis stehen gerade keine Stunden."), errors (Untis sync failures), destructive confirmation (delete Whisper model), and even menus (`WeekMenu.ts`, `editBlock.ts` abuse it as an action sheet). Interrupts; requires a tap. |
| Persistent dismissible banners/cards | `features/today/Notices.tsx` (recovered recording on `tertiaryContainer` with text + tonal buttons "Ausblenden"/"Öffnen"; finished transcription on `secondaryContainer` with a 40 px close `IconButton`), holiday banner in `timetable.tsx:265-275` (`secondaryContainer` row with icon) | Inline at the top of the screen, up to three stacked at once (`Notices` renders recovered + progress + finished simultaneously, `gap: 10`). State lives in `AppContext` (`recoveredLessons`, `dismissRecoveredBanner()` sets `[]`). **No timeout, no queue** — the user dismisses manually, or the reason goes away. |
| Press feedback | `ui/PressableScale.tsx`, `ui/motion.ts` (spring presets), `Haptics.*` in `recordingEngine.ts` | Squeeze animation + haptics. Tactile, not message feedback. |

Copy conventions worth keeping: short German sentences, actions as
visible text buttons ("Ausblenden", "Öffnen", "Abbrechen"), and combined
accessibility labels (`"Mitschrift fertig, {name}. Öffnen"`,
`Notices.tsx:103`) instead of icon-only mystery meat.

**Consequence for Lumen:** the snackbar fills the gap between the two
message patterns. It is for feedback that is *transient, non-blocking,
and safe to miss*: "Gespeichert", "Nichts geändert", "Gelöscht" +
"Rückgängig". It must **not** absorb the other two patterns:

| Situation | Mitschrift today | Lumen target |
|---|---|---|
| Destructive confirmation (delete model/data) | `Alert.alert` with cancel | Dialog (ROADMAP #37) — never snackbar |
| Choice between 2+ options / menu | `Alert.alert` as menu | Dialog/list — never snackbar |
| Recovery that must not be missed ("Unterbrochene Aufnahme gesichert") | Persistent card | Banner — never auto-expires |
| Progress / finished state the user may act on later | Persistent cards | Banner/progress component |
| Error that blocks the task or needs retry reading | `Alert.alert` | Banner or dialog; snackbar only if the copy is self-contained and an optional "Erneut versuchen" action is attached (then `Long`, §5) |
| Contextual info tied to content (holiday week) | Inline banner | Banner |
| Save/done confirmation, no-change info | `Alert.alert` (blocking, overkill) | **Snackbar Short** |
| Undo-able action ("Gelöscht" → "Rückgängig") | — | **Snackbar Long + action** |

Rule of thumb: *a snackbar may be missed without losing information or an
irreversible opportunity — except its single action, which is optional by
definition.* Anything that must be seen, decided, or acted on later is a
banner or a dialog, not a snackbar. (Mitschrift's "Mitschrift fertig"
card is the borderline case: because tapping it navigates to the lesson,
treat it as a banner in Lumen; a snackbar version is only correct if
losing the shortcut is acceptable.)

## 2. Current-state constraints in Lumen

What the design must build on (verified in the code, not assumed):

| Piece | Where | Consequence |
|---|---|---|
| `View` is built once; `mount()` builds DOM once, then one `Effect` per `Dynamic` text / bound attribute | `lumen-view/src/lib.rs:55-65`, `lumen-web/src/lib.rs:44-99` | No rebuild, no re-render, no reactive insertion. `when()`/`child_opt` (`lumen-view/src/lib.rs:150-170`) are build-time snapshots only; reactive lists (`each`, keyed lists) are stubs/design docs, not wired behaviour. A snackbar that "appears" must therefore be an **always-mounted node whose bound attributes/text change**. |
| Only event slot is `onclick` (`Rc<dyn Fn()>`) | `lumen-view/src/lib.rs:52`, `lumen-web/src/lib.rs:84-90` | Action/close handlers are fixed closures captured at build time. They cannot close over "the current message" — they must read current queue state at click time (§5). |
| No timer, clock, or scheduler anywhere | grep for `timeout|setInterval|Duration|Instant|sleep|timer` over `crates/` finds nothing; `lumen-web/Cargo.toml:16` enables web-sys features `Window, Document, Element, Node, Text, HtmlElement, Event, EventTarget` | Auto-dismiss needs a new platform seam (§5.3). Queue state logic must stay timer-free and target-independent (`lumen-material` depends only on `lumen-core`/`lumen-view`, like `switch.rs`/`checkbox.rs`). |
| `Signal::set` always notifies; `batch()` coalesces | `docs/signals.md` §`batch()` | Show/dismiss must write message + class + action label inside one `batch()` so observers never see a half-updated snackbar. |
| `render_to_string` reads signals with `get_untracked()` | `lumen-view/src/lib.rs:203,218` | SSR/tests get a snapshot of whatever entry is current — deterministic, no scheduler needed in tests (§5.3). |
| No live regions anywhere yet | `docs/a11y.md` ("No live regions (`aria-live`/`role="status"`) anywhere. Needed as soon as snackbar… land") | This component introduces the first one; the pattern in §5.2 is the template for dialog/list later. |
| `button()` has no `aria-label`/disabled params; no icon system | `docs/a11y.md`, `components.rs:18-35` | Close/action are real text buttons in v1 (visible German label), not icon-only. |

## 3. Visual design (Material 3 tokens, Lumen palette)

M3 snackbar tokens mapped onto the existing 33-role `Palette`
(`crates/lumen-material/src/palette.rs`; the CSS variables
`--md-inverse-surface`, `--md-inverse-on-surface`, `--md-inverse-primary`
already exist, `palette.rs:184-186`):

| Element | M3 token | Lumen variable | Light | Dark |
|---|---|---|---|---|
| Container background | `inverseSurface`, elevation 3 | `--md-inverse-surface` | `#303036` | `#E4E1E9` |
| Supporting text | `inverseOnSurface`, bodyMedium | `--md-inverse-on-surface` | `#F2EFF7` | `#303036` |
| Action label | `inversePrimary`, labelLarge, full shape | `--md-inverse-primary` | `#BDC2FF` | `#545A92` |
| Close label | `inverseOnSurface` | `--md-inverse-on-surface` | `#F2EFF7` | `#303036` |
| Shape | extra-small (4 dp) | `border-radius:.25rem` | — | — |
| Width | min 288 dp, max 568 dp | `min-width:18rem; max-width:35.5rem` | — | — |

Computed contrast for the pairings actually used (same method as
`docs/a11y.md`; thresholds: normal text AA ≥ 4.5:1):

| Pairing | Light | Dark | Verdict |
|---|---|---|---|
| Message: `inverse_on_surface` on `inverse_surface` | 11.53 (`#F2EFF7`/`#303036`) | 10.14 (`#303036`/`#E4E1E9`) | AA + AAA pass |
| Action: `inverse_primary` on `inverse_surface` | 7.69 (`#BDC2FF`/`#303036`) | 4.99 (`#545A92`/`#E4E1E9`) | AA pass |
| Close: `inverse_on_surface` on `inverse_surface` | 11.53 | 10.14 | AA + AAA pass |

Two non-obvious consequences:

- **Do not reuse `ButtonVariant::Text` for the action.** Its `primary`
  on `inverse_surface` computes to 2.03 (light) / 1.32 (dark) — a hard
  AA failure. The snackbar action is an `md-btn`-metric button with its
  own `md-snackbar-action` class overriding only the colour (§6). This
  is the same class of trap `docs/a11y.md` flags for raw seed colours.
- **No error-red variant in v1.** `error` on `inverse_surface` computes
  to 10.15 light but 1.31 dark (`#FFB4AB` on `#E4E1E9`) — fails AA.
  Severity is expressed by copy and by routing (§1), not by recolouring
  the container. A semantic variant needs its own computed pairing
  (e.g. `error_container`/`on_error_container`, 7.22/7.24 both schemes)
  and is a separate decision, not a v1 feature.

Layout/CSS targets (final values land in `MATERIAL_CSS`, ticket S2):

- Fixed at the bottom centre: `position:fixed; bottom:1.5rem;
  left:50%; transform:translateX(-50%); width:min(35.5rem, calc(100% - 1rem))`.
  Narrow screens get the M3-style inset; wide screens cap at 568 dp.
- `min-height:3rem` (48 dp, like the 2.5 rem `md-btn` plus padding),
  `padding:.75rem 1rem`, `display:flex; align-items:center; gap:.5rem;
  flex-wrap:wrap` — wrapping puts a long message's action on the next
  line instead of squeezing (the M3 two-line arrangement falls out of
  the same CSS; no separate component).
- Message text: `font-size:.875rem; line-height:1.25rem`
  (M3 bodyMedium; Lumen has no bodyMedium class yet — this is the first,
  scoped to `.md-snackbar-text` rather than a new global type class).
- Shadow: reuse the card's scrim shadow idiom
  (`box-shadow:0 1px 3px var(--md-scrim)`, `lib.rs:27`); there is no
  elevation scale in `MATERIAL_CSS` yet, and inventing one for a single
  component violates the no-new-design-language rule.
- Shape is `.25rem`, deliberately **not** Mitschrift's 24 px banner
  radius and not Lumen card's `.75rem`: on the inverse container, the
  extra-small corner is the M3 snackbar cue. (Mitschrift banners are a
  different component with a different job, §1.)
- Mounted once, as the last child of the root fragment (same place the
  demo mounts `app_bar`/`main`, `examples/demo/src/lib.rs:27-37`).
  `position:fixed` takes it out of flow; DOM-last keeps tab order =
  page controls first, then action/close — acceptable, and the live
  region (§5.2) is picked up by screen readers regardless of position.

Motion: `MATERIAL_CSS` today contains no transitions at all
(`docs/a11y.md` notes the reduced-motion risk is currently nil).
**v1 has no enter/exit animation** — visibility is a class toggle.
If animation is added later it must use `opacity`/`transform` (not
`display`, §5.2) and be disabled under `prefers-reduced-motion`; that
is a separate CSS ticket, not part of S2.

## 4. API sketch

Following the house style (presentational components are plain
functions in `lumen-material`, `components.rs`), but the queue is
*stateful*, like Mitschrift's `AppContext` dismiss/`transcriptionQueue`
pair — so it is a small handle struct plus one mount-once view function.
All state lives behind cheap `Rc` clones (the `Signal` clone idiom);
there is no global singleton and no `lib.rs` change until the
integration ticket (S2).

```rust
// crates/lumen-material/src/snackbar.rs  (new file, S1)

/// How long an entry stays before it dismisses itself (M3: 4–10 s).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SnackbarDuration {
    Short,      // 4 s — plain confirmations, no action
    Long,       // 10 s — entry has an action, or long text
    Indefinite, // never auto-dismisses (see §5.3 warning)
}

/// Cloneable handle to the one queue a `snackbar_host` renders.
/// Created once at app setup; clones go to handlers/services.
#[derive(Clone)]
pub struct SnackbarQueue { /* Rc inner, §5.1 */ }

impl SnackbarQueue {
    pub fn new() -> Self;                       // no-op timer (native/SSR/tests)
    pub fn with_timer(timer: SnackbarTimer) -> Self;  // wasm wiring, §5.3

    /// Plain confirmation. `Short` unless `duration` says otherwise.
    pub fn show(&self, message: impl Into<String>);
    pub fn show_timed(&self, message: impl Into<String>, duration: SnackbarDuration);

    /// Confirmation with one action ("Rückgängig", "Erneut versuchen").
    /// The label is a visible text button; `action` runs on click,
    /// then the entry dismisses (§5.4). Defaults to `Long`.
    pub fn show_with_action(
        &self,
        message: impl Into<String>,
        action_label: impl Into<String>,
        action: impl Fn() + 'static,
    );

    /// Dismiss the visible entry now (programmatic). No-op when idle.
    pub fn dismiss(&self);

    /// Timer callback target: dismiss only if `id` is still current.
    /// Stale firings (already dismissed/replaced) are no-ops.
    pub fn dismiss_if_current(&self, id: u64);
}

pub type SnackbarTimer =
    Rc<dyn Fn(std::time::Duration, Box<dyn FnOnce() + 'static>) + 'static>;

/// Mount-once host. Build exactly one per app, at the root (§3).
pub fn snackbar_host(queue: &SnackbarQueue) -> View;
```

Call-site sketch (app setup, mount once):

```rust
let snack = SnackbarQueue::with_timer(lumen_web::snackbar_timer());
let view = fragment([
    app_bar("Lumen"),
    el("main").child(/* … */).build(),
    snackbar_host(&snack),                 // last, §3
]);
// handlers anywhere in the app:
let undo = { let s = snack.clone(); move || save(/* … */) };
snack.show_with_action("Gespeichert", "Rückgängig", undo);
```

Deliberately absent in v1: severity/variant parameter (§3), position
parameter (fixed bottom-centre, §3), async actions (`Fn()`, not
`Future` — same sync-only v1 stance as forms, `docs/forms.md` §4),
swipe-to-dismiss (no touch/gesture slot in `lumen-view`), and a
`show_now`/preempt API (FIFO only, §5.5).

## 5. Queue and timeout: the signal pattern

### 5.1 Where the state lives

Three layers, each doing only its own job:

```
app handlers ──show()/dismiss()──► SnackbarQueue (Rc inner)
                                      │  RefCell<State>      queue + current id
                                      │  signals (private)   message, action label,
                                      │                      container class, action class,
                                      │                      current-meta (id+duration)
                                      ▼
                    snackbar_host() View (built once)
                      div[role=status][bound class]
                        span              = Dynamic(message)
                        span[bound class] > button[onclick] = Dynamic(action label)
                        button[onclick]   = "Schließen"
                                      ▲
                    timer Effect (reads current-meta, §5.3)
                                      ▲
                    platform timer ───┘ dismiss_if_current(id)
```

Inner (one `Rc`, cloned into the queue handle, the two button handlers,
and the timer effect):

```rust
struct Inner {
    // Bindings — the ONLY things the View reads. Written exclusively
    // by show/dismiss paths, always inside one batch() (§5.5).
    message: Signal<String>,        // "" when idle
    action_label: Signal<String>,   // "" when no action
    container_class: Signal<String>,// "md-snackbar" | "md-snackbar md-snackbar-hidden"
    action_class: Signal<String>,   // shown | hidden wrapper class
    current_meta: Signal<Option<(u64, SnackbarDuration)>>, // timer effect only

    state: RefCell<State>,          // FIFO queue + current entry + next id
    timer: SnackbarTimer,           // injected; no-op default
    _timer_effect: Effect,          // keep-alive handle, §5.3
}

struct State {
    current: Option<Entry>,
    queued: VecDeque<Entry>,        // FIFO, capped (§5.6)
    next_id: u64,                   // monotonic; doubles as generation
}

struct Entry {
    id: u64,
    message: String,
    action: Option<(String, Rc<dyn Fn()>)>,
    duration: SnackbarDuration,
}
```

The View is built **once** from these signals; `show()` never builds a
`View`. That is the whole trick, and it is forced by §2: with
build-once mounting and no reactive insertion, "the next snackbar" can
only be new values in the same nodes. Cost per `show()` is O(1) queue
work + O(affected) binding effects (one text node, two class
attributes, one meta) — independent of page size and of queue length.
Per §2 of `docs/signals.md`, creating this `Effect`/signals happens
once in `SnackbarQueue::new`, at setup — never inside `snackbar_host`
on re-invocation, and the `Effect` handle is stored in `Inner` so its
lifetime equals the queue's (dropping the queue disposes it; no
`mem::forget` needed).

Note on `class`: the container's class must come **solely** from the
bound signal (`bound_attr("class", …)`), not `.class(…)` + bound —
`ElementBuilder::class` merges only static values
(`lumen-view/src/lib.rs:114-127`), and two `class` attributes in SSR
output would be invalid HTML. Initial signal value is
`"md-snackbar md-snackbar-hidden"` with empty message, so even the SSR
snapshot contains the (empty) live region §5.2 needs.

### 5.2 The live region must never be `display:none` while idle

`role="status"` (implicit `aria-live="polite"`, atomic) on the
container, present from first mount. Announcements happen when the
`Dynamic` message text node changes — provided the region is in the
accessibility tree at that moment. That rules out the naive hidden
implementation:

- `display:none` on the container while idle → toggling to visible in
  the same `batch()` as the text change is *unreliable* across screen
  readers (the change can be missed entirely). Rejected.
- **Chosen:** the hidden state is purely visual —
  `.md-snackbar-hidden { opacity:0; pointer-events:none; }` plus
  `.md-snackbar-hidden button { visibility:hidden; }`. Opacity keeps
  the text node in the accessibility tree (empty while idle, so no
  spurious announcements, no focusable ghosts); `visibility:hidden`
  on the buttons removes them from tab order while idle, which
  `opacity` alone would not do. The action wrapper may use
  `display:none` when shown with no action — it contains no live text.

Focus rules (per `docs/a11y.md`): opening a snackbar **never moves
focus**; the action/close buttons are ordinary tab stops after the
page content. There is no Esc-to-dismiss in v1 (the builder has no
key handler slot, `docs/a11y.md` Keyboard) — keyboard users dismiss
via the visible "Schließen" button, which is also why v1 close is a
text label rather than an icon-only button (no `aria-label` parameter
exists on `button()` yet; the host builds with `el("button")` directly
and can set attributes itself once an icon variant exists).

### 5.3 Timeout: injected platform timer, generation-checked

There is no clock in Lumen (§2), and `lumen-material` must stay
target-independent. So scheduling is injected as an erased closure —
the same shape as `onclick` (`Rc<dyn Fn(…)>`):

- `SnackbarQueue::new()` installs a no-op timer. Correct on native,
  in SSR, and in tests: entries stay until dismissed programmatically.
- `SnackbarQueue::with_timer(...)` is used by the WASM app with a
  scheduler from `lumen-web` (ticket S4) backed by
  `Window::set_timeout_with_callback` (verify the web-sys feature at
  S3; explicit Cargo exception per `AGENTS.md` rule 1 if needed, same
  as forms ticket F2). The callback it fires is
  `move || queue.dismiss_if_current(id)`.

One long-lived `Effect` (created in the constructor, handle stored in
`Inner`) bridges state → timer:

```rust
// sketch — runs on construction (meta = None: schedules nothing),
// re-runs only when current-meta is written by show/dismiss paths.
Effect::new(move || {
    if let Some((id, duration)) = meta.get() {   // tracked read
        if duration != SnackbarDuration::Indefinite {
            let q = queue.clone();
            timer(duration.span(), Box::new(move || q.dismiss_if_current(id)));
        }
    }
})
```

Correctness does not depend on cancelling the browser timer:
`dismiss_if_current(id)` compares `id` against the current entry and
no-ops on mismatch, so a stale firing after manual dismiss, action
click, or queue advance is harmless. `clearTimeout` bookkeeping is an
optional later optimisation (≤1 stray wakeup per dismissal, O(1) each);
fire-and-forget is v1. Manual dismiss bumps nothing extra — the id
comparison *is* the generation check, which is why ids are monotonic
and never reused.

`Indefinite` exists for completeness but is discouraged: an entry that
must not expire is by §1's rule a banner. It is offered so an action
that genuinely cannot expire (e.g. pending user choice that blocks
nothing) does not need a fake 10 s. Pause-on-hover/focus is **not** in
v1 — the builder has no `mouseenter`/`focus` slots (§2) — mitigations
are `Long` for action entries, the close button, and the rule that a
snackbar never carries sole-copy critical information (§1). Revisit
with the event-slot work, not before.

Duration mapping: `Short` = 4 s, `Long` = 10 s (the M3-recommended
4–10 s window; do not exceed it in v1 — longer reads belong to banners).

### 5.4 Action and close handlers (built once, read state at click)

Both buttons are built once in `snackbar_host` with closures capturing
an `Inner` clone. At click time they read current state via `RefCell`
(handlers run outside any effect — untracked by construction, cf.
`docs/signals.md` pitfall 1):

- **Action:** take the current entry's `Rc<dyn Fn()>` *out* of the
  borrow (never invoke user code while holding the `RefCell` borrow),
  invoke it, **then** dismiss-if-still-current. Order is load-bearing
  twice over:
  1. Action-then-dismiss: if the action itself calls `show()` (e.g.
     "Wiederhergestellt" after Undo), the new entry lands *behind*
     the still-current one in the FIFO and becomes visible on advance —
     correct. Dismiss-first would make it current immediately and the
     outer dismiss would then kill it.
  2. Dismiss-*if-current* (by captured id), not unconditional dismiss:
     if the action already dismissed its own entry programmatically,
     the outer call must not advance/kill the next entry.
- **Close ("Schließen"):** `dismiss_if_current(current_id)`.
  Programmatic `queue.dismiss()` is the same path with the current id
  read under the borrow.

Actions are synchronous `Fn()` (forms v1 precedent). An action must
not panic; the queue does not unwind-protect user callbacks in v1.

### 5.5 State transitions (all signal writes in one `batch()`)

```
show(entry):
    id = next_id++
    push_back(entry)
    if current.is_none() { advance() }

advance():                       # only writer of the binding signals
    current = queued.pop_front()
    batch(|| {
        message.set(current.map(text) or "")
        action_label.set(current.action label or "")
        container_class.set(visible if current else hidden)
        action_class.set(shown if current has action else hidden)
        current_meta.set(current.map((id, duration)))
    })

dismiss_current(): current = None; advance()
dismiss_if_current(id): if current.id == id { dismiss_current() }
run_action():  id = current.id; action = take(current.action);
               action(); dismiss_if_current(id)
```

Because `batch()` defers effect notifications to the outermost return
(`docs/signals.md`), the text node, both class attributes, and the
timer effect all observe one consistent snapshot — a screen reader
never announces the new message against the still-hidden class or
vice-versa (modulo the CSS choice in §5.2, which removes the
`display:none` race entirely). The timer effect never writes
`current_meta`, and no handler reads a meta signal it writes, so the
effect-writes-what-it-reads trap (`docs/signals.md` pitfall 5) does
not arise by construction.

### 5.6 Queue bounds and ordering

- **FIFO, one visible at a time** (M3). No preemption in v1: a new
  `show()` never replaces the visible entry (that would silently drop
  its action — the Undo-loss case).
- **Bounded:** at most 5 entries may wait behind the visible one
  (`MAX_QUEUED_PENDING`, a behaviour constant in `snackbar.rs`). On
  overflow, drop the *oldest queued* entry (never the visible one):
  pending actions go stale fast (an Undo for a long-gone state is
  worse than none), and the freshest feedback matters most. This also
  bounds memory and timer wakeups at O(1) regardless of how chatty
  producers are. Dropping is silent in v1 (no logger exists in the
  framework); the constant is the tuning point.
- **No dedupe/coalescing in v1:** showing the identical message twice
  enqueues twice. Coalescing (restart timer on repeat) is listed in
  §9; it needs a "same entry, new meta" write path the v1 state machine
  deliberately does not have.

## 6. Markup contract

`render_to_string` output (the markup tests in S1/S5 pin this; text and
attribute values escaped as everywhere else):

Idle (just constructed, nothing shown):

```html
<div role="status" class="md-snackbar md-snackbar-hidden"><span class="md-snackbar-text"></span><span class="md-snackbar-action-wrap md-snackbar-action-hidden"><button type="button" class="md-btn md-snackbar-action"></button></span><button type="button" class="md-btn md-snackbar-close">Schließen</button></div>
```

Visible, with action (after `show_with_action("Gespeichert",
"Rückgängig", …)`):

```html
<div role="status" class="md-snackbar"><span class="md-snackbar-text">Gespeichert</span><span class="md-snackbar-action-wrap"><button type="button" class="md-btn md-snackbar-action">Rückgängig</button></span><button type="button" class="md-btn md-snackbar-close">Schließen</button></div>
```

Notes:

- Actions/close are real `<button type="button">` (native Tab +
  Enter/Space for free, name from content) reusing the `md-btn` metric
  base (height 2.5 rem, full-round radius) with snackbar-specific
  colour classes — *not* `button(…, ButtonVariant::Text, …)`, whose
  `primary` colour fails on the inverse container (§3), and not the
  existing `button()` at all, because its label/onclick are fixed at
  build time while ours must read queue state at click time (§5.4).
- The action wrapper span (not the button) carries the shown/hidden
  class so "no action" is `display:none` on a non-live element (§5.2),
  and the button itself always exists — `View` structure never changes.
- Attribute order in SSR output follows builder insertion order
  (`role`, then `class` from the bound signal) — tests should assert
  substrings/structure, not byte equality with the author's machine,
  following the existing `filled_button_markup` precedent of pinning
  exact strings only where the builder order is the contract.

CSS classes to add in S2 (`MATERIAL_CSS`, `var(--md-*)` only, so
light/dark remain a class swap): `.md-snackbar`,
`.md-snackbar-hidden`, `.md-snackbar-text`, `.md-snackbar-action`,
`.md-snackbar-close`, `.md-snackbar-action-wrap`,
`.md-snackbar-action-hidden`. Action style:
`background:transparent; color:var(--md-inverse-primary)`;
close style: `background:transparent; color:var(--md-inverse-on-surface)`;
both keep `.md-btn` padding/height, so targets stay ≥ 2.5 rem.

## 7. Accessibility checklist (against `docs/a11y.md`)

- [ ] Persistent `role="status"` live region, mounted before any
      message; never `display:none` (§5.2). Closes the "no live
      regions" gap flagged in `docs/a11y.md` for snackbar.
- [ ] No focus steal on show; action/close reachable by Tab in DOM
      order; unfocusable while hidden (`visibility:hidden`, §5.2).
- [ ] Message announced as text; state never conveyed by colour alone
      (no severity colour variants in v1, §3).
- [ ] Contrast: message/close 11.53/10.14, action 7.69/4.99 (computed,
      §3) — all AA. Add these pairings to the contrast canary proposed
      in `docs/a11y.md` when that lands.
- [ ] Targets: action/close use `md-btn` height (2.5 rem = 40 px,
      passes WCAG 2.5.8 AA 24 px; same known AAA trade-off as `button`).
- [ ] Auto-dismiss: content is never sole-copy critical info (§1);
      close button + programmatic dismiss are the adjustable-timing
      escape (WCAG 2.2.1). Pause-on-hover deferred (§5.3, §9).
- [ ] 200 % zoom / text spacing: `max-width` in rem, `flex-wrap`,
      `min-height` not fixed height — reflow, not clipping.
- [ ] No animation in v1 → no `prefers-reduced-motion` regression
      (§3). Any future animation must honour it (`docs/a11y.md`).
- [ ] Verification before done: markup tests (S1/S5), one keyboard-only
      pass (Tab to action/close, Enter/Space), one screen-reader pass
      (announce on show, silence on idle), light + dark visual check.

## 8. Implementation tickets (one file each, per `AGENTS.md`)

| # | File | Change |
|---|---|---|
| S1 | `crates/lumen-material/src/snackbar.rs` | New, unwired module (house pattern of `switch.rs`/`checkbox.rs`): `SnackbarQueue`, `SnackbarDuration`, `SnackbarTimer`, `snackbar_host()` per §4–§6, in-file unit tests (idle markup, show → visible message + classes, FIFO advance on dismiss, stale `dismiss_if_current` no-op, action invocation order incl. action-shows-new-entry, overflow drops oldest queued, `render_to_string` snapshot while current). No `lib.rs` edit. |
| S2 | `crates/lumen-material/src/lib.rs` | Integration ticket: `pub mod snackbar;`, re-exports, and the §6 classes in `MATERIAL_CSS` (`--md-inverse-*` variables already emitted by `Palette::to_css_vars`). |
| S3 | `crates/lumen-web/Cargo.toml` | Verify `Window::set_timeout_with_callback` is available under the existing `Window` feature; if a further feature is required, add it here (explicit Cargo exception, `AGENTS.md` rule 1 — same precedent as forms F2). |
| S4 | `crates/lumen-web/src/lib.rs` | `pub fn snackbar_timer() -> SnackbarTimer`-shaped factory: wasm32 implementation via `set_timeout_with_callback` + `Closure` (scheduler lifetime follows the existing `cb.forget()` scaffold until ROADMAP #43; stale firings are already harmless per §5.3); native fallback returns the no-op timer. Queue logic stays in `lumen-material`. |
| S5 | `crates/lumen-material/tests/snackbar.rs` | Public-API tests (no `lib.rs` edit needed): build host, `show`/`show_with_action`, assert `render_to_string`; extract the action button's stored `onclick` from the built `View` and invoke it (forms-F5 strategy) → action ran once, next queued entry visible; overflow and stale-id cases. |
| S6 | `examples/snackbar.rs` | Unwired sketch (forms-F7 pattern): save button → `show_with_action("Gespeichert", "Rückgängig", …)`; overflow burst (enqueue 7) to eyeball the cap. Eyeball-checked, not built. |
| S7 | `docs/components.md` | Add the `snackbar_host`/`SnackbarQueue` section + row in the component table (separate docs ticket, one file). |

### Acceptance criteria

- `cargo test -p lumen-material -p lumen-web` green (incl. S1/S5);
  `cargo build -p lumen-demo --target wasm32-unknown-unknown --release`
  still succeeds (S3/S4 must not break the wasm build).
- Manual WASM pass (document, don't automate in v1): show Short/Long/
  Indefinite; burst of 3 shows advances FIFO on timeout, action, and
  close; action that itself shows a follow-up message displays it next;
  manual dismiss makes the pending timer firing a no-op; idle host is
  invisible and its buttons unreachable by Tab; screen-reader announce
  on show in light and dark.

## 9. Alternatives considered and open questions

Alternatives:

- **Single replace-in-place message signal, no queue** — rejected:
  bursts silently lose messages and, worse, pending Undo actions;
  §5.6 FIFO exists precisely for the action case.
- **Stacked visible snackbars (Mitschrift `Notices` style)** —
  rejected *for this component*: M3 mandates one at a time, and a
  stack with independent lifetimes is the banner pattern (§1), which
  Lumen should build as its own component rather than overloading the
  snackbar queue.
- **Per-call-site visibility signal + `when()`** — rejected: `when()`
  is a build-time snapshot (§2); each screen would re-implement queue,
  timer, and live-region logic badly. One host, one queue.
- **CSS keyframe auto-hide (animation ends → hidden)** — rejected:
  the queue cannot advance on a CSS timeline, screen-reader timing
  becomes uncontrollable, and it is the first animation in the
  stylesheet (§3). The injected timer keeps dismissal a state
  transition, not a paint effect.
- **Timer thread/sleep in `lumen-core`** (`std::time` + spawned
  thread) — rejected: wasm32 has no threads or blocking sleep; the
  platform seam belongs in `lumen-web` (§5.3), mirroring how
  `lumen-view`/`lumen-web` split target-independent tree from DOM.
- **`display:none` hidden state** — rejected for the live region
  (§5.2); kept only for the non-live action wrapper.
- **Reusing `button(…, ButtonVariant::Text, …)` for action/close** —
  rejected on contrast (2.03/1.32, §3) and on fixed-at-build handlers
  (§6).

Open questions (decide in follow-up tickets, not blockers for S1–S7):

- **Pause on hover/focus** once `lumen-view` gains non-click event
  slots (cf. forms §6 `on_blur`); until then `Long` + close button are
  the mitigation (§5.3).
- **Coalescing** repeated identical messages (restart timer instead
  of enqueueing a duplicate) and whether `dismiss_if_current` should
  expose the dismiss *reason* to a future completion callback.
- **Severity variants** with a computed-safe palette pairing
  (`error_container`/`on_error_container` exists at 7.22/7.24) — only
  with a contrast canary row (§7).
- **Position** bottom-start (M3 desktop convention) vs bottom-centre
  (chosen, §3, for mobile-first parity with Mitschrift).
- **Async actions** (`FnOnce` returning a future) once a task runtime
  exists; v1 is sync-only like forms submit.
- **`MAX_QUEUED_PENDING = 5`** is a judgement call (§5.6); revisit
  with real usage, it is one constant in `snackbar.rs`.
