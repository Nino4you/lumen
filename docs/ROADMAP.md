# Roadmap

## Completed (0.1.0 + v2 Overhaul)

- **Fine-grained Reactive Core (`lumivy-core`)**: arena-backed `Copy` `Signal<T>` & `Computed<T>`, glitch-free diamond propagation, `batch()`, `untrack()`, zero-clone `with` / `with_untracked`, hierarchical `Scope` ownership, `with_ssr_scope`, `provide_context` / `use_context`, and stale-guarded `Resource<T, E>`.
- **Declarative Views & Zero-Dep Macro (`lumivy-macros`, `lumivy-view`)**: `view!` macro (`class:`/`style:` toggles, `ref` / `node_ref`, `on:*` events including `on:mount`, PascalCase `<Component>` syntax, zero-alloc `StaticText`/`StaticStr`), `show`/`show_or`, keyed `for_each`/`keyed_list`, `dyn_view`, `suspense`/`suspense_resource`, `error_boundary`/`try_view`, `portal`, single-alloc SSR & streaming `render_to_writer`.
- **WASM DOM & Hydration (`lumivy-web`)**: `Scope`-owned `Mount`, keyed list reconciler, `Portal`, `NodeRef` (`node_ref_element`, `node_ref_focus`), cursor-based `hydrate()`, controlled form/dialog/link elements.
- **SPA Routing (`lumivy-router`)**: zero-alloc misses, specificity priority, percent-decoding, query parsing, typed params, navigation guards & redirect-loop detection, `link`, `nav_link`, `router_view`, `attach_popstate`.
- **i18n (`lumivy-i18n`)**: `Locale` signal, fallback lookup, `{name}` interpolation.
- **Design-Agnostic Core**: `lumivy-material` removed so applications bring their own CSS or component library with zero forced CSS/bundle overhead.
- **Dev Tooling**: auto-rebuild & live-reload `scripts/dev_server.py` (`.ps1` / `.sh`) with optional `wasm-opt -Oz`.
- **Agent tooling** — CLI recipes, JSON checks, native interaction helpers and browser smoke tests for the generated app, Todo and SSR hydration.

## Next (0.2.0+)

- Async SSR streaming (`suspense` streaming chunks over `AsyncWrite`).
- First crates.io `0.1.0` publication across workspace crates (`lumivy-core`, `lumivy-macros`, `lumivy-view`, `lumivy-router`, `lumivy-web`, `lumivy-i18n`, `lumivy-cli`, `lumivy`).
- Optional standalone headless accessibility primitives crate (dialog focus trap, ARIA menu/tabs state machines) outside the core.
