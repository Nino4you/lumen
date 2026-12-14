# SSR allocation audit — `render_to_string`

Scope: `crates/lumen-view/src/lib.rs` (`render_to_string`/`render_into`/
`escape_html`, lines 172–233), the signal read they depend on
(`crates/lumen-core/src/lib.rs:117–119`), and the demo's native output
(`examples/demo/src/main.rs`). No code was changed for this audit.

Method: source read + measured demo output size (below). Allocation
*counts* are derived analytically from the code, not measured with a
counting allocator — that harness is the follow-up ticket sketched in
`docs/perf-budget.md` §2 (Budget #2). Where a number is an estimate it
is marked as such.

## TL;DR

`render_to_string` itself allocates in exactly two places:

| # | Site | Per what | Cost |
|---|---|---|---|
| 1 | `String::new()` (`lib.rs:194`), grown by `push`/`push_str` | once per render, then `O(log n)` reallocations | cumulative allocated bytes up to ~2× final output (geometric growth); each reallocation copies the prefix built so far |
| 2 | `sig.get_untracked()` (`lib.rs:203` Dynamic text, `lib.rs:218` Bound attr) | **1 heap allocation + full copy per dynamic node/binding per render** | the clone is escaped char-by-char into `out`, then dropped at end of statement — every dynamic byte is copied twice and allocated once, for nothing |

Everything else in the render walk is borrowed and allocation-free:
element tags, attribute names/values (`Static`), and static text are
`push_str`/`escape_html` over `&str` slices of the tree. `escape_html`
per se allocates nothing; it only triggers site 1 growth checks.
`VOID.contains(&e.tag)` (`lib.rs:223`) is a linear scan over 14
`&str`s per element — CPU only, no allocation.

End state worth aiming for (proposals P1+P2 below): exactly **1
allocation per render** — the presized output buffer — regardless of
how many dynamic bindings the tree has.

## 1. Where allocations happen (detail)

### 1.1 Output buffer growth — `lib.rs:193–197, 199–233`

```rust
pub fn render_to_string(view: &View) -> String {
    let mut out = String::new();   // capacity 0
    render_into(view, &mut out);
    out
}
```

`render_into` appends via `push('<')`, `push_str(tag)`, `escape_html`
(`push` per char, `lib.rs:172–183`). With capacity 0 the buffer
reallocates geometrically as it grows: an estimated `O(log2(final_len))`
reallocations (exact count/capacities are a `std` implementation
detail), cumulatively allocating up to roughly 2× the final length
in bytes and re-copying the already-rendered prefix on each growth.
For small outputs (demo: 273 B, §2) that is a handful of tiny
reallocations; for a large page it dominates the render's allocation
bytes. This is the gap `docs/perf-budget.md` line 33 flags against
Budget #2 (≤ 1 + D allocations, bytes ≤ output + dynamic + 25 %):
site 1 alone already breaks the byte formula on static-heavy trees.

### 1.2 Clone per dynamic node — `lib.rs:203, 218`

```rust
View::Dynamic(sig) => escape_html(&sig.get_untracked(), out),
AttrValue::Bound(sig) => escape_html(&sig.get_untracked(), out),
```

`Signal::get_untracked` (`lumen-core/src/lib.rs:117–119`) is
`self.value.borrow().clone()` — for `Signal<String>` that is a fresh
heap `String` (Rust `String` has no small-string optimization; only
the empty string clones allocation-free). `render_to_string` needs
only a read, but the API offers only the owning clone, so each
Dynamic text node and each Bound attribute pays one allocation and
one memcpy **into a temporary**, then `escape_html` copies the bytes
a second time into `out`, then the temporary is freed. Cost scales
with D (number of dynamic bindings), i.e. with exactly the trees
Budget #2's reference tree R (100 × `<p>` + 100 `Signal<String>`
children) is made of: an estimated 100 wasted allocations per render
of R, on top of site 1.

Note: cloning the `Signal` handle itself is *not* a cost — it is two
`Rc` bumps (`lumen-core/src/lib.rs:95–102`). The clone of the *value*
is the problem.

The same pattern exists in the WASM renderer
(`crates/lumen-web/src/lib.rs:50, 55, 72, 78`) — `get_untracked()` at
mount, `get()` (also cloning) per effect run. P2 fixes both callers.

### 1.3 What is *not* allocated during render

- `View::Text`, `AttrValue::Static`, tags, attr names: borrowed
  `&str`, copied once into `out` (via the escape scan for values).
- `View::Empty`, `View::Fragment`: no output structure of their own
  beyond children; recursion itself allocates nothing.
- `on_click` handlers: ignored by SSR (correctly), no work.

### 1.4 Build-time allocations (sunk before `render_to_string` runs)

These do **not** occur inside `render_to_string` — with a pre-built
tree (Budget #2's measurement setup) they are excluded — but they
dominate end-to-end SSR cost when a request builds *and* renders
(which is the typical server flow, and what tests do). Listed so
they are not mistaken for render costs:

| Site | Cost |
|---|---|
| `el()` `tag.to_string()` (`lib.rs:93`) | 1 alloc per element, almost always from a `&'static str` literal |
| `attr()` `name.to_string()` (`lib.rs:110`); `class()` first-call `cls.to_string()` (`lib.rs:124`) | 1 alloc per attribute; names are literals (`"class"`, `"type"`) at nearly every call site |
| `child(&str)` → `View::Text(s.to_string())` (`lib.rs:67–70`); `text(impl Into<String>)` (`lib.rs:100–102`) | 1 alloc per static text node; callers often pass literals |
| Builder `attrs`/`children` `Vec::new()` (`lib.rs:94–95`), grown by `push`/`extend` | geometric reallocations per element (usually 1–3); `fragment()` collects into a fresh `Vec` (`lib.rs:105`); `each()` is the exception — presized from `size_hint().0` (`each.rs:84–85`) |
| `class()` merge scan (`lib.rs:117–118`) | `O(attrs)` scan per `class()` call + possible `push_str` growth of the merged string (`lib.rs:120–121`) — CPU/realloc, no new alloc per se |
| `onclick()` `Rc::new(f)` (`lib.rs:135`) | 1 alloc per handler closure; dead weight for pure SSR |
| `From<String>` for `View`/`AttrValue` (`lib.rs:36–40, 72–76`) | moves, no copy — free |

Fixing 1.4 properly means `Cow<'static, str>` (or `&'static str`)
for tag / attribute names / static text — but `Element.tag`,
`Element.attrs`, and `View::Text(String)` are public fields/types,
so that is a breaking change (rule 7 in `AGENTS.md`); see P4.

## 2. Measured demo output size

```bash
cargo run -q -p lumen-demo 2>/dev/null | wc -c          # 3978
cargo run -q --release -p lumen-demo 2>/dev/null | wc -c  # 3978
```

Identical in debug and release (deterministic output; no fit-for-size
difference). Breakdown of the 3,978 bytes, split at the seams of
`examples/demo/src/main.rs:40–48` (the `<style>` content and the
`<div id="app">…</div>` content are exact substrings):

| Part | Bytes | Share | Produced by |
|---|---|---|---|
| `<style>` content (light palette vars + `MATERIAL_CSS`) | 3,583 | 90.1 % | `format!` concat in `main.rs:40–44` — *outside* `render_to_string` |
| `#app` inner HTML = **`render_to_string(&view)` output** | **273** | 6.9 % | `render_to_string` (`lib.rs:193`) |
| Page skeleton (`<!DOCTYPE html>…<div id="app">…</div></body></html>` + trailing newline from `println!`) | 122 | 3.1 % | `format!`/`println!` in `main.rs:45–48` |

The 273-byte render output is:

```html
<header class="md-app-bar"><span class="md-app-bar-title">Lumen Demo</span></header><main class="page"><h1 class="md-headline">Hallo von Lumen</h1><div class="md-card"><p>Klicks: 0</p></div><button type="button" class="md-btn md-btn-filled">Zähler erhöhen</button></main>
```

For this concrete tree the analytic render cost (§1) is: 1 Dynamic
node (`"Klicks: 0"`, 9 bytes → 1 clone allocation of 9 B) + 0 Bound
attributes + `O(log)` buffer reallocations for 273 B. Gzip of the
whole page: 1,246 B (`gzip -c`).

Two adjacent, *non*-`render_to_string` costs in the demo's native
path, for context only (out of scope here): the CSS `format!` concat
copies 3,583 B into a new `String`, and the final `println!` format
copies CSS + HTML a second time into a page-sized string before
writing. Sequential writes to a locked stdout would avoid both
copies; the measured *size* is unaffected either way.

## 3. Optimisation proposals (ranked)

Ranking: impact on Budget #2 (allocations/bytes per render of a
pre-built tree) × implementation risk, honouring `AGENTS.md`
(Performance > Readability > Design; public API in rule 7 unchanged —
all proposals below are additive or internal).

### P1 — Presize the output buffer (one allocation per render)

- **What:** add a private size-estimation walk over the `View`
  (tag lengths + 2, attr name lengths + 3, static text/attr lengths,
  exact escaped length for statics is computable in the same walk)
  and start `render_to_string` from `String::with_capacity(estimate)`
  instead of `String::new()`. Keep the public signature
  `render_to_string(&View) -> String` unchanged.
- **Saves:** all site-1 reallocations and prefix re-copies; brings
  render bytes to ≈ output length (Budget #2 byte formula met for
  the static part). Underestimating slightly is fine — growth then
  happens once or twice instead of `O(log n)` times; a small slack
  (e.g. +8–16 B per dynamic node, or ×1.1) covers escaping/dynamic
  variance. Dynamic lengths are unknown without reading the signals;
  after P2 they are known exactly and can be included.
- **Cost/risk:** one extra `O(N)` integer walk, no allocation, all
  inside `lumen-view`. Lowest risk, do first.

### P2 — Borrowed signal reads for rendering (kill the per-binding clone)

- **What:** add an additive borrowed read to `lumen-core`, e.g.
  `Signal<T>::with_untracked(&self, f: impl FnOnce(&T) -> R) -> R`
  (closure form; no new public return-lifetime commitments), and use
  it at `lib.rs:203` and `lib.rs:218` (escaping inside the closure).
  Same change at the identical sites in `lumen-web` (`lib.rs:50, 72`,
  and per-effect `get()` at `:55, 78` if a borrowed effect read is
  wanted there too).
- **Saves:** D allocations + D memcpys per render (100 per render on
  reference tree R) — the only remaining allocation class after P1.
  Also gives P1 exact dynamic lengths. Combined P1+P2 = 1 alloc/render.
- **Cost/risk:** cross-crate (rule 1 ⇒ separate tickets for
  `lumen-core`, then consumers). Holding the `RefCell` borrow across
  `escape_html` is safe: escaping writes only to `out` and cannot
  re-enter the same signal. `get_untracked()` stays for existing
  callers/tests.

### P3 — Bulk escape instead of char-by-char push

- **What:** rewrite `escape_html` (`lib.rs:172–183`) to scan bytes
  for the five ASCII specials, `push_str` the clean runs between
  them, and `push_str` the entity at each hit. Byte scanning is
  UTF-8-safe here: all specials are ASCII, and UTF-8 continuation
  bytes are ≥ 0x80, so run boundaries always fall on char boundaries.
- **Saves:** no allocations after P1, but long text/attribute values
  become `memcpy` runs instead of per-char branch + capacity-checked
  `push(c)` (which also endangers multi-byte chars least). Pure CPU
  win, larger the longer the static/dynamic strings are. The same
  scan can pre-count escaped length for P1.
- **Cost/risk:** `lumen-view` only, `escape_html` signature unchanged;
  covered by existing `tests/escaping.rs`.

### P4 — Build-time strings: `Cow` for tag / attr names / static text (breaking, defer)

- **What:** for a future breaking release, change
  `Element.tag: String`, attr names, `AttrValue::Static(String)`, and
  `View::Text(String)` to `Cow<'static, str>`-style borrowed forms so
  literal tags/names/text stop allocating at build time (§1.4).
  Interim non-breaking mitigation: none needed for render perf;
  component-heavy callers pay build cost once per tree.
- **Why ranked here:** biggest end-to-end win for build-per-request
  SSR, but it is a public-type break (rule 7) and touches
  `lumen-web`'s match sites — schedule deliberately, not as a drive-by.

### P5 — Additive streaming/writer entry point

- **What:** add e.g. `render_to(view, out: &mut String)` (publishing
  the existing internal shape) and/or a `fmt::Write` variant for
  socket/response writers, so servers can reuse a buffer or stream
  without an intermediate page-sized `String`. `render_to_string`
  remains as the allocating convenience wrapper.
- **Why ranked here:** real win only for callers with a reusable
  buffer/streaming sink; does nothing for the test-path majority.
  Keep the `String` fast path (`push_str` on `&mut String`) rather
  than forcing everything through `fmt::Write`.

### P6 — `VOID` lookup (micro, CPU only)

- **What:** replace `VOID.contains(&e.tag.as_str())` (`lib.rs:223`)
  with a `match` on the tag (compiler can dispatch on length/first
  bytes) if profiling ever shows it; today it is ≤14 short `&str`
  compares per element and allocates nothing.
- **Why ranked last:** measurable only on element-heavy trees after
  P1–P3; do not spend complexity early.

### Adjacent waste (noted, not ranked)

Native `mount` in `crates/lumen-web/src/lib.rs:34–42` renders the
whole tree to a string and discards it. Harmless for tests, pure
waste if native `mount` is ever used beyond them; a no-op native
fallback is a one-line follow-up in that crate.

## 4. Verification

- `cargo run -q -p lumen-demo | wc -c` → **3978** (and `--release` → 3978);
  `gzip -c` of the page → 1246 B. Split measured on the exact
  substrings from `main.rs:40–48` (§2).
- `cargo test -p lumen-view` → **72 passed, 0 failed**
  (15 + 9 + 17 + 6 + 7 + 10 + 6 across the six test files, + 2 doc-tests).
- Not verified by measurement (honest gap): exact allocation
  counts/bytes per render. §1 numbers are analytic; confirm with the
  counting-allocator harness from `docs/perf-budget.md` §2 against
  reference tree R before/after P1 and P2, and record the baseline
  for the >20 % regression rule there.
- Invariants any implementation must keep: escaping behaviour
  (`crates/lumen-view/tests/escaping.rs`), current-value semantics
  (`dynamic_text_uses_current_value`, `lib.rs:264–270` — no caching
  of rendered strings, signals mutate), and the public names in
  `AGENTS.md` rule 7.
