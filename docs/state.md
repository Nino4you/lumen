# State patterns

Lumen has no virtual DOM and no whole-tree re-render. A binding is one
effect per text node or bound attribute, and state is whatever those
effects read: signals, and values derived from them. This guide is about
choosing where a piece of state lives. For the reactive primitives
themselves — tracked versus untracked reads, batching, effect disposal —
see docs/signals.md.

Four patterns cover the space, from smallest to largest scope: a local
signal, a store signal, a Computed derived value, and router state. They
compose: a store typically holds one signal plus Computeds derived from
it, and the current route is app-level signal state with its own owner.
The rule common to all of them is that each fact has exactly one source
of truth, and everything else is derived from that source rather than
copied into a second writable signal that can drift out of sync.

## When to use which pattern

| Pattern | Use when | Avoid when / escalate when | Owner and lifetime | How it changes |
|---|---|---|---|---|
| Local signal | One self-contained widget or component owns the value and nobody else needs it: a counter, a toggle, expanded/collapsed state, a draft text field. | The value is needed by siblings, children, or unrelated subtrees, or several fields must always change together. Escalate to a store signal. | Created once during setup or root construction and kept alive by the owning scope for as long as the UI should react. | Event handlers call set or update. Nothing else writes to it. |
| Store signal | Several components share the state, fields are coupled and must stay consistent, or changes should go through named actions with invariants (increment, reset, toggle). | Only one component ever reads or writes it — a store adds indirection for no benefit. | One Signal holding one state struct, owned by a store value created once at the root and cloned (cheaply, by Rc) wherever it is handed down. | Only the store's action methods mutate the single state signal. Handlers call actions; they do not set fields directly. |
| Computed derived | The value can be worked out from other signals: formatted labels, filtered counts, combined visibility, anything read repeatedly by several effects. | The value is a source of truth that the user or the app sets directly, or the derivation has side effects. That is a signal or a store, not a Computed. | Created once alongside its source signals; the handle stays in the same scope that owns the sources. There is no dispose for a Computed, so its lifetime is the scope's lifetime. | Never written to. It recomputes when a signal it read changes, and downstream subscriptions are only notified when the new value actually differs from the old one. |
| Router state | The value is where the app is: the current path, the matched route, path parameters, or query parameters that must survive reloads, sharing, and back/forward navigation. | The value is transient UI state (hover, focus, an unfinished draft) that has no business in the URL. Keep that local. | A single Router owned by the root of the app. Components read its current path and navigate through it; nobody keeps a private copy. | Navigation goes through the router's navigate operation (and its browser variant when history must be pushed). Popstate handling feeds browser back/forward changes back into the same signal. |

Quick decision order: is it derived from something else? Use a Computed.
Is it the current location? Use router state. Is it shared or coupled?
Use a store. Otherwise a local signal is enough — most state should start
there and only move up when a real second reader or writer appears.

## Local signal

A local signal is the default pattern and the right answer for most
state. Create one signal per independent fact, in the scope that owns
the widget, and hand clones of the signal to the closures and bindings
that need it. Cloning is cheap and every clone shares the same value and
subscriber list, so passing signals around never copies the state itself.

Two wiring rules matter. First, live bindings come from handing the
signal itself to the view (as a dynamic text child or a bound
attribute), letting the renderer create its one effect per binding.
Reading the signal while building the view and formatting the result
into a string captures a snapshot that never updates; string rendering
is likewise a one-off snapshot that subscribes to nothing. Second,
event handlers are plain closures, not computations: reads inside them
subscribe to nothing, so use an untracked read or, better, update in
place without reading at all. Handlers change the UI by setting signals
that bindings read with tracked reads.

Keep the signal's lifetime in mind. Signals, Computeds, and hand-written
effects must be created once during setup, not inside a component body
that runs repeatedly: in the current API there is no owner or scope
disposal, so every extra creation leaks a live computation that is never
cleaned up. The escape hatch to a store is duplication: once several
unrelated places each hold a clone and write independently, coupled
invariants (a total that must equal the sum of its parts, a mode flag
and the data it selects) stop being enforceable, and a multi-field
change needs explicit batching to avoid intermediate states. That is
the signal to promote the state.

## Store signal

The store pattern keeps the whole app state in one signal inside one
store value: a single state struct whose fields are the app's facts, one
Signal holding that struct as the only source of truth, and action
methods as the only place that mutates it. The sketch in
examples/store.rs shows the shape — a click count and a dark-mode flag
in one struct, with increment, decrement, reset, and toggle actions,
each mutating the state signal in place. That example is currently
unwired scaffold (no Cargo entry, not built by Cargo); treat it as a
pattern reference, not shipped API.

Because the store value holds the signal by Rc-backed clone, the store
itself can be cloned freely and handed to any component or handler;
every clone acts on the same state. Handlers call actions rather than
touching fields, which keeps every invariant and every side effect of a
change in one reviewable place, and one action that updates several
fields is a single signal write, so observers see one consistent change
instead of intermediate states. (If a design instead keeps several
separate signals, batching is the tool that restores that atomicity.)

Derived values live next to the state, not in it. In the sketch, the
click count and a formatted label are Computeds over the state signal —
the label even derives from the other Computed — exposed through
accessor methods. The view still needs a Signal for its text binding, so
an effect mirrors the derived label into a signal and that signal is
bound into the view. The general lesson: store the facts, derive the
presentation.

One caution carried over from the signal semantics: setting a signal
always notifies subscribers, even when the new value equals the old
one. The store struct comparing equal does not help; only Computeds gate
propagation on equality. If a store action can be a no-op (setting the
same mode twice), gate the write by comparing the untracked current
value first, or accept the redundant re-runs.

## Computed derived

A Computed is a cached, read-only derivation from other signals. It
runs once at creation to produce its initial value, recomputes whenever
a signal it read changes, and notifies its own subscribers only when the
result actually differs — which is why its value type must support
equality comparison. Reading a Computed inside an effect subscribes that
effect, but because of the equality gate, readers of an unchanged
derived value do not re-run. That makes Computed the right tool for
anything expensive or widely read: filtering a list, formatting a
label, combining a mode flag with a count.

The constraints follow from it being derived. There is no setter and no
untracked read; outside a computation, reading it is a plain read of the
cached value. It must never be used to store a fact, because there is no
way to write one: if the user can set it, it is a signal. It is also the
wrong home for side effects — a derivation that writes to other signals
will fight the re-entrancy protection and silently not cascade. Keep the
handle alive in the scope that owns its sources; dropping your only
reference strands the derivation.

For view binding, remember that dynamic text and bound attributes take a
Signal, not a Computed. Mirror the Computed into a signal with an effect
that copies each new derived value, bind the mirror signal, and keep the
mirror effect's handle alive in an owning variable, struct, or Mount for
the view's lifetime. (The store sketch instead deliberately forgets the
mirror effect handle for page lifetime; the signals guide prefers an
owning handle and reserves that trick for genuine root-lifetime
effects.) When in doubt about whether a value should exist at all: if
it can always be recomputed from state you already have, it should be a
Computed, never a second writable signal duplicating the same fact.

## Router state

Router state is app-level signal state with a dedicated owner. The
Router holds the route table and a public current-path signal; resolving
a path scans the table in order and returns the first matching pattern
together with its parameters. Patterns support named segments and a
trailing wildcard that captures the rest of the path; matching ignores
the query string, which is parsed separately. Because the first match
wins, table order is part of the design: more specific patterns must be
listed before parametrized ones that would swallow them.

Components react to location by reading the router's current path (or
any signal derived from it), never by keeping a private copy of "which
page are we on" or "what is the current id". A private copy is a second
source of truth and will drift the moment navigation happens elsewhere —
a link click, a redirect, or the browser back button. Derive the current
page and its parameters from the router signal with a Computed, the same
way presentation values are derived from a store.

Navigation has one canonical verb in memory mode: ask the router to
navigate, which sets its current-path signal. On the web, the browser
variant additionally pushes a history entry so back and forward work,
and a popstate handler feeds browser-driven changes back into the same
signal; that handler's closure must be kept alive at the call site or
back/forward navigation silently stops updating the app. For tests,
server rendering, and embeddable apps, the in-memory history provides
the same current-path signal without a browser; its back operation is a
placeholder in the current scaffold, since real back stacks live in the
browser.

Keep the boundary clean in both directions. Do not put app state into
the router just because it is convenient — the path signal holds a
string, and everything else belongs in a store or a local signal.
Conversely, do not rebuild fragments of the URL (the selected tab, the
page number) as local signals if they must be shareable or survive a
reload; that state belongs in the path or the query, where the router
already is the source of truth. A navigation that fails to resolve is a
normal outcome, not an error: handle the no-match case explicitly in
whatever derives the current page from the router.

## Cross-cutting rules

These apply whichever pattern holds the state:

- Source of truth, singular. Every fact lives in exactly one writable
  signal (local, store, or router). Everything downstream is a Computed
  or a binding. If you are about to copy a value into a second signal to
  keep it "in sync", derive it instead.
- Create once, at setup. Signals, Computeds, and hand-written effects
  are created during root/setup construction and their handles are kept
  in the owning scope or struct. Creating them in a component body that
  runs repeatedly leaks live computations with no automatic cleanup.
- Tracked reads inside computations, untracked reads elsewhere. Effects
  and Computed bodies react via tracked reads; handlers and setup code
  use untracked reads, or update in place without reading.
- Live bindings bind the signal. Formatting a read into the view at
  build time is a snapshot. Mirror a Computed into a signal when the
  view needs to bind a derived string.
- Batch multi-signal actions. When one logical action writes several
  signals, batch the writes so observers see one consistent state; a
  single store signal needs no batching because one write is already
  atomic.
- Keep handles alive, dispose deliberately. An effect lives only while
  its handle (or the Mount owning the renderer bindings) is reachable;
  dropping it disposes it. Renderer bindings are owned by the Mount, so
  the mounted tree's lifetime is the Mount's lifetime.
- Respect the equality asymmetry. Signal writes always notify, even for
  unchanged values; Computed propagation is equality-gated. Gate no-op
  writes yourself when re-runs are expensive.
