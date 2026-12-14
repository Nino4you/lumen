# Keyed lists: design

Status: design only, nothing implemented. Fits the current architecture:
`View` is plain data (`crates/lumen-view/src/lib.rs`), `lumen-web::mount`
builds DOM once and then runs one `Effect` per signal binding, SSR walks the
same tree via `render_to_string`. There is no re-render and no diff — so a
list needs an explicit identity mechanism, which is what keys provide.

## 1. Why keys matter without a VDOM

A keyed list is the only place where the renderer must reconcile *structure*
(insert/remove/move), not just values. The key is the link between a data row
and its mounted DOM nodes + effects. Without it, reconciliation falls back to
index position, and index is wrong whenever the list is not append-only:

| Operation | Index-based reuse | Key-based reuse |
|---|---|---|
| Insert at head | Every node rewritten with the next row's data | 1 node created, others untouched |
| Remove middle | Trailing nodes shift data; last node dropped | 1 node removed, rest untouched |
| Reorder / sort | All text/attr effects re-run with new values | Nodes moved, zero effects re-run |
| Rename one row | Row rebuilt or all rows rewritten | 1 text effect in that row |

Correctness, not just speed: a reused DOM node carries local state with it —
focus, text selection and value of an uncontrolled `<input>`, `<details open>`,
scroll position, canvas/WebGL state, CSS transitions. Index reuse silently
transfers that state to a *different* entity. Click handlers are the same
problem in logic form: a handler built per row closes over that row's signal;
if the node is recycled for another row, the handler acts on the wrong row.

Key rules:

- Derived from a stable entity id (`todo.id`), never from index, title, or
  content — titles duplicate and get edited.
- Unique within the list; duplicates are a programmer error (see §6).
- Immutable for the row's lifetime. "Changing" a key means remove + create.
- Never rendered into HTML. SSR output for a keyed list must be byte-identical
  to the equivalent `fragment(...)` output.

## 2. API sketch

```rust
// lumen-view (new helper; existing public API unchanged)
pub fn keyed_list<T: Clone + 'static>(
    source: Signal<Vec<Signal<T>>>,          // see §3
    key: impl Fn(&T) -> Key + 'static,
    row: impl Fn(Signal<T>) -> View + 'static,
) -> View

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Key { U64(u64), Str(String) }       // ids are usually one of these
```

`View` is non-generic today and `on_click` already type-erases with
`Rc<dyn Fn()>`, so the implementation erases `T` behind `Rc<dyn Fn…>`
callbacks at the `View` boundary (single-threaded `Rc` is the house style;
no `Send`/`Sync`). The exact erased shape is an implementation-ticket detail;
the user-facing signature above is the contract.

## 3. Signal-per-row pattern

The list signal holds one signal per row, created when the row is created:

```rust
#[derive(Clone)]
struct Todo { id: u64, title: Signal<String> }   // field signals fit Dynamic today

let todos = signal(vec![
    signal(Todo { id: 1, title: signal("Alpha".into()) }),
    signal(Todo { id: 2, title: signal("Beta".into()) }),
]);

let view = el("ul").child(keyed_list(
    todos.clone(),
    |t| Key::U64(t.id),
    |row| el("li").child(row.get_untracked().title.clone()).build(),
)).build();

// operations — each touches exactly one level:
todos.update(|v| v.push(signal(Todo { id: 3, title: signal("Gamma".into()) }))); // list effect
find(&todos, 1).get_untracked().title.set("Alpha v2".into());                    // 1 text effect only
todos.update(|v| v.reverse());                                                    // list effect: moves only
```

Why this shape:

- **Row built once.** `row` runs exactly once per key lifetime and captures
  the row's `Signal<T>` clone (cheap `Rc`). All bindings inside it are
  ordinary per-binding effects — the existing fine-grained model, unchanged.
- **Rename does not reconcile.** The outer signal's subscribers are only the
  list effect; a row signal has its own subscriber list. `title.set(...)`
  notifies only that row's text effect, never the list. This is the main win
  over a `Signal<Vec<Todo>>` + `Computed` projection, which would re-run the
  list effect on every field change.
- **Tracked vs untracked reads are load-bearing.** The list effect reads the
  outer signal with `get()` (tracked) but each row with `get_untracked()` to
  extract keys — otherwise it subscribes to every row and re-runs on rename.
  Handlers likewise use `get_untracked()`.
- **Local state lives and dies with the key.** Expanded/collapsed, draft
  text, focus: stored in the row's signals/DOM, survives reorder and renames
  of siblings, destroyed on removal. That is the semantics keys promise.
- **Bulk ops use `batch()`** (existing): remove+insert, import, sort wrap
  their store mutations in `batch(|| …)` so the list effect runs once on a
  consistent snapshot.

If a row keeps plain fields instead of field signals, a per-field
`Computed<String>` is needed; that requires a small `Computed -> Signal`
conversion in `lumen-core` (separate ticket). The flattened field-signal
form above works with today's `Dynamic(Signal<String>)` / `AttrValue::Bound`.

## 4. DOM reuse strategy (`lumen-web`)

Mounted state for one keyed list (owned by the list's `Effect`, disposed with
the parent `Mount`):

```rust
struct RowMount {
    key: Key,
    nodes: Vec<web_sys::Node>,   // a row may be a fragment = several roots
    effects: Vec<Effect>,        // this row's bindings only
}
struct KeyedMount {
    rows: Vec<RowMount>,                       // current DOM order
    by_key: HashMap<Key, usize>,               // key -> index into rows
    anchor: web_sys::Node,                     // empty text node after the list
}
```

Two prerequisites in the renderer, both implementation-ticket work:

1. `build()` must return per-subtree effects (`(Vec<Node>, Vec<Effect>)`)
   instead of pushing into one flat `Mount._effects` — today removal could
   not dispose a single row. Dropping a `RowMount` drops its `Effect`s,
   which deactivates and unregisters them (existing `Drop` impl).
2. Building a keyed list needs its parent element (the list effect captures
   the parent and inserts before `anchor`), so `build` needs parent context
   or a two-phase attach for this variant.

Reconcile algorithm — runs in the list effect, reads only the outer signal
(tracked), row keys untracked. Average O(n + m) via the hash map; no LIS
initially (see §6):

1. Snapshot new keys in order; build `old = take(by_key)` map.
2. Walk new keys with a cursor starting at the region's first position
   (the node before `anchor`'s region):
   - **Key in `old`:** reuse its `RowMount` untouched — no rebuild, no effect
     re-creation. If its first node is not already at the cursor,
     `insert_before(parent, node, cursor)` each of its nodes in order (DOM
     moves preserve state, focus, and running transitions).
   - **Key not in `old`:** call `row(row_signal)` once, `build` it, insert
     before cursor, register its effects in a fresh `RowMount`.
   - Advance cursor past this row's nodes.
3. Keys left in `old` are removed: drop `RowMount` first (disposes effects),
   then remove its nodes from the parent. Disposing before removal matters
   under `batch()`: a still-active effect could otherwise write to a
   detached node.

Costs: insert/remove = 1 create/dispose; reorder = moves only; rename = 0
reconciles. An empty row view (`View::Empty` or empty fragment) still gets
the anchor treatment — represent it with one empty text node so cursor math
stays uniform.

SSR path: `render_to_string` on the keyed variant walks the current snapshot
(`get_untracked()` on outer and rows) and renders each row in order. No
keys, no anchor markup, no effects. Hydration (roadmap #46) is out of scope
here; the anchor node is the natural future seam and nothing more is needed
for this design.

## 5. Migration path from fragment lists

Today's lists are static: `fragment(items.iter().map(row).collect())` as in
`crates/lumen-view/tests/lists.rs`. `mount()` builds them once; changing the
source data afterwards does nothing. Migration per call site:

1. **Give items stable ids** if they lack them (`id: u64` counter at creation
   is enough; persisted ids obviously preferred).
2. **Reshape the store** to `Signal<Vec<Signal<T>>>`: wrap each item in
   `signal(...)` at creation; field-level signals inside `T` where a binding
   needs them (§3). Store mutations become push/remove-by-key/update-row as
   in the sketch — no view rebuilding anywhere.
3. **Swap the call site:** `.child(fragment(rows))` →
   `.child(keyed_list(source, key_of, row_view))`. `fragment` itself stays
   for genuinely static children (headers, separators, SSR-only pages) —
   no breaking change, no deprecation.
4. **Renderer + SSR** gain the new `View` variant (§4). Because SSR output
   is defined to match `fragment`, existing string tests keep passing
   unchanged during the switch.
5. Delete the now-dead `map(...).collect::<Vec<View>>()` glue at migrated
   sites. One call site per ticket, per `AGENTS.md`.

## 6. Edge cases and deferred decisions

- **Duplicate keys:** programmer error. `debug_assert!` in the reconcile
  path; in release, first occurrence wins and later duplicates are skipped
  (never create a second node for one key). Document, don't silently merge.
- **Key appears, disappears, reappears:** treated as a brand-new row (fresh
  node, fresh effects, no local state). No node pooling across keys —
  pooling would resurrect another entity's state. Same-key reinsertion
  within one `batch()` is just a move, since reconcile sees one snapshot.
- **Row signals outliving removal:** app code may still hold a clone and
  `set()` it after removal; the row's effects are disposed, so nothing
  renders. Stores should drop their end too (point 5.2) to free the row.
- **Minimal-move optimisation (LIS):** deferred. The cursor walk moves a
  node only when it is out of place, which is optimal for insert/remove/
  rename and near-optimal for typical sorts. Revisit only with a bench
  showing move-heavy workloads matter (perf budget first, per `AGENTS.md`).
- **Large lists / windowing:** out of scope. Keyed reuse bounds update cost
  to O(changed + moved); virtualisation is a separate design.

## 7. Acceptance tests for the implementation tickets

Per `AGENTS.md` (tests in `crates/<crate>/tests/<name>.rs`, one file per
ticket), e.g. `crates/lumen-view/tests/keyed_lists.rs` for SSR and a
`lumen-web` test for DOM identity:

- SSR: order preserved; empty list; single row; multi-root (fragment) rows;
  output identical to the `fragment` equivalent.
- Reconcile (observable via effect-run counters / node identity on wasm):
  insert head/middle/tail creates exactly the new rows; remove disposes
  only that row's effects (later `set()` on its signal runs nothing);
  reverse/reorder creates and disposes nothing and preserves node identity
  per key; rename runs zero list reconciles and one binding effect.
- Duplicate key: debug assert / first-wins in release.
