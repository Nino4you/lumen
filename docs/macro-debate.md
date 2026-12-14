# Builder API vs `view!` macro — debate and recommendation

Status: **decision proposal, no implementation.** This document creates no
code and changes no API. Syntax snippets below are sketches of a possible
future surface, marked as such; none of them compile today.

Scope: should Lumen add a declarative `view!` macro (HTML-like markup)
next to the existing builder API (`el("button").class(..).child(..).build()`),
or keep the builder as the only authoring style?

Criteria, in the priority order from `AGENTS.md`:
**Performance > Readability > Design (Material 3, seed `#4F5BD5`)**.
Compile time is treated as part of performance (it is the cost every
change pays), and is discussed separately from runtime performance.

## 1. The baseline today (builder API)

Everything below is the current, shipping shape — the macro would have to
fit it, not replace it (`AGENTS.md` rule 7: existing public API such as
`el`, `render_to_string`, `button`, … must not be renamed or removed).

- A `View` is plain data (`crates/lumen-view/src/lib.rs`): `Element`,
  `Text`, `Dynamic(Signal<String>)`, `Fragment(Vec<View>)`, `Empty`.
  There is no VDOM and no diffing.
- Authoring is a chainable builder: `el(tag)` returns an
  `ElementBuilder`; `.attr(..)`, `.class(..)` (merges into one class
  attribute), `.bound_attr(..)`, `.onclick(..)`, `.child(..)`,
  `.child_opt(..)`, `.children(..)`, then `.build()`. `text(..)`,
  `fragment(..)`, `when(..)` and `each(..)` cover the rest.
- Bindings are explicit conversions, not syntax: a `Signal<String>`
  child becomes `View::Dynamic`, a signal passed to `attr`/`bound_attr`
  becomes `AttrValue::Bound`. (Only `Signal<String>` binds today;
  `crates/lumen-core` signals of other types must be mirrored into a
  string signal by an `Effect`, as the demo does.)
- Components are plain functions `fn(...) -> View`
  (`crates/lumen-material/src/components.rs`: `button`, `card`,
  `app_bar`, …). Most real markup already hides behind those functions.
- Both renderers consume the same tree: SSR via `render_to_string`
  (escaping every text/attribute value) and WASM via `lumen-web::mount`
  (one text node / one `Effect` per binding, one `set_data` /
  `set_attribute` per update — see `docs/perf-model.md`).
- Dependencies: `lumen-view`, `lumen-core` and `lumen-material` have
  **zero** external dependencies. `syn`/`quote`/`proc-macro2` exist in
  `Cargo.lock` only transitively, via `wasm-bindgen` on the wasm32
  target; no workspace crate depends on them directly.
- Real trees are shallow. The demo (`examples/demo/src/main.rs`) and
  the tutorial (`docs/tutorial.md`) nest at most 3–4 elements deep and
  delegate leaves to component functions (`headline`, `card`,
  `button`). Nobody has yet written the deep, hand-authored static
  markup (long forms, tables) where a builder hurts most.

## 2. What "a `view!` macro" could mean

Two very different implementations hide behind the same name. The
debate is not only "builder vs macro" but also which macro kind.

| | `macro_rules!` in `lumen-view` | proc-macro in a new crate |
|---|---|---|
| New crate / host build step | none | yes (e.g. `lumen-macros`), compiled for the host before any consumer |
| New direct dependencies | none | `syn`, `quote`, `proc-macro2` (plus MSRV/audit surface) |
| Grammar power | token-tree matching; HTML-like nesting needs recursive TT-muncher macros | full recursive-descent parsing of tags/attrs/children |
| Error quality | spans point at the whole invocation; "no rules expected" errors common | can attach spans per token and emit targeted diagnostics |
| rust-analyzer / tooling | expansion is plain Rust calls (often *nicer* to inspect) | expansion usually opaque, per-token spans help navigation only partly |

**Shared constraint either way:** the macro must expand to the *same*
`View` tree the builder produces — never to an HTML string. Expanding
to a string would break the architecture (SSR escaping, text-node
mounting and mount-time effects all rely on `View`/`Dynamic`/`Bound`;
see `docs/perf-model.md` §1). A macro is therefore surface syntax over
existing data, which is exactly why the runtime question in §5 is
mostly a tie.

## 3. Compile time

**Builder.** Plain functions and `From` impls in one small crate
(277 lines). No expansion stage, no host-compiled dependency, errors
and incremental rebuilds behave exactly like ordinary Rust. The cost
that does exist — type-checking every `.child(..)` against
`Into<View>` — is small and proportional to call sites.

**`macro_rules!`.** No new crate and no new dependencies, so no
host-build stage and no supply-chain additions. Expansion itself is
cheap, but the *grammar* is the problem: matching nested tags,
attributes and children with token patterns means recursive macros
that are brittle to write and painful to extend (every new construct —
spread attributes, namespaced tags, event syntax — is another
matcher rule interacting with the others). Large sibling lists and
deep nesting stress such implementations (recursion-depth limits,
quadratic rescanning in TT-munchers). Errors degrade to "no rules
expected `…`" at the macro call, which is a readability cost too (§4).

**Proc-macro.** Parsing quality and error spans are genuinely better,
and the grammar can grow without token-matcher contortions. The price:
a new crate that must compile for the host on every clean build
(including native SSR/test builds that today need no proc-macro
crates at all), `syn` added as a direct dependency with its own MSRV
compatibility to track (`rust-version = "1.74"` in the workspace), and
downstream invalidation whenever the macro crate changes. None of this
is catastrophic — `wasm-bindgen` already pulls these crates in
transitively for wasm builds — but it is a permanent, certain cost
paid to solve a readability problem that is currently hypothetical
(§1: no deep hand-authored trees exist yet).

**Honest measurement status.** The repo has no compile-time budget and
no bench harness yet (`docs/perf-budget.md`: "Es gibt noch kein
Bench-Harness im Repo"). Any claim like "the proc-macro adds X %"
would be invented. If this debate is ever reopened with a prototype,
the measurement protocol should mirror `perf-budget.md`: median of 5
clean builds of the workspace and of a macro-using example, before
vs. after, same machine, `--release` settings where relevant — plus
an incremental rebuild after touching one component file.

Verdict: builder cheapest, `macro_rules!` close behind on cost but
fragile, proc-macro most expensive and most capable. Compile time
favours the builder clearly, the declarative macro weakly.

## 4. Readability

**Where the builder reads well.** It is ordinary Rust: greppable
function calls, normal control flow (`if`/`match`/loops around
`.child_opt(..)`/`when(..)`/`each(..)`), components composed as
functions, breakpoints and `cargo expand`-free debugging on real
lines. rustfmt formats it. Type errors name the offending call.
For logic-heavy views — conditional subtrees, keyed lists, computed
classes — there is nothing new to learn.

**Where the builder reads poorly.** Nesting is shown by indentation
of chains, but every element costs `.child(`, a closing `)`, and
`.build()`; matching an opening `el("div")` to its `.build()` across
thirty lines is visual noise. The element/attribute/child
structure of a large *static* tree (a settings form, a table) does
not at a glance look like the document it produces. This is the one
place HTML-like syntax genuinely wins: nested tags mirror the
resulting tree, closing tags make mismatched nesting obvious at
parse time, and attributes sit where a reader expects them.

**Where a macro reads poorly.**
- It is a second language. Interpolation, conditionals, lists and
  events each need invented syntax; the escape hatch
  (`{some_rust_expr}`) becomes the real API for anything dynamic —
  which is most of Lumen, since only text/attribute *values* are
  reactive and everything structural is build-time Rust.
- Formatter-friendly styling is lost: rustfmt does not format custom
  token grammars inside macro invocations, so macro-heavy files
  drift out of the formatting the rest of the repo uses.
- Errors point at the invocation, not the token (worse for
  `macro_rules!`, mitigated but not eliminated by proc-macro spans).
- Two sanctioned styles for the same tree doubles the tutorial, the
  test matrix, and every future API decision ("does this helper work
  in `view!`, in the builder, or both?"). Because the builder cannot
  be removed (rule 7), a macro is never a replacement — it is a
  permanent second surface.

**The decisive observation.** Lumen's readability bottleneck today is
not tag nesting. Components are functions returning `View`, and the
Material components already hide whole elements (`button(...)`,
`card(...)`, `app_bar(...)`). A `view!` macro optimises the one part
(free-form static markup) that current code barely contains, while
taxing the parts that dominate (dynamic bindings, control flow,
component composition).

Verdict: macro wins for deep static trees that do not exist yet;
builder wins for everything that does. Net: builder, for now.

## 5. Runtime performance

Performance is priority 1, so this section separates the four costs
instead of treating "performance" as one number. Reference model:
`docs/perf-model.md`; budgets: `docs/perf-budget.md`.

### 5.1 Update path (the hot path) — identical

A signal `set` runs one effect per binding and performs one DOM
write; ancestors and siblings are never visited. This depends only
on the `View` tree (`Dynamic`/`Bound` nodes), not on how the tree
was authored. A macro expanding to the same tree produces the same
effects, the same subscriptions, the same `O(affected)` updates.
Budget #1 (signal latency) is therefore unaffected by either choice —
*provided* the macro does not hide effect creation. It must not, for
example, turn `{count}` (a non-string signal) into an implicit
`Computed<String>` + effect: effect handles have lifetimes the
renderer currently owns at mount, and implicit creation at
view-construction time would leak or dangle (see the append-only
subscriber costs in `perf-model.md` §5.2/§5.6). Explicit
`{label.clone()}` for a `Signal<String>` keeps semantics identical
to `.child(label)`.

### 5.2 Construction / mount — a tie, with a footnote

Both styles allocate the same tree once per component call: a
`String` tag, `Vec<(String, AttrValue)>` attributes, `Vec<View>`
children. The builder additionally shuffles an `ElementBuilder`
value and scans attrs linearly in `.class(..)` when merging classes;
a macro expanding *directly* to `View::Element(Element { .. })` with
known-arity `vec!`s could skip that shuffling. That is a
construction-time micro-effect, paid once at mount — dwarfed by the
`String`/`Vec` allocations both share, and invisible next to the
update path. It is not a reason to adopt a macro; if it ever
mattered, the builder could grow a capacity hint without new syntax.

### 5.3 SSR — identical

`render_to_string` walks the same tree either way: `O(N + output)`,
same escaping, same per-binding `String` clone via `get_untracked()`
(the known cost in `perf-model.md` §5.1). Budget #2 (SSR allocation
counts) measures rendering a pre-built tree, so authoring syntax
cannot move it. Escaping safety is also identical *iff* the macro
emits `Text`/`Dynamic` nodes; a macro emitting raw HTML strings
would silently bypass `escape_html` and break the
"what you test is what you ship" property.

### 5.4 Bundle size — negligible difference, one trap

A proc-macro crate itself never enters the wasm bundle (host-only).
The expansion is ordinary builder/`View` code either way, so budget
#4 (wasm size) is unaffected. The trap is expansion *duplication*:
a badly written macro that evaluates an interpolated expression
twice (once for type, once for value) would both misbehave and
bloat code. `macro_rules!` makes this mistake easy; a proc-macro
makes it unlikely. Any implementation must evaluate each `{expr}`
exactly once — an equivalence test (same tree, same output, §8)
catches violations.

Verdict: runtime performance is a tie by construction. The macro
cannot improve the hot path, because the hot path never sees
authoring syntax. Claims that "macros are faster" would have to
mean construction-time micro-optimisations (§5.2) — real but
unmeasured and not on the critical path.

## 6. Other criteria (brief)

- **Type safety.** Builder: `child(123)` is a trait error naming the
  call. Macro: parse errors move earlier (unclosed tag), but type
  errors move later/opaker. Neither validates tag names
  (`el("buton")` compiles today); a macro *could* whitelist tags,
  but that breaks custom elements and needs a maintained tag list —
  not worth it.
- **Events.** The renderer wires only `onclick` today (scaffold).
  Macro syntax like `on:click={..}` would invent a naming scheme
  the backend cannot honour yet; the builder's `.onclick(..)` says
  exactly what exists.
- **Accessibility/tooling.** Semantic tags and `aria-*` attributes
  are plain strings in both styles; a macro gains nothing here and
  must not, e.g., auto-generate ids or roles.
- **Maintenance.** Builder: one surface, debuggable with normal
  tooling, content of one 277-line file. Macro: a grammar to version
  forever; every grammar change is a breaking-change decision.
  Proc-macro additionally pins `syn` compatibility across MSRV bumps.

## 7. Scoreboard

| Criterion (weight) | Builder (today) | `view!` via `macro_rules!` | `view!` via proc-macro |
|---|---|---|---|
| Runtime update path (perf #1) | baseline | identical tree ⇒ identical | identical tree ⇒ identical |
| Construction/SSR/bundle (perf #1) | baseline | identical, tiny builder-shuffle saving possible | identical, same saving possible |
| Compile time (perf #1) | **best**: no expansion, zero deps | cheap expansion, fragile grammar | **worst**: host crate + `syn`, best errors |
| Readability, dynamic/logic views (perf #2) | **best**: real Rust, rustfmt, greppable | interpolation escape hatch dominates | same, + clearer errors |
| Readability, deep static trees (perf #2) | weakest point | **best** if grammar stays small | **best**, grammar can grow |
| Error quality / debuggability | **best** | worst | mid (spans help) |
| Maintenance & deps | **best**: zero deps | no deps, hard to evolve | new crate + `syn`/`quote` forever |
| API surface cost | one style | two styles, permanently | two styles, permanently |

## 8. Recommendation

**Keep the builder API as the sole, canonical authoring style for
0.2. Do not add a `view!` macro now — and if one is ever added, make
it a `macro_rules!` compatibility sugar in `lumen-view`, not a
proc-macro crate.**

Reasoning, in priority order:

1. *Performance (tie, favours builder on compile time).* Runtime
   cost is identical by construction (§5); compile time and
   dependency surface favour the builder today and `macro_rules!`
   second (§3). A proc-macro's certain, permanent costs buy no
   runtime benefit.
2. *Readability (favours builder for the code that exists).* The
   macro's wins are confined to deep static markup; Lumen's views
   are shallow, component-composed and logic-bearing (§4). The
   builder's weaknesses are real but currently unexercised.
3. *Design unaffected.* Both expand to the same classes/DOM; M3
   tokens and components are syntax-neutral.

The recommendation flips only on evidence, not taste. Reopen when
**all** of the following hold:

- a real, recurring pain point exists: e.g. a form/table-heavy
  example where hand-nesting exceeds ~6 levels repeatedly, or
  onboarding feedback that builder nesting — not signals/rendering —
  is the confusion source;
- a `macro_rules!` prototype expands to byte-identical
  `render_to_string` output as the equivalent builder tree in tests
  (escaping, class merging, void elements, `when`/`each` cases),
  evaluates each interpolation exactly once, and survives the
  largest tree in the repo without recursion-limit hacks;
- compile-time measurements (§3 protocol) show the prototype's cost
  is within noise, and no new dependency was needed. Only if
  `macro_rules!` demonstrably cannot express the needed grammar or
  errors become the top complaint should a proc-macro be reconsidered.

Until then the budget is better spent on the known ceilings in
`docs/perf-model.md` §5 (clone-on-read, subscriber bookkeeping),
which *do* move the priority-1 metric.

## 9. Prototype syntax sketch (illustrative only — not implemented)

If the evidence in §8 ever justifies a prototype, the smallest
honest grammar is one that desugars token-for-token onto today's
builder and invents nothing the renderer cannot already do. Sketch
of intent (pseudo-Rust; `view!` does not exist):

```text
// hypothetical surface syntax — sketch only, do not use
view! {
    <button class="md-btn md-btn-filled" type="button" on:click={save}>
        "Klicks: " {label.clone()}
    </button>
}
```

Corresponding builder tree (today's real API, same `View`):

```text
el("button")
    .class("md-btn md-btn-filled")
    .attr("type", "button")
    .onclick(save)
    .child(text("Klicks: "))
    .child(label.clone())
    .build()
```

Design rules this sketch commits to — each is a decision a real
prototype would have to defend:

| Surface element | Desugars to | Notes |
|---|---|---|
| `<tag a="lit" …>` | `el("tag").attr("a", "lit")…` | tag/attr names are literals → `String` at build, same as today |
| `class="a b"` | `.class("a b")` | keeps builder's merge-into-one-attribute behaviour |
| `attr={sig.clone()}` | `.bound_attr("attr", sig)` | only `Signal<String>`; no implicit formatting/conversion |
| `on:click={f}` | `.onclick(f)` | only the event the renderer wires today; no invented `on:input` until `lumen-web` supports it (§6) |
| `"literal"` child | `text("literal")` | still escaped by `render_to_string`, still a text node in wasm |
| `{expr}` child | `.child(expr)` (`Into<View>`) | `expr` evaluated **once**; a `Signal<String>` becomes `Dynamic`, a `View` is inserted as-is, a component call like `{button(…)}` is ordinary Rust |
| `<input … />` | same builder chain, no children | void handling stays in the renderer/SSR, macro adds no tag list |
| `{when(cond, \|\| …)}`, `{each(items, key, render)}` | unchanged function calls as `{expr}` | macro must *not* invent `if:`/`for:` directives; build-time structure stays Rust |
| multiple roots | require a single root element, or explicit fragment `{fragment([..])}` | avoids a second fragment grammar inside the macro |

Explicit non-goals for any prototype: no new binding types (no
auto-`to_string()` of arbitrary signals — §5.1), no string-HTML
expansion, no tag validation/whitelist, no component syntax
(`<Button>`), no spread attributes, no event names beyond what
`lumen-web` implements. If a feature needs any of those, it is a
separate design decision in `lumen-view`/`lumen-web`, not macro
syntax.

## 10. Open questions (for the reopening, not now)

- Should `{expr}` accept `String`/`&str` (→ static text) or only
  `View`/`Signal<String>`? (Builder accepts all via `Into<View>`;
  parity argues for accepting, but each conversion is allocation.)
- Fragment roots: single-root restriction vs `<>…</>` syntax.
- Does a future generalised signal type (`docs/dynamic-any.md`,
  roadmap #56) change the interpolation rules? Decide there first;
  the macro must follow the binding model, never lead it.
- What compile-time budget applies to a macro crate if the
  proc-macro variant is ever proposed? (Would belong in
  `docs/perf-budget.md`, with the §3 measurement protocol.)

---

*Sources checked for this document: `AGENTS.md`, `README.md`,
`crates/lumen-view/src/lib.rs`, `crates/lumen-view/src/each.rs`,
`crates/lumen-material/src/components.rs`, `crates/lumen/src/lib.rs`,
`examples/demo/src/main.rs`, `docs/perf-model.md`,
`docs/perf-budget.md`, `docs/tutorial.md`, workspace `Cargo.toml`
files. No code was changed for this debate.*
