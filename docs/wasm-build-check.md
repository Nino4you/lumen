# WASM build check

- Date: 2026-12-14 (UTC, checked 2026-12-14T12:26:01Z)
- Toolchain: `cargo 1.99.1 (5f94df478 2026-08-27)`, `rustc 1.99.1 (58cf8f9c3 2026-10-13)`
- Result: **FAILURE** — target install succeeded, compilation of `lumen-web` failed.

## Exact commands

```sh
rustup target add wasm32-unknown-unknown
cargo build -p lumen-demo --target wasm32-unknown-unknown
```

Working directory: `/root/projects/lumen`

## Command 1: `rustup target add wasm32-unknown-unknown`

Exit code: `0`. Output:

```text
info: downloading component rust-std
```

`wasm32-unknown-unknown` appears in `rustup target list --installed` afterwards; no network/target-install failure occurred.

## Command 2: `cargo build -p lumen-demo --target wasm32-unknown-unknown`

Exit code: `101`. Downloaded crates (`wasm-bindgen`, `js-sys`, `web-sys`, etc.) and compiled several workspace crates successfully (`lumen-core`, `lumen-view`, `lumen-material`, `lumen-router`) before failing in `lumen-web`.

First error lines (verbatim from compiler output):

```text
warning: unused import: `render_to_string`
 --> crates/lumen-web/src/lib.rs:7:18
  |
7 | use lumen_view::{render_to_string, AttrValue, View};
  |                  ^^^^^^^^^^^^^^^^
  |
  = note: `#[warn(unused_imports)]` (part of `#[warn(unused)]`) on by default

error[E0599]: no method named `unchecked_ref` found for reference `&JsValue` in the current scope
  --> crates/lumen-web/src/lib.rs:81:82
   |
81 |                 let _ = el.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
   |                                                                                  ^^^^^^^^^^^^^
   |
   = help: items from traits can only be used if the trait is in scope
help: trait `JsCast` which provides `unchecked_ref` is implemented but not in scope; perhaps you want to import it
   |
 6 + use wasm_bindgen::JsCast;
   |
help: there is a method `unchecked_into` with a similar name
   |
81 -                 let _ = el.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
81 +                 let _ = el.add_event_listener_with_callback("click", cb.as_ref().unchecked_into());
   |

For more information about this error, try `rustc --explain E0599`.
warning: `lumen-web` (lib) generated 1 warning
error: could not compile `lumen-web` (lib) due to 1 previous error; 1 warning emitted
warning: build failed, waiting for other jobs to finish...
```

## Artifact

No artifact was produced because the build failed. The size check

```sh
ls -lh target/wasm32-unknown-unknown/debug/*.wasm
```

returns:

```text
ls: cannot access 'target/wasm32-unknown-unknown/debug/*.wasm': No such file or directory
```

No `.wasm` file exists under `target/wasm32-unknown-unknown/` (only intermediate `debug/deps/*.rlib`/`*.rmeta` files were produced before the failure).
