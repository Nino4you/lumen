# Roadmap

## Completed (0.1.0 + v2 Overhaul)

- **Fine-grained Reactive Core (`lumen-core`)**: arena-backed `Copy` `Signal<T>` & `Computed<T>`, glitch-free diamond propagation, `batch()`, `untrack()`, zero-clone `with` / `with_untracked`, hierarchical `Scope` ownership, `with_ssr_scope`, `provide_context` / `use_context`, and stale-guarded `Resource<T, E>`.
- **Declarative Views & Zero-Dep Macro (`lumen-macros`, `lumen-view`)**: `view!` macro (`class:`/`style:` toggles, `ref` / `node_ref`, `on:*` events including `on:mount`, PascalCase `<Component>` syntax, zero-alloc `StaticText`/`StaticStr`), `show`/`show_or`, keyed `for_each`/`keyed_list`, `dyn_view`, `suspense`/`suspense_resource`, `error_boundary`/`try_view`, `portal`, single-alloc SSR & streaming `render_to_writer`.
- **WASM DOM & Hydration (`lumen-web`)**: `Scope`-owned `Mount`, keyed list reconciler, `Portal`, `NodeRef` (`node_ref_element`, `node_ref_focus`), cursor-based `hydrate()`, controlled form/dialog/link elements.
- **SPA Routing (`lumen-router`)**: zero-alloc misses, specificity priority, percent-decoding, query parsing, typed params, navigation guards & redirect-loop detection, `link`, `nav_link`, `router_view`, `attach_popstate`.
- **i18n (`lumen-i18n`)**: `Locale` signal, fallback lookup, `{name}` interpolation.
- **Design-Agnostic Core**: `lumen-material` removed so applications bring their own CSS or component library with zero forced CSS/bundle overhead.
- **Dev Tooling**: auto-rebuild & live-reload `scripts/dev_server.py` (`.ps1` / `.sh`) with optional `wasm-opt -Oz`.

## Next (0.2.0+)

- Async SSR streaming (`suspense` streaming chunks over `AsyncWrite`).
- Browser-automated Playwright/headless E2E test runner in CI alongside native `MockDom` tests.
- First crates.io `0.1.0` publication across workspace crates (`lumen-core`, `lumen-macros`, `lumen-view`, `lumen-router`, `lumen-web`, `lumen-i18n`, `lumen`).
- Optional standalone headless accessibility primitives crate (dialog focus trap, ARIA menu/tabs state machines) outside the core.
