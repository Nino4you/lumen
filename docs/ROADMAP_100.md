# Roadmap: 100 Arbeitspakete in 10 Wellen

Regel: jedes Ticket = genau eine Datei (AGENTS.md). Wellen parallel, Verdrahtung separat.

| # | Welle | Ticket |
|---|---|---|
| 1 | Core | Batch: verschachtelte Batches testen (crates/lumen-core/tests/batch_nested.rs) |
| 2 | Core | Computed-Ketten testen A->B->C (crates/lumen-core/tests/computed_chain.rs) |
| 3 | Core | Dispose-Semantik testen (crates/lumen-core/tests/dispose.rs) |
| 4 | Core | Gleicher-Wert-Set ohne Notify evaluieren (docs/signal-eq.md) |
| 5 | Core | Panic im Effekt isolieren: Design+Test (docs/effect-panic.md) |
| 6 | Core | Untracked Reads dokumentieren (docs/signals.md) |
| 7 | Core | Bench-Harness Signal-Set->Effect (docs/bench-signals.md) |
| 8 | Core | Diamond-Dependencies glitch-frei testen (crates/lumen-core/tests/diamond.rs) |
| 9 | Core | Store-Pattern Beispiel unverdrahtet (examples/store.rs) |
| 10 | Core | Owner/Scope Cleanup-Design (docs/scope-design.md) |
| 11 | View/SSR | Escaping-Tests (crates/lumen-view/tests/escaping.rs) |
| 12 | View/SSR | Listen-Rendering mit Fragment (crates/lumen-view/tests/lists.rs) |
| 13 | View/SSR | when() testen (crates/lumen-view/tests/conditional.rs) |
| 14 | View/SSR | Void-Elemente testen (crates/lumen-view/tests/void.rs) |
| 15 | View/SSR | each()-Helper Entwurf unverdrahtet (crates/lumen-view/src/each.rs) |
| 16 | View/SSR | Keyed-Lists Design (docs/keyed-lists.md) |
| 17 | View/SSR | Forms: controlled inputs Design (docs/forms.md) |
| 18 | View/SSR | SVG/camelCase Attribute Test (crates/lumen-view/tests/svg.rs) |
| 19 | View/SSR | Interpolation-Helper Entwurf (crates/lumen-view/src/interpolate.rs) |
| 20 | View/SSR | SSR-Streaming Design (docs/ssr-streaming.md) |
| 21 | Router | Trailing-Slash Tests (crates/lumen-router/tests/trailing_slash.rs) |
| 22 | Router | Query-Edge-Cases (crates/lumen-router/tests/query_edge.rs) |
| 23 | Router | Wildcard-Tests (crates/lumen-router/tests/wildcard.rs) |
| 24 | Router | Root-Route Tests (crates/lumen-router/tests/root.rs) |
| 25 | Router | Percent-Decoding Design (docs/percent-decoding.md) |
| 26 | Router | Nav-Guards Design (docs/nav-guards.md) |
| 27 | Router | Scroll-Restoration Notiz (docs/scroll.md) |
| 28 | Router | Typed Params Entwurf unverdrahtet (crates/lumen-router/src/typed.rs) |
| 29 | Router | 404-Konvention testen (crates/lumen-router/tests/notfound.rs) |
| 30 | Router | Route-Prioritaet Design (docs/route-priority.md) |
| 31 | Material | Dark-CSS testen (crates/lumen-material/tests/dark_css.rs) |
| 32 | Material | Komponenten-Markup testen (crates/lumen-material/tests/components.rs) |
| 33 | Material | Seed-Konstanten vs Mitschrift (crates/lumen-material/tests/seeds.rs) |
| 34 | Material | Surface-Mapping testen (crates/lumen-material/tests/surfaces.rs) |
| 35 | Material | Switch-Komponente unverdrahtet (crates/lumen-material/src/switch.rs) |
| 36 | Material | Checkbox-Komponente unverdrahtet (crates/lumen-material/src/checkbox.rs) |
| 37 | Material | Dialog Design (docs/dialog.md) |
| 38 | Material | List-Komponente unverdrahtet (crates/lumen-material/src/list.rs) |
| 39 | Material | Snackbar Design passend zu Mitschrift (docs/snackbar.md) |
| 40 | Material | Theme-Toggle Beispiel unverdrahtet (examples/theme-toggle.rs) |
| 41 | WASM | Native Mount testen (crates/lumen-web/tests/native_mount.rs) |
| 42 | WASM | Binding-Verhalten testen (crates/lumen-web/tests/binding.rs) |
| 43 | WASM | Event-Lebenszeit dokumentieren (docs/wasm-events.md) |
| 44 | WASM | wasm32-Build pruefen, Bericht (docs/wasm-build-check.md) |
| 45 | WASM | Trunk/wasm-bindgen-cli Anleitung (docs/wasm-build.md) |
| 46 | WASM | Hydration Design (docs/hydration.md) |
| 47 | WASM | Perf-Modell Textknoten (docs/perf-model.md) |
| 48 | WASM | Web-Sys Feature Audit (docs/websys-audit.md) |
| 49 | WASM | WASM-Fehlerbehandlung (docs/wasm-errors.md) |
| 50 | WASM | CSS-Auslieferung Design (docs/css-delivery.md) |
| 51 | DX | Facade Smoke-Tests (crates/lumen/tests/smoke.rs) |
| 52 | DX | API-Naming Audit (docs/api-naming.md) |
| 53 | DX | Komponenten-Katalog Doku (docs/components.md) |
| 54 | DX | Edge-Tags testen (crates/lumen-view/tests/edge_tags.rs) |
| 55 | DX | Tutorial Entwurf (docs/tutorial.md) |
| 56 | DX | Signal<String> vs generisch (docs/dynamic-any.md) |
| 57 | DX | Makro-Debatte builder vs view! (docs/macro-debate.md) |
| 58 | DX | Formular-Beispiel unverdrahtet (examples/form.rs) |
| 59 | DX | Todo-App Skizze unverdrahtet (examples/todo.rs) |
| 60 | DX | Linting Doku (docs/linting.md) |
| 61 | Performance | Perf-Budget (docs/perf-budget.md) |
| 62 | Performance | Signal-Bench Notizen (docs/bench-signals.md) |
| 63 | Performance | SSR-Allocations Audit (docs/ssr-alloc.md) |
| 64 | Performance | CSS-Groesse messen+kuerzen (docs/css-size.md) |
| 65 | Performance | Bundle-Groesse schaetzen (docs/bundle-size.md) |
| 66 | Performance | Router Hot-Path Audit (docs/router-perf.md) |
| 67 | Performance | Clone-Kosten get() (docs/clone-costs.md) |
| 68 | Performance | Release-Profil pruefen (docs/release-profile.md) |
| 69 | Performance | LTO Wirkung (docs/lto.md) |
| 70 | Performance | PR-Perf-Checkliste (docs/perf-checklist.md) |
| 71 | Testing/CI | CI lokal dokumentieren (docs/ci-local.md) |
| 72 | Testing/CI | Clippy-Inventar (docs/clippy-report.md) |
| 73 | Testing/CI | Formatting (docs/formatting.md) |
| 74 | Testing/CI | Miri-Bericht (docs/miri.md) |
| 75 | Testing/CI | Coverage-Idee (docs/coverage.md) |
| 76 | Testing/CI | GitHub-Actions Entwurf unverdrahtet (docs/github-actions-draft.md) |
| 77 | Testing/CI | CI-WASM Entwurf (docs/ci-wasm.md) |
| 78 | Testing/CI | Negative Router-Tests (crates/lumen-router/tests/invalid.rs) |
| 79 | Testing/CI | Fuzz-Idee Router (docs/fuzz-router.md) |
| 80 | Testing/CI | Demo-HTML Snapshot (crates/lumen/tests/demo_snapshot.rs) |
| 81 | App | App-Layout Konvention (docs/app-layout.md) |
| 82 | App | State-Ablage (docs/state.md) |
| 83 | App | Layout-Komponenten Skizze (docs/layout.md) |
| 84 | App | Auth-Guard Skizze (docs/auth-guard.md) |
| 85 | App | Loading-States Design (docs/loading.md) |
| 86 | App | Error-Boundaries Design (docs/error-boundaries.md) |
| 87 | App | i18n-Konzept (docs/i18n.md) |
| 88 | App | Runtime-Seed-Wechsel (docs/runtime-seed.md) |
| 89 | App | A11y-Checkliste (docs/a11y.md) |
| 90 | App | SEO Title/Meta (docs/seo.md) |
| 91 | Release | CHANGELOG.md anlegen |
| 92 | Release | Versionierung (docs/versioning.md) |
| 93 | Release | Breaking-Changes (docs/breaking-changes.md) |
| 94 | Release | Metadaten-Audit (docs/metadata.md) |
| 95 | Release | docs.rs (docs/docs-rs.md) |
| 96 | Release | LICENSE pruefen/anlegen (LICENSE) |
| 97 | Release | Release-Checkliste 0.1 (docs/release-checklist.md) |
| 98 | Release | Migration Yew/Leptos (docs/migration.md) |
| 99 | Release | CONTRIBUTING.md |
| 100 | Release | Roadmap 0.2 (docs/roadmap-0.2.md) |

Gesamt: 100 Tickets.

## Status (2026-12-14)

Ausgefuehrt in 4 Wellen mit 102 Subagenten (36 + 40 + 26, plus
Integrations-Tickets). Integration danach zentral: `cargo fmt`,
`cargo test --workspace` (218 passed), Clippy 0 Warnungen,
WASM-Release-Build gruen. Bekannte offene Punkte stehen in den
verlinkten Docs (u. a. Diamond-Glitch, `on_input`-Verdrahtung,
Cargo-Metadaten/Publish-Blocker, Bundle-Rohgroesse ueber Budget).
