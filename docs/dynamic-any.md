# DynamicAny evaluation: generic text vs. String-only `Dynamic`

Status: **evaluation only, no implementation.** Ticket #56
(`docs/roadmap-0.2.md:67`): only the decision needed for Forms, with text
inputs first. Priorities per `AGENTS.md`: **Performance > Readability >
Design**. This document changes no API; the phased plan in §7 is a
proposal for separate one-file tickets.

## 1. Decision

1. **Reject a generic `View<T>` / `Dynamic<T>` enum variant** (§3, option B).
   It cannot hold the heterogeneous trees Lumen builds today and would
   retype every component signature.
2. **Keep String-only as the 0.2 normal case** (option A):
   `View::Dynamic(Signal<String>)` and `AttrValue::Bound(Signal<String>)`
   stay the canonical bindings. Forms needs are strings by construction
   (text-input values, validation messages; `docs/forms.md` §2), and
   `docs/roadmap-0.2.md:127-128` already scopes generic signal values out
   of 0.2 except where Forms requires them. It does not.
3. **If generic text is pursued after 0.2, do it additively with type
   erasure** (option C): a new erased text variant plus an explicit
   constructor for `Signal<T>` where `T: Display + Clone + 'static`, text
   nodes only, existing String payloads untouched. Unifying the payloads
   later (option D) is a separate, measurement-gated decision.
4. **Generic `Display` does not solve the `Computed` mirror** (§6.3). Do
   not sell the erased `Signal<T>` source as a fix for binding a
   `Computed` directly; that is a different source-type decision.

## 2. What exists today, and why it is String-only

The whole view tree is plain, non-generic data
(`crates/lumen-view/src/lib.rs:56-65`): `Element`, `Text(String)`,
`Dynamic(Signal<String>)`, `Fragment(Vec<View>)`, `Empty`. Heterogeneous
children are the norm — a tree mixes static text, a `Signal<String>`
label, and (after projection) any number of other nodes in one
`Vec<View>`. Both renderers walk that one tree:

- SSR (`render_to_string`, `crates/lumen-view/src/lib.rs:199-218`):
  `Dynamic` and `Bound` are read with `get_untracked()` and escaped into
  the output buffer.
- wasm32 (`crates/lumen-web/src/lib.rs:49-81`): one text node / one
  `set_attribute` per binding, plus one `Effect` per binding that
  re-reads with `get()` and rewrites only that node (see
  `docs/perf-model.md` §1.1). Effects live in the returned `Mount`.

The String-only surface is small and closed: the two variant payloads
(`lumen-view/src/lib.rs:28,62`), the two `From<Signal<String>>` impls
(lines 41-45, 77-81) that make `.child(sig.clone())` and
`.attr(name, sig.clone())` work, and `bound_attr` (line 130). Consumers
are likewise string-shaped because their sinks are: `text_field` takes
`Signal<String>` (`crates/lumen-material/src/components.rs:68`), the
router's current route is a `Signal<String>`
(`crates/lumen-router/src/lib.rs:73,104`).

The known cost of String-only is projection boilerplate. A
`Signal<i64>` counter cannot be a child; the demo derives a
`Computed<String>` and mirrors it into a `Signal<String>` with a
hand-kept `Effect` (`examples/demo/src/lib.rs:14-26`), and
`docs/forms.md:19` / `docs/signals.md:188-214` document the same mirror
for validation text. The mirror effect handle must be kept alive or the
UI freezes silently — a real lifetime footgun, but a documented one.

Note what DOM/HTML sinks are: text nodes and attribute values are
strings. String-only puts the formatting decision in application code,
where the format spec (precision, padding, locale-shaped text) is
visible. Any generic design moves that decision into the binding; the
question is who formats, when, and how often — not whether formatting
happens.

## 3. Options

### Option A — String-only (status quo)

Keep both payloads `Signal<String>`; non-string values are projected by
the caller, today via a `Computed<String>` plus mirror effect, or a
manual formatting effect into a `Signal<String>`.

- Call syntax: `.child(label_sig.clone())` for strings; mirrors for
  everything else.
- One renderer path per binding kind, no dispatch beyond the effect
  closures the framework already uses. SSR escapes the cloned string
  directly; wasm passes `&String` to `set_data`/`set_attribute`.
- Formatting cost is paid once per source change when mirrors are
  shared, regardless of how many bindings read the result (see §5).

### Option B — Generic enum: `View<T>` with `Dynamic<T: Display>`

Rust enum variants cannot carry a type parameter the enum does not
declare, so this forces `View<T>` (and `Element[T]`, `Fragment(Vec<View<T>>)`
etc.) for the whole tree.

- **Heterogeneity breaks.** One `Vec<View<T>>` admits exactly one `T`.
  A page showing a `Signal<String>` name next to a `Signal<i64>` counter
  next to a `Signal<bool>` badge — the ordinary case, and today's demo
  shape — cannot be expressed. Nesting differently-parameterised trees
  inside `Element.children` fails the same way.
- **API breakage everywhere.** Every `fn(...) -> View` component,
  the builders, `each`, and both renderers' matches become generic;
  `View` changes arity for all existing users, against `AGENTS.md`
  rule 7's no-remove/no-rename spirit for public API.
- **Code growth per type.** Each instantiated `T` monomorphises the
  render walks and the wasm effect closures. Distinct types in real
  apps (several integer widths, `bool`, floats, enums) multiply code
  the crate otherwise writes once, pressuring the wasm budget
  (`docs/perf-budget.md` #4) and compile times.

The only attractive property — no trait-object dispatch in the hot
path — does not rescue the structural problem. **Rejected.**

### Option C — Type-erased source, added alongside String (recommended post-0.2 path)

Keep `Dynamic(Signal<String>)` and `Bound(Signal<String>)` exactly as
they are. Add one erased text variant (working name `DynamicAny`)
holding an opaque source object, plus an explicit constructor
(working name `dyn_text`) accepting a `Signal<T>`. Erasure happens at
construction: the source signal clone is boxed behind a private,
sealed trait object with two operations — *tracked* format (used by
the wasm binding effect, must call `get()`) and *untracked* format
(used by SSR and at mount, must call `get_untracked()`). Both format
into a caller-supplied buffer, never via an allocating `to_string()`
(§5.2). The trait stays private so no user implementation can confuse
the tracked/untracked contract; users only see the opaque type and the
constructor.

Bounds are wider than the shorthand "`T: Display`": the source needs
`T: Clone` because `Signal::get()` clones (`crates/lumen-core/src/lib.rs:104-114`),
`T: Display` to format, and `T: 'static` because erased sources and
effect bodies are `'static` (`Effect::new`, `lumen-core/src/lib.rs:201`).

- Existing `.child(string_sig.clone())` keeps using the fast String
  path unchanged. Non-string text opts in visibly:
  `.child(dyn_text(count.clone()))`.
- The renderer gains one additional match arm in each of
  `lumen-view` (SSR) and `lumen-web` (wasm) — two paths to keep in
  parity and test, the main cost of staying additive.
- Text only in a first step. `bound_attr` stays String-only (§6.2).

### Option D — Type-erased replacement (unify payloads)

Replace both payloads with the erased source, and generalise the
conversions instead of adding a constructor: a single blanket
`From<Signal<T>>` for `View` (and symmetrically for `AttrValue` /
`bound_attr`) with `T: Display + Clone + 'static`. `.child(sig.clone())`
then works for every signal type with no call-site change, and there is
one renderer path.

Costs: pattern-matching users of `View::Dynamic(sig)` /
`AttrValue::Bound(sig)` break (the payload type is public API today);
the String fast path is lost unless measurements prove the erased
String case is within budget (§5.3); and blanket conversions silently
invite `bool`/float attributes and other §6.2 traps. This is a
plausible end state, but as a *first* step it spends the fast path and
the breaking change before any measurement exists. Deferred behind
option C and the gates in §7.

### Adjacent alternatives, evaluated and set aside

- **Closure source** (erased `FnMut() -> String`, or into-buffer form):
  strictly more general than `Signal<T: Display>` — it can bind a moved
  `Computed<T>`, format several signals into one text node, and carry
  format specs. But subscription becomes implicit (the closure must
  remember `get()` vs `get_untracked()` itself; the compiler cannot
  check it), and a returning-`String` closure allocates per run per
  binding. This solves the `Computed` problem, not the `Display`
  problem; if that demand arrives, it deserves its own ticket rather
  than being folded into `DynamicAny`.
- **Mirror helper in `lumen-core`/`lumen-view`** (given a signal and a
  format closure, return the formatted `Signal<String>` plus the
  owning effect handle): zero renderer change, formatting stays
  monomorphised in caller code and is paid once per source change even
  for `k` bindings. But the user must still store the handle (drop =
  frozen UI, the current footgun, merely encapsulated) and every
  binding still pays the extra signal cell and intermediate effect
  run. A reasonable ergonomic patch if demand stays small; inferior to
  option C as the long-term answer because it keeps the per-node
  intermediate run in the update chain.

## 4. API comparison

| Dimension | A: String-only | B: `View<T>` | C: erased, additive | D: erased, unified |
|---|---|---|---|---|
| `.child(Signal<String>)` | unchanged | retyped tree | unchanged (fast path) | unchanged syntax, erased payload |
| `.child(Signal<i64>)` | mirror required | only if whole tree is `i64` | `.child(dyn_text(count.clone()))` | `.child(count.clone())` |
| Mixed-type siblings in one tree | via String mirrors | **impossible** | yes | yes |
| `Computed<String>` direct | no (mirror) | no | no — still needs mirror | no — still needs mirror |
| Custom format (`{:.2}` etc.) | in `Computed`/mirror closure | still needs mirror/`Computed` (Display has no spec) | still needs mirror for specs | same as C |
| `bound_attr` non-string | mirror | tree-wide `T` | stays String in phase 1 | generic, with §6.2 risks |
| Pattern match on payload | unchanged | all matches retyped | String payload unchanged; new arm for exhaustive matches | **breaking**: payload type changes |
| Exhaustive downstream `match` | unchanged | breaking | breaking for matchers without wildcard (new variant) | breaking (payload) |
| Where formatting cost is visible | in types (`Signal<String>`) | hidden in `T` | visible at `dyn_text` call | hidden behind `.child(...)` |

Readability notes: option C's explicit constructor is the only design
that makes the per-update clone+format cost (§5) greppable at the call
site, which suits the project's perf-first ranking. Option D's blanket
`From` is the most convenient syntax and the least informative — any
signal dropped into `.child(...)` silently acquires formatting,
cloning, and `'static`/`Display` bound errors at the conversion site
rather than at the point of intent. Blanket-impl inference itself is
unproblematic (the argument type drives `T`), but error messages for a
non-`Display` or non-`'static` `T` will surface deep in the conversion,
where today the mismatch is a plain type error.

## 5. Performance analysis (analytical; nothing here is measured)

There is no bench harness in the repo yet and the budgets in
`docs/perf-budget.md` are explicitly unmeasured baselines (see its
"Stand der Messtechnik" and regression rule: >20% growth vs. baseline
blocks a merge). All counts below are derived from the code and
`docs/perf-model.md`; they are the hypotheses a prototype must test,
not results.

What does **not** change in any option: the subscription machinery.
One effect per binding, `O(S)` subscriber-vector clone per `set`,
linear dedup in `get()` (`docs/perf-model.md` §1.2, §5.2). Generic or
erased formatting happens *inside* the effect run that already exists.

### 5.1 Per-update cost, wasm text binding (steady state)

Let `k` = bindings sharing one source signal, one `set` per scenario.

| Path | Effect runs | Allocations in binding runs | Extra copies |
|---|---|---|---|
| A, direct `Signal<String>` | `k` | `k` String clones (`get()`), per `docs/perf-model.md` §5.1 | clone → `set_data` |
| A, numeric via shared mirror (`Computed<String>` + mirror) | `k + 2` (computed recompute + mirror + `k` bindings) | 1 format (`to_string`) + 1 `Computed::get` clone + `k` binding clones | formatted string cloned at each hop |
| A, numeric via manual format effect | `k + 1` | 1 format + `k` binding clones | one hop fewer than above |
| C/D, erased `Signal<i64>` (into-buffer, reused scratch) | `k` | ~0 after scratch grows (integer `get()` is a copy; format writes into the per-effect buffer) | value → scratch → `set_data` |
| C/D, erased `Signal<String>` (into-buffer) | `k` | `k` String clones — same as A direct | clone → scratch → `set_data` (one extra copy vs. A) |
| B, generic `Signal<i64>` | `k` | ~0 steady state, like erased | same as erased, minus vtable call |

Conclusions:

- For the common single-binding numeric counter, erased/generic beats
  today's mirror by two effect runs and two string allocations per
  update. That is the entire performance prize, and it is real but
  small: constant-factor, not asymptotic. `O(affected)` is unchanged.
- For `k > 1` bindings of an expensive-to-format value, mirrors win:
  formatting is centralised once (option A rows), while erased/generic
  formats **per binding**. Cheap `Display` impls (integers) don't care;
  a `Display` that builds long strings or does real work per call
  multiplies by `k` — and nothing at the call site warns about it,
  especially under option D.
- Erased `Signal<String>` is never better than today's direct String
  path: same clone allocation, plus a vtable call and an extra copy
  through scratch on wasm. (The wasm effect body is already a
  `Box<dyn FnMut()>` — `crates/lumen-core/src/lib.rs:23` — so the added
  indirection is nested inside an already-indirect call; qualitatively
  minor next to a DOM write, but unmeasured.)

### 5.2 SSR cost

Today each dynamic binding clones its string once (`get_untracked()`)
and escapes it into the output: 1 allocation per binding, the shape
budget #2 (`docs/perf-budget.md`) budgets as `1 + D` allocations for
the 100-dynamic-node reference tree. An erased source that formats
**into the escaping writer over the output buffer** keeps exactly that
count for `T = String` (clone, then `Display` writes straight through
the escape filter — no temporary). An erased source implemented
naively as "format to a temporary `String`, then escape it" doubles
allocations and bytes per binding and likely breaches the >20%
regression rule before any absolute budget is consulted. Into-buffer
formatting is therefore a correctness-of-design requirement, not an
optimisation, and the same applies on wasm (scratch buffer owned by
the effect closure, cleared and reused across runs; allocation only
when capacity must grow).

For non-string `T`, SSR *improves* over the mirror path: erased writes
the formatted value directly into the output with no intermediate
signal and (for `Copy` numerics) no clone allocation at all.

Mount cost (one-time): erasure adds one heap allocation per binding at
construction (the boxed source) versus two `Rc` bumps today —
negligible next to the DOM nodes mount already creates, but it is paid
whenever a view is rebuilt, not only at mount. Wasm mount also formats
twice per binding in every option (initial untracked write, then the
effect's immediate first run; `docs/perf-model.md` §5.6), so an
expensive `Display` pays double at mount regardless of design.

### 5.3 Bundle size and compile time

Option B multiplies renderer/closure code by distinct `T`. Options
C/D instantiate only the per-`T` format glue (and the app's `Display`
impl, which a mirror-based app already contains in its formatting
closure — the code mostly moves, it does not appear). The erased
renderer itself is written once. Expected bundle delta for C/D is
small; expected delta for B grows with type diversity. Both are
hypotheses against budget #4 (demo wasm ≤ 512 KiB raw, aspirational)
and the 20% regression rule — to be measured, not asserted.

### 5.4 Hidden costs the bounds introduce

- `Clone` on `T` is now a per-render cost paid by every binding:
  today only `String` clones are paid, visibly. A heavy `Clone` is
  invisible at a `.child(...)` call site under D, visible under C.
- `Display` runs inside framework code. It must be pure and cheap:
  a `Display` impl that reads signals would subscribe the binding
  effect to extra signals on the tracked path (surprising extra runs)
  and pollute subscribers if ever reached on the untracked path from
  inside an effect. This footgun class does not exist in option A for
  the binding itself (String has no behaviour). Constructor docs must
  state the purity requirement if C/D is built.
- Errors from `fmt::write` into a buffer (a `Display` returning
  `fmt::Error`) need a decided policy — recommendation: render the
  partial output written so far, never panic from a renderer effect.
  Must be settled before implementation, with a test.
- A future by-ref read API in `lumen-core` (the clone-on-read ceiling
  in `docs/perf-model.md` §5.1) would change this calculus more than
  genericity does: it would let even the erased `String` case skip the
  clone. That is a separate core ticket; do not pre-spend it here.

## 6. Semantics and safety

### 6.1 Escaping and tracked/untracked parity

SSR must escape `Display` output exactly as it escapes signal strings
today — a value containing `<script>` or quotes must come out escaped
in both text and attribute position (existing gate:
`crates/lumen-view/tests/escaping.rs:62-86`). Formatting through an
escaping writer (§5.2) gives this by construction; formatting to a
plain temporary and forgetting the escape pass would be an XSS hole,
and parity tests for the new variant are mandatory, not optional.
On wasm, `set_data`/`set_attribute` take the raw formatted string, as
today — no escaping there, by design.

The tracked/untracked split is the one correctness-critical contract:
tracked format inside the wasm effect (subscribes), untracked in SSR
(subscribes nothing; a tracked read during `render_to_string` would
leave phantom subscriptions). Hiding both operations behind a private
sealed trait (option C/D design in §3) is what makes this enforceable;
a public trait would invite inverted implementations that fail
silently (frozen UI, or subscriber pollution).

### 6.2 Attributes are not text

`Display` for attribute values invites traps that String-only avoids
by making the caller spell the string: `Signal<bool>` bound to
`disabled` renders "true"/"false", but HTML boolean attributes disable
by presence — `disabled="false"` still disables (already noted in
`docs/forms.md` §4). Floats render as `NaN`/`inf`/long digit strings;
no format spec is available without a mirror. Recommendation: keep
`bound_attr` String-only through any phase-1 generic work, and treat
generic attributes (if ever) as their own decision covering
boolean-attribute removal semantics.

### 6.3 What generic text does not fix

- **Binding `Computed` directly.** `Computed<T>` is not `Clone` and
  has no untracked read (`crates/lumen-core/src/lib.rs:149-179`), so a
  `Signal<T>`-only erased source leaves the demo/forms mirror fully in
  place. If that mirror is the actual pain, the fix is a closure or
  `Rc<Computed>` source (§3), a separate evaluation.
- **Format specs.** `Display` gives default formatting only; precision,
  padding, and grouping still need a `Computed<String>`/mirror — the
  documented pattern stays necessary and must stay documented.
- **Multi-signal single text nodes.** One node, two signals still needs
  a derived string (adjacent `Dynamic` nodes are the current idiom).
- **Checkbox/select semantics** (`docs/forms.md` §6) are property/event
  problems, not formatting problems; generic `Display` solves none of
  it.

### 6.4 Lifetimes and the existing retention cycle

An erased source holding a `Signal<T>` clone participates in the
retention cycle `docs/perf-model.md` §5.2 already documents (signal
subscribers → computation → closure → signal): disposed bindings are
retained by the signal's append-only subscriber list, now through the
erased source instead of directly. No new leak class, no improvement
either — `Mount` drop semantics are unchanged, and the erased source
needs no separate keep-alive handle (it lives in the `View`, unlike a
mirror effect). That last point is option C/D's real usability win
over option A mirrors: there is no loose `Effect` handle to drop.

## 7. Recommendation and phased migration

**Phase 0 — 0.2 (now): option A, no API change.** `Signal<String>`
remains the binding type everywhere; Forms proceeds on strings. The
mirror pattern stays the documented answer for derived text, with its
keep-alive requirement stated where it is taught
(`docs/signals.md` checklist). Cost: boilerplate for numeric text
continues; benefit: zero risk to the perf budgets before baselines
even exist.

**Phase 1 — additive erased text (only on evidence, §8): option C.**
Explicit constructor, text nodes only, String path retained,
into-buffer formatting, private sealed trait. Call-site migration:

| Today | Phase 1 |
|---|---|
| `.child(label_sig.clone())` (`Signal<String>`) | unchanged |
| mirror for `Signal<i64>` counter | `.child(dyn_text(count.clone()))`; mirror and its handle deleted |
| `Computed<String>` mirror | unchanged (out of scope, §6.3) |
| `bound_attr("data-n", …)` numeric | unchanged (string mirror) |

**Phase 2 — optional unification (option D), measurement-gated.**
Replace payloads with the erased source and generalise `From`/
`bound_attr` only if a prototype shows the erased String path within
the >20%-regression rule on budget #2 (SSR allocations) and no wasm
regression worth blocking on (#4). Migration then is: string-signal
child calls unchanged syntactically; numeric child calls may drop the
constructor (or keep it, if kept as an alias — decide then);
payload pattern matches (`View::Dynamic(sig)`,
`AttrValue::Bound(sig)`) must move to renderer-internal access or a
small accessor API. This phase is a breaking change and needs its own
ticket and changelog entry; do not bundle it with phase 1.

**Trigger to start phase 1** (any one, observed in real code, not
hypothetical): repeated mirror boilerplate across screens with a
dropped-handle freeze bug; numeric/`Copy`-typed text becoming the
common case rather than the exception; or a bench baseline (§8)
already in place so the change can be gated properly. Absent a
trigger, phase 0 stands — generic values remain possible later
without being a 0.2 goal, exactly as `docs/roadmap-0.2.md:67` frames it.

## 8. If approved: tickets and acceptance gates

One file per ticket (`AGENTS.md` rule 1), integration last (rule 3):

1. `crates/lumen-view/src/lib.rs` — erased source type + sealed trait,
   new variant, constructor, SSR untracked escaped formatting (§5.2).
2. `crates/lumen-view/tests/dynamic_any.rs` — new test file (rule 2):
   temporal reflection after `set` (mirroring
   `crates/lumen-web/tests/binding.rs` contract), escaping of
   markup-significant `Display` output, String-source parity.
3. `crates/lumen-web/src/lib.rs` — wasm tracked formatting into a
   reused per-effect scratch buffer; native fallback inherits SSR.
4. `crates/lumen/src/lib.rs` — re-export (separate integration ticket).

Gates before merge, per `docs/perf-budget.md`: baseline first (bench
harness tickets #7/#62 are prerequisites — today there is nothing to
measure with), then before/after on budget #2 allocation counts for
the reference tree, budget #1 set→effect latency for a counter
binding, and #4 wasm size for the demo; >20% regression blocks.
Correctness gates: `cargo test -p lumen-view -p lumen-web` green
including the escaping suite, plus a wasm32 build check. Negative
space to assert in tests: SSR creates no subscriptions (render, then
`set`, then re-render reflects the new value exactly once per binding
effect-free), and `Display` markup is escaped in attribute position.

## 9. Open questions (decide before any phase-1 ticket)

- Final names: type (`DynamicAny`), variant, constructor (`dyn_text`).
- `fmt::Error` policy (§5.4) — partial output recommended.
- Should the constructor also accept `Rc<Computed<T>>` or a closure, or
  is `Signal<T>` the whole scope? (Recommendation: `Signal<T>` only;
  see §6.3.)
- Is a public accessor on the erased source ever needed (e.g. a
  `to_string`-style snapshot for tests), or does it stay fully opaque?
- Does phase 2 (option D) generalise attributes later, and if so what
  is the boolean-attribute rule (§6.2)?

## References

- `crates/lumen-view/src/lib.rs` — `View`, `AttrValue`, builders, SSR walk.
- `crates/lumen-web/src/lib.rs` — wasm mount/effect wiring; native fallback.
- `crates/lumen-core/src/lib.rs` — `Signal::get` clone semantics, `Computed`, `Effect`.
- `docs/perf-model.md` §1, §5.1–5.2, §5.6 — update cost model and ceilings.
- `docs/perf-budget.md` — budgets #1/#2/#4 and the >20% regression rule; no harness yet.
- `docs/signals.md`, `docs/forms.md` §1/§5 — the `Computed` mirror pattern and its limits.
- `docs/roadmap-0.2.md:67,127-128` — #56 scope: Forms-only decision, generic values not a 0.2 goal.
- `examples/demo/src/lib.rs:14-26` — the mirror boilerplate this evaluation is about.
