# Migrating from Yew or Leptos to Lumen: a conceptual guide

This guide is about the mental-model shift, not about translating syntax
line by line. Yew and Leptos evolve between releases, so the comparison
below sticks to their durable models — re-rendering a component tree
(Yew) and fine-grained reactivity with an owner graph (Leptos) — and to
how Lumen actually behaves in this repository today.

There are deliberately no code examples here. Several Lumen equivalents
cannot be written as a mechanical substitution at all, and showing
almost-equivalent snippets would hide exactly the differences that
matter. Where a behaviour is a limitation rather than a feature, it is
labelled as one.

## 1. The one-paragraph version

Yew re-renders components and diffs the result. Leptos builds a view
once and updates precisely the DOM nodes whose reactive sources changed,
inside a graph of owners that dispose computations for you. Lumen shares
Leptos' "build once, update bindings" idea and pushes it further in one
direction: the view tree is plain, inert data, a component is a plain
function that returns that data, and the *only* things that update after
mounting are individual text nodes and attributes bound to a
string signal. Everything structural — which elements exist, in which
order — is decided once, at build time. If your application moves
structure around in response to state, that decision, not the syntax, is
the migration problem.

## 2. Rendering model at a glance

| | Yew | Leptos | Lumen today |
|---|---|---|---|
| Update mechanism | Component re-render plus virtual-DOM diff | Fine-grained effects created by the reactive view layer | One effect per dynamic text node / bound attribute, created by the renderer at mount |
| What re-runs on a state change | The owning component's view function | Only computations subscribed to the changed signal | Only the binding effects subscribed to the changed signal |
| Component functions after mount | Re-invoked on updates | Invoked once per mount; reactive closures inside may re-run | Not re-invoked by the framework at all |
| Structural change (add/remove/reorder elements) | Emerges from re-rendering | Reactive primitives such as conditional and list views | Not reactive; see section 6 |
| View description | Macro-built virtual DOM | Macro-built reactive view | Plain data built through a builder API |
| Server rendering | Supported | Supported, including streaming/hydration paths | String rendering from the same tree; no hydration yet (section 8) |

## 3. Components: no trait, no lifecycle, no message loop

### From Yew

A Yew component is a type implementing a trait: it has associated
property and message types, creation and update hooks, a view method,
and optional lifecycle hooks for mounting, rendering, and teardown.
State lives in the component struct, messages are the sanctioned way
to change it, and the framework schedules re-renders.

A Lumen component is a function that returns a view. That single fact
replaces almost every piece of the trait:

- Properties become ordinary function arguments. There is no props
  struct ceremony unless you choose one yourself, and no framework
  comparison of old vs. new props, because props are never re-delivered:
  whatever the caller passed at build time is baked into the tree,
  except where a signal was passed instead of a value (section 4).
- Messages become closures. An event handler is a plain closure over
  cloned signal handles; "dispatching an update" means calling the same
  operations a signal exposes for setting and mutating its value.
- The view method becomes the function body itself. There is no
  separate render phase for the framework to call.
- Local state is not owned by a component instance the framework
  manages. If a component needs state that outlives its own invocation,
  that state must be created once — by a parent, by a root setup
  function, or in a plain struct you own — and passed in as signal
  handles. Creating signals or effects inside a component body is only
  safe if you can guarantee the body runs exactly once; the framework
  will not clean up after repeated invocations.
- Lifecycle hooks have no equivalents. Setup that Yew would do in a
  creation hook happens before or during construction, in your code.
  Teardown that Yew would do on unmount is manual: drop the mount
  handle to stop every binding effect, or dispose individual effects
  you created yourself. There is no cleanup-callback registry and no
  per-subtree disposal (section 9).

Function components in Yew (hooks) translate less painfully than trait
components, but the habit to unlearn is the same: hooks re-run with the
component and re-subscribe. In Lumen nothing re-runs your component, so
anything a hook used to refresh must become a signal, a derived value,
or an effect you own.

### From Leptos

Leptos components are already functions returning a view, so this part
transfers directly. The differences are in what surrounds the function:

- There is no owner graph underneath component calls. Leptos scopes
  creation so that dropping a subtree disposes everything created
  inside it; Lumen has no such automatic tracking today. Ownership is
  expressed with explicit handles (`Effect`, `Mount`) that you keep
  alive in variables or structs, and dropping a handle stops its effect.
- There is no context mechanism. Values that Leptos would provide and
  consume through context must be passed explicitly through arguments,
  or held in a struct you thread through your own setup code.
- Props are not delivered reactively. In Leptos a component can receive
  a signal as a prop and read it in reactive closures inside its view.
  In Lumen the equivalent is narrower: pass a string signal and it can
  become a dynamic text node or a bound attribute; pass anything else
  and it is a build-time snapshot unless you build derivation machinery
  around it (section 4).

### Shared consequences

- Children are passed as view values. A component that wraps content
  takes a view argument; a component that renders a list of children
  takes an iterator of views. There is no slot system and no special
  children typing — composition is just function calls.
- There is no error-boundary or suspense-wrapper concept at the
  component level, and no framework-provided way to defer a subtree.
- The built-in Material components in this repository follow the same
  rule: they are plain functions returning views, with styling carried
  by CSS classes and design tokens, never by re-rendering.

## 4. State: signals, derived values, and effects

### The shared vocabulary

Lumen signals will feel familiar to Leptos users and moderately alien
to Yew users:

- Creating a signal from an initial value gives you one handle;
  cloning the handle is cheap and every clone shares the same value
  and subscriber list. There is no read/write split of the kind some
  Leptos versions expose — the single handle type reads and writes.
- Reading a signal inside a running effect or derived computation
  subscribes that computation. Reading it anywhere else is a plain
  snapshot. There is an explicit untracked read for the "current value
  only" case, which is the right tool inside event handlers.
- Writing notifies subscribers synchronously: by the time a write
  returns, subscribed effects have already re-run, unless writes are
  grouped in a batch, which defers notifications to the end of the
  outermost batch and coalesces each effect to one run.
- A write always notifies, even if the new value equals the old one.
  Lumen does not gate signal writes on equality; effects that read a
  signal re-run on every write to it.

### Derived values

A computed value caches a derivation from other signals, recomputes
when a dependency changes, and — unlike a raw signal write — only
notifies its own readers when the derived value actually changed. That
equality behaviour requires the value type to support equality
comparison and makes computed values the right home for expensive or
chatty derivations.

Three honest constraints follow from the current implementation:

- A computed value is read-only through its handle: there is no write
  operation and no untracked read for it.
- A computed value does not currently implement cloning, so it cannot
  be handed to several independent places the way a signal clone can.
  Plan its single owner deliberately.
- A computed value cannot be bound into a view directly (see the next
  subsection), which is the most common source of friction for
  newcomers.

### The string-only binding rule (the biggest day-to-day surprise)

Dynamic text nodes and bound attributes accept a string signal only.
A signal of any other type — a counter, a boolean, an enum — cannot be
placed into the view as a live binding, no matter how naturally that
would read in Yew or Leptos syntax. The established pattern is to
derive the display string into a string signal and keep the derivation
alive for the view's lifetime: a computed string mirrored into a signal
by an effect whose handle you must not drop. Dropping that handle
freezes the UI silently; the text simply stops changing while
everything else keeps working. Budget for this boilerplate wherever a
number, date, or formatted value is displayed, and centralise it in
your root or store so the keep-alive handle has an obvious home.

Two related snapshot traps come from the same model:

- Formatting a signal into a string while building the view freezes
  that string into a static text node. Only handing the signal itself
  to the builder creates a live binding. The same applies to
  attributes: a formatted value is static, a string signal is bound.
- Subscriptions are formed at read time inside running computations
  and are not pruned when a later run stops reading a signal. An
  effect that conditionally reads a signal keeps re-running when that
  signal changes. The output stays correct; you pay extra runs. This
  is the opposite failure mode from staleness, which is fortunate but
  worth knowing when profiling.

### Effects and their lifetimes

An effect runs immediately on creation, then re-runs whenever a signal
it tracked-read changes. Its handle is its lifetime: dropping the
handle, or disposing it explicitly, stops all future runs. There is no
owner that disposes effects for you, effects created during view
construction are not owned by the tree, and an effect that writes to a
signal it also reads will not loop — re-entrant notification during its
own run is skipped, which prevents runaway cascades but also means
such self-writes do not retrigger the effect.

For Yew migrants: there is no "run this after render" phase and no
scheduling queue to think about. Effects are synchronous reactions to
writes, which makes ordering easy to reason about and makes
batching the only tool you need for multi-signal updates.

### What does not exist

There is no built-in store abstraction, no resource or async-data
primitive, no action type, and no context. Async work is ordinary Rust
future handling in your own code, with results written into signals
when they arrive; pending and error states are signals you model
yourself. That is workable, but it is more scaffolding than either
source framework asks for, and no amount of signal fluency removes it.

## 5. Building views: builder, not macro

Neither Yew's markup macro nor Leptos' view macro exists here. Views
are built with a chainable builder: start from a tag name, add
attributes and classes, attach an optional click handler, add children
one by one, and finish by producing the immutable view value. Static
text, fragments, and empty nodes are separate small constructors, and
ordinary Rust control flow around builder calls is the intended way to
assemble larger trees.

Consequences worth internalising:

- Tag and attribute names are plain strings. Misspelled tags compile;
  there is no tag whitelist, no typed attribute checking, and no
  compile-time validation of nesting. Invalid nesting is not caught:
  DOM-API mounting tolerates trees that an HTML parser would rewrite,
  and string rendering emits the tree as built.
- Classes added through the builder's class operation merge into a
  single class attribute. A *dynamic* class is just a bound attribute
  carrying a string signal, which usually means a mirrored string
  signal maintained by your derivation code.
- Bound attributes are string-valued. Boolean attributes are the sharp
  edge: the view layer knows only string attributes, so a bound string
  of "false" still renders as the attribute being present, which for
  HTML boolean attributes means "on". Decide boolean presentation in
  your derivation logic, not by hoping the binding layer interprets it.
- Text and attribute values are escaped when rendered to a string, so
  the string-rendered tree is safe to embed; on the client, values go
  through text-node and attribute writes. There is no raw-HTML escape
  hatch in the view model, which is a safety feature and occasionally
  an inconvenience.
- Because the builder produces plain data, the same tree feeds both
  the string renderer and the DOM renderer. What you assert in a
  native test is exactly what the server path emits — but string
  tests prove nothing about event wiring or DOM behaviour (section 7).

Reusable subtree constructors are encouraged: wrapping recurring
element patterns in your own functions is the idiomatic way to keep
builder chains readable, and it is how the built-in component set is
organised.

## 6. Conditionals and lists: structural change is the hard boundary

This is the section to read before committing to a migration.

Conditional inclusion of a subtree is a build-time decision: a helper
evaluates a plain boolean when the tree is constructed and either
includes the subtree or inserts nothing. Lists are likewise snapshots:
a list helper or a fragment built from an iterator produces one view
per item at construction time. The list helper accepts a key function,
but today keys are only checked for uniqueness in debug builds and are
then discarded; there is no reconciliation, no node reuse across
rebuilds, and no live list view driven by a signal.

What this means in practice:

- Changing a signal after mounting can change text and attribute
  values, and nothing else. It cannot add, remove, move, or reorder
  elements, swap one subtree for another, or switch pages.
- A single-value signal can drive a *text* answer to a conditional
  question (an empty string renders as nothing visible), and a string
  signal can drive classes and attributes. For anything structural you
  need a strategy (below).
- Per-row local state (focus, selection, an in-progress edit) has no
  framework home in a rebuilt tree. Rebuilding discards it.

### The realistic strategies, honestly assessed

1. **Design the structure to be static.** Push as much variation as
   possible into text and attributes: always-rendered elements whose
   content, class, or presence-as-text varies. This fits a surprising
   amount of real UI — counters, status lines, badges, validation
   messages, enable/disable styling — and it keeps the
   one-effect-per-binding performance story intact. Element *existence*
   and *order*, however, cannot be faked this way.
2. **Rebuild and remount.** Construct a new tree from current state
   and mount it in place of the old one. This works, but understand
   the costs: the whole subtree is recreated (DOM identity, focus,
   and transient input state are lost), dropping the old mount stops
   its binding effects but does not remove its DOM nodes or click
   listeners for you, and remounting frequently negates the
   performance model the framework is built around. Treat it as a
   page-level or rare transition, not a per-keystroke mechanism.
3. **Wait for, or build, structural primitives.** Live conditional
   and keyed-list rendering are designed topics in this repository,
   not shipped behaviour. If your application is list- or
   conditional-heavy, that gap — not syntax — is your migration
   blocker, and it should be raised as such rather than papered over.

A useful litmus test during inventory: for every place your current
code renders different elements based on state, ask whether the
difference can be expressed as text or attribute changes on a fixed
skeleton. Where the answer is yes, migration is straightforward.
Where it is no, you have found the real cost centre.

## 7. Events and forms

Event handling is intentionally minimal today, and this is the second
hard boundary after structure.

- The view model carries at most one handler per element: a click
  handler with no event argument. There is no access to the event
  object, its target, its coordinates, or its payload from inside the
  handler. Handlers read current values from the signals they captured
  and write new values back; thinking in those terms ("the handler
  cannot ask the event anything") is the correct mental adjustment
  from both source frameworks, where typed event objects are normal.
- There are no input, change, submit, keyboard, focus, or custom event
  slots in the view model, and the DOM renderer wires only click.
  Consequently the text-field component's input callback is currently
  accepted and discarded: the field displays the bound signal's value,
  but typing does not write back into the signal. Controlled forms in
  the usual sense do not work yet; do not discover this in production
  by assuming a displayed value implies a bound one.
- There is no node-reference mechanism for imperative DOM access
  (focus management, measuring, third-party widget mounting). Anything
  your current code does through element references needs a different
  plan, usually outside the view layer.
- Click listeners are currently not removed when a mount is dropped:
  the renderer forgets the underlying closure, so handlers live with
  the page. For a single page-lifetime mount this is invisible; for
  remount-heavy designs (section 6, strategy 2) it means listeners
  accumulate and stale handlers can still fire against disposed
  effects' signals. Keep this in mind before adopting rebuild/remount
  as a pattern.

If your interface is click-driven buttons and links, none of this
bites. If it is form-driven, event-payload-driven, or
keyboard-driven, the event model is a blocker today, full stop.

## 8. Rendering, routing, and running the same tree twice

### Server rendering and the absence of hydration

The same view tree renders to an HTML string on native targets,
reading current signal values without creating subscriptions, and to
live DOM on the web target. Event handlers are ignored by string
rendering, as they must be. This makes string rendering an excellent,
fast test target for structure and text.

Hydration does not exist yet. Mounting a client tree into a container
that already holds server-rendered markup appends a second copy
rather than adopting the existing nodes, and there is no state
serialisation between the two constructions: the server and client
each build their own signals, and nothing guarantees they agree
unless your construction is deterministic. Plan deployments
accordingly — client-render from an empty container, or treat
server-rendered markup as a first paint that the client replaces
wholesale, with the duplication and focus caveats that implies.
Do not port a hydration-dependent architecture (streaming SSR,
selective hydration, suspense boundaries) and expect it to survive
contact with this codebase.

### Routing

Routing is a small pattern matcher over path strings — named segment
parameters, a trailing wildcard, a simple query parser — plus a
current-path signal, an in-memory history for tests and embedding,
and browser history helpers on the web target. First matching pattern
wins, so more specific routes must be ordered before parameterised
ones that would shadow them. Query parsing expects already-decoded
input; percent-decoding is the caller's job.

Honest limits: there are no nested routes or outlets, no route guards,
no link components, and no automatic re-render on navigation —
navigating sets the path signal, and turning that into different
elements is the structural-change problem of section 6 again. Route
*text* is easy to bind; route *pages* are a remount decision.

## 9. Lifetime and disposal, collected in one place

Because ownership is manual throughout Lumen, gather the rules here:

- Binding effects created by the DOM renderer are owned by the mount
  handle. Dropping the mount disposes every binding in the tree at
  once. There is no per-subtree disposal: you cannot tear down one
  row, one dialog, or one conditional branch independently today.
- Effects you create yourself live exactly as long as their handle.
  Store handles in the struct or scope that represents their lifetime;
  a discarded handle means a dead effect, and the failure mode is a
  silently frozen piece of UI rather than an error.
- Disposal stops future runs. It does not guarantee the underlying
  memory is freed while related signals live: subscriber lists are
  append-only, so disposed computations can be retained by signals
  until those signals are dropped. Long-lived pages that churn
  effects should be monitored with this in mind.
- Dropping a mount does not remove DOM nodes from their container and
  does not remove click listeners (section 7). Clearing a container
  is the caller's explicit DOM operation.
- Everything is single-threaded. Signals, effects, and views are built
  on reference-counted, thread-local machinery; handler and effect
  closures are static and single-threaded. Code that assumes values
  can move between threads does not translate.

## 10. A migration sequence that works with the grain

1. **Inventory by mechanism, not by component.** Classify every piece
   of state in the current app: does it only ever change text or
   attributes? Does it change which elements exist or their order?
   Does it depend on event payloads, async data, lifecycle moments, or
   element references? The first category migrates trivially; each
   other category is a named cost, not a surprise later.
2. **Flatten components.** Turn trait components into functions:
   props to arguments, messages to handler closures, view methods to
   builder code, child composition to view arguments. Move component
   state out of the function body into a parent, root, or store struct
   that creates each signal once.
3. **Replace re-render reasoning with binding reasoning.** For every
   place the old code re-rendered to show a new value, decide whether
   a dynamic text node, a bound attribute, a derived string, or a
   mirrored string signal expresses it. This is usually where the
   design gets simpler — and where the string-only rule forces a few
   explicit formatting derivations.
4. **Own every derivation.** Keep each computed value and its mirror
   effect in one long-lived place (typically the same store or root
   that owns the source signals). Audit with the question: "if this
   handle is dropped, what freezes, and would anyone notice?"
5. **Decide structure policy per conditional and list.** Apply
   section 6's litmus test site by site. Static skeletons with bound
   text/attributes where possible; rare, deliberate remounts where
   not; an upstream conversation where neither works.
6. **Audit events and forms before writing UI.** List every non-click
   interaction your app needs. Each one is either a small piece of
   your own DOM wiring outside the view model, or a blocker to raise
   before the migration, not after.
7. **Decide the serving model.** Client-only rendering from an empty
   container is the well-trodden path today. If you need server
   rendering, treat it as string output for first paint or tests, and
   be explicit about when and how the client replaces it.
8. **Test at the string layer first.** The tree renders to strings
   natively, which makes structure, escaping, and current values
   cheaply assertable without a browser. Keep in mind what string
   tests cannot prove: event wiring, listener lifetime, DOM identity
   across remounts, and anything hydration-shaped (which does not
   exist).

## 11. Honest summary

| Concern | Yew | Leptos | Lumen today |
|---|---|---|---|
| Components | Trait type with lifecycle | Functions, owner-scoped | Plain functions returning data; no trait, no lifecycle |
| Updates | Re-render plus diff | Fine-grained effects | Fine-grained effects, text/attributes only |
| Structural reactivity | Built in | Built in (conditionals, lists) | Build-time only; the central limitation |
| Derived display values | Computed during render | Memos/signals feed any binding | String-signal bindings; mirror pattern for everything else |
| Events | Typed events, refs | Typed events, node refs | Argument-less click only; no refs; text input not wired back |
| Async data | Your own futures/handlers | Resources, suspense, actions | Your own code writing into signals |
| Context/stores | Context trait plumbing | Built-in context | Explicit argument passing and your own structs |
| Disposal | Framework-managed lifecycle | Owner graph, automatic | Manual handles; whole-mount disposal; listeners not removed |
| SSR/hydration | SSR supported | SSR, streaming, hydration mature | String rendering works; hydration not implemented |
| Routing | Ecosystem crates | Ecosystem | Tiny built-in matcher; manual page switching |
| Threading | Single-threaded WASM focus | Single-threaded WASM focus | Single-threaded throughout, by construction |

### What fits well today

- Pages and panels whose structure is stable and whose variation is
  textual or attributive: dashboards with live values, status and
  settings surfaces, counters, badges, validation messages.
- Click-driven interfaces over signal state, especially where the
  Material component set covers the needed controls.
- Teams that value a tiny, dependency-light core, ordinary-Rust
  debugging, and string-testable views over framework magic.

### What fits poorly today

- Applications whose lists, conditionals, or routes change structure
  in response to state as a routine matter.
- Form-heavy applications, rich text entry, or anything needing event
  payloads, focus control, or third-party DOM widgets.
- Applications dependent on hydration, streaming, suspense, or
  server-driven data loading.
- Codebases that lean on contexts, stores, or lifecycle hooks for
  their organisation; all of that organisation must be re-invented
  explicitly, which may or may not be a loss depending on taste.

## 12. Pre-migration checklist

- Every conditional element in the current app has a recorded answer:
  static skeleton, deliberate remount, or blocker.
- Every list has the same answer, including what happens to per-row
  local state across changes.
- Every displayed non-string value has a named owner for its derived
  string signal and mirror effect.
- Every interaction is either a click handler or a recorded blocker
  or external-wiring plan; no form assumes two-way binding works.
- The serving model is chosen with eyes open about hydration's
  absence and about server/client constructions being independent.
- Teardown expectations are written down: what dropping the mount
  does and does not clean up, and who owns each hand-made effect.
- Success criteria are stated in terms of the model above — fewer
  moving parts, updates proportional to what changed — rather than in
  terms of feature parity with the source framework, which today
  would be the wrong benchmark.
