# Forms design: controlled inputs, validation, submit

Status: **design proposal** (§§1–8 retained as the original proposal);
implementation has since landed in part — see *Implementation status
(2026-12-14)* below, which supersedes §1's "current state" snapshot.
This document defines the target API so the implementation tickets
below can be worked in parallel (each exactly one file, per
`AGENTS.md`). Priorities follow `AGENTS.md`:
**Performance > Readability > Design** (Material 3, seed `#4F5BD5`).

## Implementation status (2026-12-14)

Verified 2026-12-14 by grep/file inspection of the code (`oninput` /
`on_input` / `on_submit` / `onsubmit` in `lumen-view`, `lumen-web` and
`lumen-material`; `bound_text_field`; the `submit_button` signature).
§1 describes the pre-implementation state and is historical.

| Ticket | Status | Evidence / divergence |
|---|---|---|
| F1 | Done | `crates/lumen-view/src/lib.rs`: `Element.on_input`/`on_submit` (lines 55–56), builder fields and `None` defaults (lines 93–104), `ElementBuilder::oninput`/`onsubmit` (lines 152–160), wired in `build()` (lines 186–187). Tests in `crates/lumen-view/tests/forms_builder.rs` (handler stored/invoked, defaults `None`, SSR output unchanged). Builder methods are `oninput`/`onsubmit` only — no snake_case `on_input`/`on_submit` builder aliases. |
| F2 | Done | `crates/lumen-web/Cargo.toml:20`: web-sys features include `HtmlInputElement` and `HtmlTextAreaElement`. |
| F3 | Done | `crates/lumen-web/src/lib.rs`: `input` listener reads the target's value property for `HtmlInputElement`/`HtmlTextAreaElement` (lines 171–187); `submit` listener calls `prevent_default()` then the handler (lines 188–196); bound `value` on `input`/`textarea` is synced to the guarded value *property* (§2.1, lines 144–157). Native `mount` fallback remains a no-op string render (lines 86–94). Divergence from the §3.2 sketch: listeners are owned by `Mount`/`ListenerGuard` and removed on drop (lines 30–69), not leaked via `cb.forget()`. |
| F4 | Done with divergence | `crates/lumen-material/src/components.rs`: `text_field` now wires `.oninput(on_input)` (line 103; the `let _ = on_input;` discard is gone) and `bound_text_field(label, value)` exists (lines 111–114) exactly as proposed. `submit_button` exists but **its signature diverges from §3.3's original proposal** — see the note below §3.3 and the table note. The proposed private `button_cls` extraction was **not** done: the variant→class `match` is duplicated in `button()` (lines 23–28) and `submit_button()` (lines 44–49); there is no `button_cls` symbol. |
| F5 | Pending as written (covered inline) | `crates/lumen-material/tests/forms.rs` **does not exist**. The specified cases are covered instead by inline `#[cfg(test)]` tests in `crates/lumen-material/src/components.rs` (lines 142–198): `submit_button_markup` (`type="submit"`), `bound_text_field_oninput_updates_signal` (invoke extracted `on_input` → signal set → `render_to_string` shows new `value`), and `text_field_oninput_invokes_handler` (uppercase transform). Moving them to `tests/forms.rs` remains pending if the ticket's file placement is required. |
| F6 | Done | `crates/lumen-material/src/lib.rs:17`: `bound_text_field` and `submit_button` are re-exported from `components`. |
| F7 | Done as unwired sketch (content stale) | `examples/form.rs` exists, unwired/not built, as specified. Its header and call sites still describe the pre-F1/F3/F4 gap (lines 5–16): it uses a handler-less `<form>` with a plain `button` (`type="button"`, `onclick`) and manual `text_field` closures — not `onsubmit`, `submit_button`, or `bound_text_field`. Refreshing the sketch to the landed APIs remains pending. |

`submit_button` divergence (also corrected in §3.3 and §4 below): the
original proposal was `submit_button(label, variant)` with no handler,
relying solely on the form's `onsubmit`. The code instead requires
`on_click: impl Fn() + 'static`, mirrors `button(label, variant,
on_click)` except for `type="submit"`, and wires `.onclick(on_click)`
(`crates/lumen-material/src/components.rs:39–56`). Callers that let the
form `onsubmit` own the handling must pass a no-op (`|| {}`), as in §4,
rather than attaching the same handler twice.

## 1. Current state and the scaffold gap

What exists today:

| Piece | Where | Behaviour |
|---|---|---|
| `text_field(label, value, on_input)` | `crates/lumen-material/src/components.rs:68` | Emits `<input class="md-field-input" type="text">` with `.bound_attr("value", value)`. The `on_input` closure is **accepted and discarded** (`let _ = on_input;`, line 71). Comment at lines 66-70 calls it a "scaffold TODO". |
| `Element` / `ElementBuilder` | `crates/lumen-view/src/lib.rs:44,80` | Only `on_click: Option<Rc<dyn Fn()>>` exists. There is no `on_input`, `on_submit`, or generic event slot. `render_to_string` walks attrs/children and ignores handlers (correct for SSR). |
| WASM renderer | `crates/lumen-web/src/lib.rs:37-92` | `build()` wires `on_click` via `Closure::wrap` + `add_event_listener_with_callback("click", …)` + `cb.forget()` (line 82, scaffold lifetime). Bound attributes get one `Effect` each that calls `el.set_attribute(name, &sig.get())` (line 71). No `input`/`submit` listener, no `HtmlInputElement`, no value-*property* sync. |
| web-sys features | `crates/lumen-web/Cargo.toml:16` | `Window, Document, Element, Node, Text, HtmlElement, Event, EventTarget`. No `HtmlInputElement` / `HtmlTextAreaElement`. |
| Reactivity | `crates/lumen-core/src/lib.rs` | `Signal` (cheap `Rc` clone, `get` tracked / `get_untracked` untracked, `set` always notifies), `Computed<T: Clone + PartialEq>` with dedup-notify, `Effect` (drop = dispose), `batch()`. No VDOM: one effect per text/attribute binding (`AGENTS.md`). |
| Known binding limitation | `examples/demo/src/lib.rs:19-26` | `View::Dynamic` and `bound_attr` take `Signal<String>` only, not `Computed<String>`; the demo mirrors a `Computed` into a signal with an `Effect`. The validation pattern in §5 works around the same limitation. |

**Consequence today:** typing in a rendered `text_field` changes only the
DOM node. The signal never sees it, validation cannot react, and a later
programmatic `signal.set(...)` overwrites the attribute (the *default*
value) rather than necessarily the current value. SSR snapshots look
correct, which masks the gap in native tests.

## 2. Controlled-input contract

One source of truth: **the `Signal<String>`**. The DOM `<input>` is a
projection of it in both directions:

```
WASM keystroke            SSR / native tests
-------------------       ------------------------------
browser edits DOM         render_to_string uses
  value property            sig.get_untracked()
        |
        v  "input" event (lumen-web listener)
renderer reads target.value()
        |
        v  on_input(String) closure
app handler: sig.set(v)     (tests call the stored handler directly)
        |
        v  Signal::notify_all()
   +----+-------------------+
   |    |                   |
value   validation         other Dynamic/bound readers
effect  Computed/Effect    (preview text, counters)
   |
   v  guard: if DOM value != sig value, write property
DOM value corrected (no-op when echo is identical)
```

Rules that follow from "signal is truth":

1. **The handler may transform or reject input.** `on_input` receives the
   raw string; the app decides what lands in the signal (uppercase it,
   cap length, strip digits). If the handler sets a different string —
   or nothing — the value effect rewrites the DOM property to the signal
   value. That correction *is* controlled behaviour; an uncontrolled
   field (DOM as truth) is explicitly out of scope for v1.
2. **Programmatic resets work.** `name.set(String::new())` after a
   successful submit clears the visible field via the same effect.
3. **No re-render.** Only effects subscribed to the changed signals run:
   the one value binding, plus whatever validation/preview derivations
   read the signal directly. Cost per keystroke is O(affected), matching
   the existing perf model. No tree walk, no diffing.

### 2.1 The caret / echo problem (must be handled in the renderer)

`Signal::set` notifies unconditionally (there is no equality check in
`set`, cf. ROADMAP #4), so every keystroke re-runs the value effect even
when the handler echoed the identical string back. Two renderer details
keep that harmless:

- Sync the **`value` property**, not the attribute, for
  `<input>`/`<textarea>`: `set_attribute("value", …)` only sets the
  *default* value and will not overwrite what the user typed once the
  field is dirty. Generic bound attributes keep the current
  `set_attribute` path.
- **Guard the write:** `if input.value() != v { input.set_value(&v) }`.
  Identical echo (the common case) touches no DOM state, so the caret
  never jumps; transformed/rejected input (handler set something else)
  is corrected exactly once.

SSR is unaffected: `render_to_string` still emits `value="…"` from
`get_untracked()`, which is the correct initial/default value in HTML.

## 3. Proposed API — Phase 1 (wiring, no breaking change)

Existing names/signatures stay (`text_field`, `onclick`, `bound_attr`,
`signal`, `Effect`, `el`, `render_to_string` — `AGENTS.md` rule 7).
Additions mirror the `on_click` pattern exactly:

### 3.1 `lumen-view`: two more handler slots on `Element`

```rust
pub struct Element {
    pub tag: String,
    pub attrs: Vec<(String, AttrValue)>,
    pub children: Vec<View>,
    pub on_click: Option<Rc<dyn Fn()>>,
    pub on_input: Option<Rc<dyn Fn(String)>>,   // new
    pub on_submit: Option<Rc<dyn Fn()>>,        // new
}

impl ElementBuilder {
    /// `el("input").oninput(move |v| sig.set(v))` — name parallel to
    /// the existing `.onclick(...)`.
    pub fn oninput(mut self, f: impl Fn(String) + 'static) -> Self { /* … */ }

    /// `el("form").onsubmit(move || { … })`
    pub fn onsubmit(mut self, f: impl Fn() + 'static) -> Self { /* … */ }
}
```

A generic `Rc<dyn Fn(Event)>` slot is deliberately **not** proposed for
v1: it would leak `web-sys` types into `lumen-view`, which must stay
target-independent (SSR/native tests). Typed, erased closures keep the
view tree plain data. The cost is one extra `Option` per element —
same shape as `on_click` today.

Native/SSR semantics: handlers are stored, never invoked by
`render_to_string` (same as `on_click` today). Because `Element` fields
are `pub`, native tests can extract and invoke `on_input` directly —
that is the test strategy in §7.

### 3.2 `lumen-web`: `input` + `submit` listeners, property sync

Requires a Cargo ticket (explicit exception to `AGENTS.md` rule 1) to
add web-sys features `HtmlInputElement` and `HtmlTextAreaElement` to
`crates/lumen-web/Cargo.toml`.

In `build()`, next to the existing click wiring (same `cb.forget()`
scaffold lifetime — listener disposal is ROADMAP #43, not this work):

```rust
// "input": read the *property* of the event target, not
// InputEvent.data (data misses deletions, paste, IME commits).
if let Some(handler) = &e.on_input {
    let h: Rc<dyn Fn(String)> = handler.clone();
    let cb = wasm_bindgen::closure::Closure::wrap(Box::new(
        move |ev: web_sys::Event| {
            if let Some(target) = ev.target() {
                if let Ok(input) = target.clone().dyn_into::<web_sys::HtmlInputElement>() {
                    h(input.value());
                } else if let Ok(area) = target.dyn_into::<web_sys::HtmlTextAreaElement>() {
                    h(area.value());
                }
            }
        }) as Box<dyn FnMut()>);
    let _ = el.add_event_listener_with_callback("input", cb.as_ref().unchecked_ref());
    cb.forget(); // scaffold: listeners live with the page
}

// "submit": SPA forms never navigate. The renderer owns
// prevent_default so app handlers stay plain Fn().
if let Some(handler) = &e.on_submit {
    let h: Rc<dyn Fn()> = handler.clone();
    let cb = wasm_bindgen::closure::Closure::wrap(Box::new(
        move |ev: web_sys::Event| {
            ev.prevent_default();
            h();
        }) as Box<dyn FnMut()>);
    let _ = el.add_event_listener_with_callback("submit", cb.as_ref().unchecked_ref());
    cb.forget();
}
```

And in the bound-attribute loop, special-case `value` on
`input`/`textarea` to the guarded property sync from §2.1; every other
attribute keeps the existing `set_attribute` effect. The hack is
contained in the renderer: builders and SSR see no difference.

### 3.3 `lumen-material`: finally wire `text_field`, add two helpers

```rust
/// Existing signature, now actually wired (remove `let _ = on_input;`).
pub fn text_field(label: &str, value: Signal<String>,
                  on_input: impl Fn(String) + 'static) -> View {
    el("label").class("md-field")
        .child(el("span").class("md-field-label").child(text(label.to_string())).build())
        .child(
            el("input")
                .class("md-field-input")
                .attr("type", "text")
                .bound_attr("value", value)
                .oninput(on_input)              // <-- the fix
                .build(),
        )
        .build()
}

/// Ergonomic two-way field: typing writes the signal; the signal
/// drives the DOM. Prefer this unless the handler must transform,
/// reject, or observe raw input.
pub fn bound_text_field(label: &str, value: Signal<String>) -> View {
    let writer = value.clone();
    text_field(label, value, move |s| writer.set(s))
}

/// Form submit button: `type="submit"` instead of `button()`'s
/// `type="button"`; click handler wired the same way.
pub fn submit_button(
    label: impl Into<View>,
    variant: ButtonVariant,
    on_click: impl Fn() + 'static,
) -> View {
    let cls = match variant {
        ButtonVariant::Filled => "md-btn md-btn-filled",
        ButtonVariant::Tonal => "md-btn md-btn-tonal",
        ButtonVariant::Outlined => "md-btn md-btn-outlined",
        ButtonVariant::Text => "md-btn md-btn-text",
    };
    el("button")
        .attr("type", "submit")
        .class(cls)
        .onclick(on_click)
        .child(label.into())
        .build()
}
```

As landed, `submit_button` diverges from the original proposal in this
section (which had no handler and relied solely on the form's
`onsubmit`): it requires `on_click` and wires `.onclick(on_click)`.
No `button_cls` helper was extracted — the variant→class `match` is
duplicated in `button()` and `submit_button()` in the code.

## 4. Submit handling

A form is just `el("form").onsubmit(…)`. Flow:

1. User presses Enter in a text input, or activates a
   `submit_button` (`type="submit"`).
2. Browser fires `submit` on the form; the renderer listener calls
   `prevent_default()` (no navigation/reload in the SPA) and invokes
   the app handler. The handler is `Fn()` — it reads current values
   with `get_untracked()` (handlers run outside any effect; tracked
   reads there would subscribe nothing useful and confuse readers).
3. Handler pattern: mark `submitted` so validation errors become
   visible (§5), re-check validity, bail out if invalid; otherwise
   act (persist, navigate, reset) and clear `submitted`/fields.

```rust
let on_submit = {
    let name = name.clone();
    let submitted = submitted.clone();
    move || {
        submitted.set(true);                       // reveal errors
        if validate_name(&name.get_untracked()).is_some() {
            return;                                // invalid: errors now visible
        }
        // … success path (sync in v1, see below) …
        batch(|| {
            name.set(String::new());
            submitted.set(false);
        });
    }
};

el("form").onsubmit(on_submit)
    .child(bound_text_field("Name", name.clone()))
    .child(submit_button("Speichern", ButtonVariant::Filled, || {})) // no-op: form onsubmit owns handling (see §3.3)
    .build()
```

Notes:

- **Sync only in v1.** `on_submit` is `Fn()`, not async; there is no
  task runtime in core. An async submit (fetch + pending state) needs
  its own design ticket later; a `submitting` signal can be added then
  without changing this API.
- **`batch()`** around multi-signal resets coalesces the resulting
  effect runs (existing core API), keeping submit O(affected).
- **Native/SSR:** a rendered `<form>` without the WASM listener does a
  real browser GET navigation. Progressive-enhancement form posts are
  out of scope; v1 forms are SPA-only, and `render_to_string` output is
  for tests/snapshots.
- **Disabled submit button is deferred.** Boolean attributes are the
  trap: a bound `disabled="false"` still disables in HTML. Supporting
  `disabled` properly means the renderer learns "empty string removes
  the attribute" for boolean names. Track as a follow-up; v1 guards in
  the handler instead (invalid submit is a no-op that reveals errors).

## 5. Validation signal pattern

No validator framework. Validation = pure function + `Computed` +
visibility state + the existing `Signal<String>` mirror workaround:

```rust
fn validate_name(v: &str) -> Option<String> {
    if v.trim().is_empty() { return Some("Name ist erforderlich".into()); }
    if v.trim().chars().count() < 2 { return Some("Mindestens 2 Zeichen".into()); }
    None
}

let name = signal(String::new());
let submitted = signal(false);

// Raw validity, always computed. Computed<T: Clone + PartialEq>
// dedups notifications, so unchanged errors don't re-run readers.
let raw_error = Computed::new({
    let name = name.clone();
    move || validate_name(&name.get())
});

// Visible error text. "" = nothing shown. Written by one Effect that
// reads raw_error + submitted (tracked), never reads error_text.
let error_text = signal(String::new());
let _keep_alive = Effect::new({
    let raw_error = raw_error;              // moved in; Computed has no Clone (see below)
    let submitted = submitted.clone();
    let error_text = error_text.clone();
    move || {
        let show = submitted.get();
        error_text.set(match (show, raw_error.get()) {
            (true, Some(e)) => e,
            _ => String::new(),
        });
    }
});
std::mem::forget(_keep_alive); // scaffold keep-alive, same spirit as
                               // examples/demo forgetting Mount.
                               // Proper owner/scope: ROADMAP #10.
```

Then bind the plain signal — `Dynamic` and `bound_attr` already accept
`Signal<String>`:

```rust
fragment([
    text_field("Name", name.clone(), {
        let n = name.clone();
        move |v| n.set(v)                     // or: bound_text_field
    }),
    el("span").class("md-field-error")
        .attr("role", "alert")
        .child(error_text.clone())            // Dynamic(Signal<String>)
        .build(),
])
```

Pattern rules worth stating explicitly:

- **Separate raw validity from visibility.** `raw_error` answers "is
  it valid", `submitted` (and optionally a per-field `touched` flag,
  §6) answers "may I show it". Showing errors on the very first
  keystroke is the usual failure mode this avoids; clearing happens
  automatically because the mirror effect re-runs when `raw_error`
  changes after submit.
- **One pure `validate_*(&str) -> Option<String>` per field**, reused
  by the `Computed` and by the submit handler. This sidesteps
  `Computed`'s lack of `Clone` (it cannot be cloned into both the
  mirror effect and the submit closure) without duplicating rules.
  Adding `impl Clone for Computed` is a possible core follow-up, not
  required here.
- **Handlers use `get_untracked()`**; derivations use `get()` inside
  `Computed`/`Effect`. Mixing them up is the one real footgun — the
  codebase already documents this split in `lumen-core`.
- **Material error styling (Phase 2, additive):** add to
  `MATERIAL_CSS` (uses the existing `--md-error` palette variable):
  `.md-field-error{font-size:.75rem;color:var(--md-error)}` and
  `.md-field-input[aria-invalid="true"]{outline-color:var(--md-error)}`.
  A `text_field_with_error(id, label, value, on_input, on_blur, error,
  aria_invalid)` helper that renders `id` + `aria-describedby="{id}-error"`
  + `role="alert"` span belongs in Phase 2 — it needs a stable id
  convention and the `on_blur` slot below; Phase 1's manual span above
  is fully sufficient.
- **A11y:** error text must not be colour-only. Minimum: visible text +
  `role="alert"` (announces on insertion) on the error node;
  `aria-invalid`/`aria-describedby` wiring with the Phase 2 helper.
  The wrapping `<label>` in `text_field` already associates label and
  input implicitly — keep that structure.

## 6. Deferred / open questions

- **`on_blur` / `touched`:** per-field "show error after first blur"
  wants an `.onblur(impl Fn())` slot + `"blur"` listener, mirroring
  `oninput`. Cheap and parallel; scheduled as Phase 1b because
  `submitted`-only visibility already covers the submit flow and
  `text_field`'s signature should not grow a third closure casually.
  `focusout` (bubbling) vs `blur` choice matters if handlers move to
  the `<label>` wrapper — decide in that ticket.
- **Other input kinds:** `<textarea>` value sync rides the same
  `on_input(String)` slot (already in §3.2). `<select>` (`change`
  event, selected value) and checkbox/radio (`checked` *property*,
  boolean) do **not** fit the string slot cleanly — separate designs,
  not blockers for text fields.
- **IME composition:** `input` fires during composition with partial
  text; reading the property is still correct for controlled display,
  but composing text should arguably not trigger validation.
  `compositionend` handling is a follow-up if CJK input matters.
- **Echo suppression API:** if profiling shows per-keystroke effect
  runs matter, the fix belongs in `Signal::set` (equality check,
  ROADMAP #4), not in form code. The §2.1 guard keeps v1 correct
  regardless.
- **Listener disposal:** `cb.forget()` leaks listeners with the page,
  consistent with existing click handling (ROADMAP #43). Forms do not
  worsen this; they inherit it honestly.

## 7. Implementation tickets (one file each, per `AGENTS.md`)

| # | File | Change |
|---|---|---|
| F1 | `crates/lumen-view/src/lib.rs` | `Element.on_input`/`on_submit` + `ElementBuilder::oninput/onsubmit`; unit test: builder stores handlers, `render_to_string` unchanged. |
| F2 | `crates/lumen-web/Cargo.toml` | Add web-sys features `HtmlInputElement`, `HtmlTextAreaElement` (explicit Cargo exception). |
| F3 | `crates/lumen-web/src/lib.rs` | `input`/`submit` listeners (§3.2), guarded value-property sync (§2.1). Native `mount` fallback stays a no-op; existing native test must still pass. |
| F4 | `crates/lumen-material/src/components.rs` | Wire `.oninput(on_input)` in `text_field` (delete `let _ = on_input;`), add `bound_text_field`, `submit_button`, private `button_cls`. |
| F5 | `crates/lumen-material/tests/forms.rs` | Native tests (new test file, no `lib.rs` edit): extract the `input` element's `on_input` from the built `View`, invoke it → signal set → `render_to_string` shows new `value="…"`. Transform case: handler uppercases → signal and re-render show transformed value. `submit_button` renders `type="submit"`. |
| F6 | `crates/lumen-material/src/lib.rs` | Re-export `bound_text_field`, `submit_button` (integration ticket, after F4 lands). |
| F7 | `examples/form.rs` | Unwired sketch of §4+§5 (ROADMAP #58) — doc-checked by eye, not built. |

Phase 1b/2 follow-ups (separate tickets): `onblur` slot + listener;
`MATERIAL_CSS` error rules + `text_field_with_error`; boolean-attribute
removal for `disabled`; `Computed: Clone`.

### Acceptance criteria

- Native: `cargo test -p lumen-view -p lumen-web -p lumen-material`
  green, including F5's handler-invocation tests.
- Manual WASM (document, don't automate in v1): typing, backspace and
  paste update the signal and dependent text live; a digits-only
  rejecting handler visibly corrects the field without caret jumps on
  accepted input; programmatic reset clears the field; Enter and the
  submit button fire one handler call with **no page reload**; empty
  submit reveals the error, typing a valid value clears it; correcting
  the value after a failed submit and resubmitting succeeds.

## 8. Alternatives considered

- **Generic event enum** (`Rc<dyn Fn(Event)>` with
  `Event::Input(String) | Event::Submit | …`): rejected for v1 —
  pushes wasm/browser concepts into the target-independent view tree
  and costs readability at every call site. Revisit if the third
  handler kind appears.
- **`change` instead of `input`:** rejected — `change` fires on blur/
  commit, so validation/previews would lag a keystroke behind and
  paste handling differs per browser. `input` is the standard
  controlled-component event.
- **Reading `InputEvent.data`:** rejected — `data` is the inserted
  fragment only; deletions, paste, autofill and IME commits are
  missing or special-cased. The target's value property is always the
  full current string, which is what a `Signal<String>` wants.
- **Uncontrolled fields + `FormData` read on submit:** rejected as
  the primary model — it abandons live validation and the
  one-effect-per-binding perf story, and `FormData` needs extra
  web-sys surface. It remains possible later as an opt-in for plain
  HTML forms; nothing in this design precludes it.
- **A form-state struct/store:** not proposed. Per-field signals plus
  the §5 pattern compose with `batch()` and `Computed` chains the
  app may already have (cf. `examples/store.rs` sketch, ROADMAP #9);
  a dedicated abstraction can be extracted once a second real form
  exists.
