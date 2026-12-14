# Working on this Lumivy app

- Edit `app()` in `src/lib.rs`. It supplies both the native HTML preview and the browser. Keep browser-only code behind `#[cfg(target_arch = "wasm32")]`.
- `src/main.rs` prints a single SSR snapshot. `index.html` loads the browser bundle into `#app`. Place static files in `public/`. Edit source files outside `target/`.
- Start with `cargo test` and `cargo run --quiet`. Extend `tests/app.rs` when changing behavior. Use `lumivy::testing` on native builds to invoke handlers by HTML id and `testing::text(&page, "id")` to read the result. A snapshot test cannot verify DOM updates.
- When the CLI is installed, `lumivy guide` lists offline topics. Find a recipe with `lumivy guide --search bind:value`. `lumivy check --wasm --json` runs tests and checks the browser library. Without the CLI, run `cargo check --lib --target wasm32-unknown-unknown` after native tests.
- `lumivy build --release` writes a browser bundle. `lumivy dev` keeps running on localhost. Use it for manual checks of focus, layout, navigation and hydration.
- Components are Rust functions returning `View`. Quote literal text in `view!`. Use `{count}` or `{move || count.get() * 2}` for live text. A bare `{count.get()}` takes a snapshot.
- `on:click` takes `move || ...`. `bind:value` needs `Signal<String>` and `bind:checked` needs a checkbox with `Signal<bool>`. Use `show` for reactive branches and `for_each` with stable unique keys for changing lists.
- `mount_app("app", app)` creates the browser scope. Its `.forget()` keeps the page root alive. Keep the handle for temporary UI. Use `render_app(app)` for SSR and `with_ssr_scope` for isolated native tests.
