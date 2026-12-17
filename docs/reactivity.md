# Reactivity, Scope, Context & Resource (`lumivy-core`)

`lumivy-core` has zero external dependencies and backs Lumivy's thread-local reactive runtime.

## Signals & Derived Values

- **`signal(initial) -> Signal<T>`**: `Copy` handle backed by a thread-local `SignalBox<T>` (inline single subscriber slot, stack-copied multi-subscriber propagation up to 128 effects).
  - `get()` / `get_untracked()` (`T: Clone`)
  - `with(|v| ...)` / `with_untracked(|v| ...)` (zero-clone borrowed reads)
  - `set(v)` (`T: PartialEq` — skips notification if `*val == v`, `NaN` always notifies)
  - `set_always(v)` (unconditional notify; works without `PartialEq`)
  - `update(|v| ...)` (in-place mutation + notify)
- **`computed(f) -> Computed<T>`** (`Computed::new` / `Computed::new_in(scope, f)`): `Copy` derived value that settles before downstream effects run (glitch-free diamonds). Exposes `get()`, `get_untracked()`, `with()`, `with_untracked()`, `as_signal()`.
- **`effect(f) -> Effect`** (`Effect::new` / `Effect::new_in(scope, f)`):
  - When created inside an active `Scope`, ownership transfers to the `Scope` (calling `.dispose()` or dropping the `Scope` stops the effect; discarding a scoped `Effect` return value does **not** kill it).
  - When created outside any `Scope`, dropping the `Effect` handle stops it immediately.
- **`batch(f)`**: coalesces bursts of signal writes so computeds settle first and each affected effect runs once at the outermost batch exit.
- **`untrack(f)`**: reads signals inside `f` without creating subscriptions.

## Hierarchical Ownership (`Scope`)

`Scope` (`Copy` arena key with generation validation) manages effect, computed, child-scope, cleanup, and context lifetimes:

- `Scope::new()`, `scope.child()`
- `scope.run(|| ...)` — installs `scope` as active owner
- `scope.on_cleanup(|| ...)` — runs LIFO on disposal
- `scope.dispose()` — stops child scopes, effects, computeds, cleanups, and contexts (signals stay readable)
- `scope.dispose_all()` — also frees `Signal` allocations owned by `scope`
- `with_ssr_scope(|| ...)` — creates a temporary root scope for one SSR request and calls `dispose_all()` on return

## Context API

Scoped dependency injection without prop drilling:

- `scope.provide_context(val)` / `provide_context(val)` (`T: 'static`) — stores `Rc<T>` on the current `Scope` (replaces same `TypeId` on the same scope).
- `scope.use_context::<T>()` / `use_context::<T>()` (`T: Clone + 'static`) — walks up `Scope` parent links (including from inside an effect/computed via its owning scope). Child scopes can shadow parent values cleanly.

## Async Data Fetching (`Resource<T, E>`)

Defined in `crates/lumivy-core/src/resource.rs` (runtime-agnostic so it works in native tests, SSR, or `wasm-bindgen-futures::spawn_local`):

- `create_resource(source, fetcher) -> Resource<T, E>`
  - `source: impl Fn() -> S + 'static` runs tracked; whenever dependencies read in `source` change (or `res.refetch()` is called), `state` transitions to `ResourceState::Loading` and `fetcher(src, setter)` runs untracked with a version-stamped `ResourceSetter<T, E>`.
  - `ResourceSetter::resolve(val)` / `reject(err)` check `!setter.is_stale()` so out-of-order completions from older requests never overwrite newer state.
- `ResourceSetter::on_cancel(cancel)` registers a cleanup for the current fetch, such as aborting its `TaskHandle`. It runs when a newer fetch, `refetch`, `set`, `dispose` or owning-scope disposal supersedes the request, or immediately if the setter is already stale; `resolve`/`reject` disarm it.
- Accessors on `Resource<T, E>` (`Copy`):
  - `state()`, `with_state(...)`, `loading()`, `ready() -> Option<T>`, `error() -> Option<E>`, `signal()`
  - `refetch()`, `set(val)` (optimistic write, bumps version so in-flight fetches become stale), `dispose()`
