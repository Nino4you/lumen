# Browser tests: plan for a `wasm-bindgen-test` harness (H0)

Status: **plan only, nothing implemented.** This is the harness ticket
H0 from `docs/hydration.md` (§11, §13): browser runner +
`wasm-bindgen-test` dev-dependency in `lumen-web` only, no production
change. It exists because the native tests in
`crates/lumen-web/tests/` are `#![cfg(not(target_arch = "wasm32"))]` —
they pass even if the wasm32 DOM path (`mount`/`build` in
`crates/lumen-web/src/lib.rs:71-249`) is broken. Opening a browser is
one file per ticket (`AGENTS.md` rule 1); the edits sketched below
belong to follow-up tickets, not to this document.

Tool availability below was checked read-only on this box; nothing was
installed and no code was changed for this plan.

## 1. What this box actually has (verified)

Host: `aarch64` Linux (Ubuntu 26.04.1 LTS, `dpkg` arch `arm64`).

| Tool | State | Evidence |
|---|---|---|
| `rustc`/`cargo` | 1.99.1 | toolchain `stable-aarch64-unknown-linux-gnu` |
| `wasm32-unknown-unknown` target | installed | `rustup target list --installed` lists `aarch64-unknown-linux-gnu` + `wasm32-unknown-unknown` |
| `wasm-bindgen` CLI | **0.2.130** at `/root/.cargo/bin/wasm-bindgen` | `--version`; matches `Cargo.lock` (`wasm-bindgen 0.2.130`, `web-sys`/`js-sys` 0.3.107) |
| `wasm-bindgen-test-runner` | **0.2.130** at `/root/.cargo/bin/wasm-bindgen-test-runner` | `--version`; ships with `wasm-bindgen-cli` |
| `trunk` | 0.22.2 present | app bundler/server only — not a test runner (see §4) |
| Node / npm / Python | Node v24.21.0, Python 3.14.4 | present; decides nothing about DOM tests (§4) |
| `wasm-pack` | **not found** | `command -v wasm-pack` fails |
| Deno | **not found** | `command -v deno` fails |
| `chromedriver`, `geckodriver`, `safaridriver`, `msedgedriver` | **none on `PATH`** | all four `command -v` fail; no `*_REMOTE`/`CHROMEDRIVER`/`GECKODRIVER` env set (only unrelated `MOZ_FAKE_NO_SANDBOX=1`) |
| Chrome/Chromium/Firefox on `PATH` | **none** | `chromium`, `chromium-browser`, `google-chrome`, `firefox` all fail |
| Browser binaries in Playwright cache | present, aarch64 | `~/.cache/ms-playwright/chromium-1243/.../chrome` = Chrome for Testing **153.0.8010.12**; `chromium-1254` = **158.0.8127.18**; `chromium_headless_shell-1254` = 158.0.8127.18. All ELF aarch64, `--version` runs |
| Repo-side config | none | no `.cargo/config.toml`, no `wasm-bindgen-test` anywhere in `Cargo.toml`/`*.rs` (only mentions in `docs/hydration.md`, `docs/seo.md`, `docs/wasm-errors.md`) |

The last-but-one row is the trap: a cached Playwright browser is a
side effect of other tooling on this machine, not a project
dependency, and — critically — it does not currently launch headless
here (§2).

## 2. What can and cannot run on this aarch64 box today

| Path | Verdict today |
|---|---|
| `cargo build --target wasm32-unknown-unknown` | Target installed; runner/CLI pair matches the lockfile. Not re-run for this plan (read-only check), but `docs/ci-wasm.md`/`docs/wasm-build.md` record green release builds on this toolchain. |
| Native `cargo test -p lumen-web` | Keeps working as today; the future wasm test file must compile to an empty crate on native targets so this stays green. |
| Headless Chrome via `wasm-bindgen-test-runner` | **Cannot run yet.** No WebDriver binary, no browser on `PATH`, and the cached Chrome/headless-shell both die on a plain launch: `--headless --dump-dom about:blank` (also with `--no-sandbox --no-zygote --single-process --user-data-dir=...`) exits **133** after `dbus`/`NETLINK` errors. `--version` works, page rendering does not. Root cause is *not* established here — sandbox/seccomp/`/dev/shm`/missing system services in this container are suspects, unproven. |
| Headless Firefox via geckodriver | Cannot run: no Firefox, no geckodriver. Ubuntu's `firefox`/`chromium-browser` apt candidates are snap transitional packages — a poor bet inside a container; treat as unverified, not as the provisioning route. |
| `wasm-pack test --headless` | Cannot run: `wasm-pack` not installed; its auto-downloaded driver and aarch64 support are unverified here. |
| Node-mode `wasm-bindgen-test` | Runs only non-DOM logic. Our renderer needs `window`/`document` (`lumen-web/src/lib.rs:73` unwraps both), so Node mode can never cover `mount`/click — it must not be mistaken for browser coverage. Deno is not installed either. |
| Interactive mode (`NO_HEADLESS=1`) | Runner only serves a page for a human to open; no browser/display path exists here. Useful on a developer desktop, useless in CI. |

Bottom line: **compilation is solved, driving a browser is not.**
The H0 implementation ticket's real work is provisioning a
version-matched driver+browser pair and proving one headless launch —
not writing the Rust test.

## 3. How `wasm-bindgen-test` headless works (0.2.130, verified in local sources)

Docs (wasm-bindgen guide, `browsers.md`/`usage.md` at tag `0.2.130`,
via Context7) plus the installed runner source
(`wasm-bindgen-cli-0.2.130/src/wasm_bindgen_test_runner/headless.rs`)
agree on the mechanism:

1. **Test crate.** Add `wasm-bindgen-test` as a dev-dependency, mark
   tests `#[wasm_bindgen_test]`, and force the browser environment
   with `wasm_bindgen_test_configure!(run_in_browser);` in the test
   file. The macro beats env vars; without it the default target is
   Node, and `WASM_BINDGEN_USE_BROWSER=1` selects the browser instead.
2. **Runner.** `cargo test --target wasm32-unknown-unknown` needs
   `.cargo/config.toml` (repo root):
   ```toml
   [target.wasm32-unknown-unknown]
   runner = 'wasm-bindgen-test-runner'
   ```
   The runner serves the test page itself on a local port; no
   external web server is involved.
3. **Driver lookup (in order):** `*_REMOTE` env (remote WebDriver
   grid), then `CHROMEDRIVER`/`GECKODRIVER`/… env path, then `PATH`.
   `*_ARGS` env passes extra args to the driver binary. Supported
   drivers: geckodriver, safaridriver, chromedriver, msedgedriver —
   in that list order, so a stray `geckodriver` on `PATH` silently
   wins over Chrome. **Set the driver env explicitly; never rely on
   `PATH` order.** `NO_HEADLESS=1` switches to interactive serving.
4. **Capabilities.** `webdriver.json` in the working directory (or
   `$WASM_BINDGEN_TEST_WEBDRIVER_JSON`) supplies WebDriver
   capabilities; the runner then merges in `headless`,
   `disable-dev-shm-usage`, `no-sandbox` for Chrome/Edge and
   `-headless` for Firefox. This is the lever for pointing
   `goog:chromeOptions.binary` at a non-`PATH` browser (e.g. the
   Playwright-cache Chrome):
   ```json
   { "goog:chromeOptions": { "binary": "/absolute/path/to/chrome" } }
   ```
5. **Version match is mandatory.** ChromeDriver refuses mismatched
   Chrome majors ("session not created: This version of ChromeDriver
   only supports Chrome version NNN"); the 0.2.130 runner surfaces
   that driver message instead of a baffling 404 — a mismatch fails
   loudly, which is what we want.

### Versioning trap (check before pinning)

`wasm-bindgen-test` is versioned on its own track: latest checked is
**0.3.80**, whose manifest pins `wasm-bindgen = "=0.2.130"` and
`js-sys = "=0.3.107"` — exactly our lockfile. So
`wasm-bindgen-test = "0.3.80"` pairs with the installed 0.2.130
CLI/runner, while `"0.2"` would be wrong. Caveat: 0.3.80 declares
`rust-version = "1.81"` against workspace MSRV 1.74 (`Cargo.toml:17`).
It is a dev-only dependency and the local toolchain is 1.99.1, so
nothing breaks here — but an MSRV-1.74 job that resolves dev-deps
for wasm32 may fail or need an older compatible 0.3.x. Target-gating
the dev-dependency (§5, B1) keeps native MSRV resolution untouched;
the wasm32 MSRV question stays an explicit H0-bis decision, never a
silent workspace MSRV bump.

## 4. Runner options compared

| Option | Mechanism | On this box | Verdict |
|---|---|---|---|
| **`cargo test` + `wasm-bindgen-test-runner`** (recommended) | §3; CLI+runner 0.2.130 already installed and lock-matched | Blocked only by driver+browser provisioning and the exit-133 headless launch | Fewest moving parts; same command shape as native tests. **Choose this.** |
| `wasm-pack test --headless --chrome` | Wraps the same runner, can fetch driver/browser tooling | Not installed; aarch64 auto-download unverified | Rejected for now: adds a second tool to pin/provision for zero benefit over the installed runner. Revisit only if it demonstrably provisions arm64 driver+browser in one step. |
| Firefox + geckodriver | Same runner, Gecko driver | Neither binary present; apt route is snap | Viable second-browser matrix later (Mozilla ships linux-aarch64 builds), not the first test. |
| Remote WebDriver (`CHROMEDRIVER_REMOTE` etc.) | Runner talks to an external grid | No grid available | Keep in pocket for CI: an x86_64 CI runner with a provisioned grid is a legitimate way to run browser tests while this aarch64 box only compiles wasm32. |
| Custom Playwright/Puppeteer harness | Serve `wasm-bindgen` output, drive via CDP from Node | Browsers cached (but headless launch exits 133), no `playwright` npm package installed | Deferred: strictly more project code (server + driver + page) to maintain than the built-in runner, and it inherits the same broken headless launch. |
| Trunk | Bundler/dev server for apps | 0.22.2 present | Not a test runner; at most serves the interactive `NO_HEADLESS` page manually. Ignore for CI. |
| Node/Deno mode | In-process JS runtime | Node present, Deno absent | Non-DOM logic only; cannot cover `mount`, effects on text nodes, or click dispatch. Not a substitute. |

Provisioning route (pick one, pin it, in the H0 ticket):

- **A. Local spike on this box:** obtain an **aarch64 chromedriver
  matching Chrome 158.0.8127.18** (the cached 1254 browser; do not
  mix with the cached 153 browser), set
  `CHROMEDRIVER=<path>` and point `webdriver.json`'s
  `goog:chromeOptions.binary` at the cached Chrome — *after* fixing
  or circumventing the exit-133 headless launch (try, in order:
  different Chrome channel/build, `--disable-setuid-sandbox`,
  larger `/dev/shm`, running outside the restricted sandbox). If the
  launch cannot be fixed here, record that honestly and fall through
  to B.
- **B. x86_64 CI:** run the browser job on a normal amd64 runner
  where Chrome+chromedriver provisioning is routine; this aarch64
  box keeps the wasm32 compile check + native tests. Less
  consequential than it sounds — the test's value is in CI, not on
  any one dev machine.
- **C. Firefox arm64 tarball + geckodriver:** fallback if Chrome
  arm64 driver acquisition proves impossible; needs the same
  headless-launch proof.

## 5. Suggested ticket breakdown (one file per ticket, `AGENTS.md` rule 1)

| # | File | Content |
|---|---|---|
| B1 | `crates/lumen-web/Cargo.toml` | Target-gated dev-dependency `[target.'cfg(target_arch = "wasm32")'.dev-dependencies] wasm-bindgen-test = "0.3.80"`; `Cargo.lock` follows. Verify the lock keeps `wasm-bindgen 0.2.130`. |
| B2 | `.cargo/config.toml` (new) | `runner = 'wasm-bindgen-test-runner'` for `wasm32-unknown-unknown`. Alternative without a repo file: `CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER` env in the CI/script that invokes tests — decide in B2, document the choice here. |
| B3 | `crates/lumen-web/tests/browser_counter.rs` | Minimal first test (§6). Wasm-only file; compiles empty on native. |
| B4 (conditional) | `webdriver.json` or CI/script file | Only if route A needs a `binary` capability or CI needs driver env vars pinned. Never machine-local absolute paths committed without an env override. |

Each ticket: `cargo test -p lumen-web` (native, rule 4) plus, once a
driver works, the wasm command in §7. A ticket that cannot launch a
browser reports that as its result — a skipped browser test is never
reported as passed (same honesty rule as `docs/ci-wasm.md`).

## 6. Minimal first test: mount counter, click, assert text

Goal: prove the whole chain — wasm test binary → headless browser →
`mount` creates DOM → click listener fires → signal effect rewrites
exactly the bound text node. Deliberately the smallest useful test,
mirroring the demo counter (`crates/lumen/tests/demo_snapshot.rs:11-37`)
without Material components.

Sketch for B3 (illustrative; the ticket may need a `web-sys` feature
such as `HtmlElement` — adding it to `lumen-web`'s wasm features is
inside B1/B3 scope, production code untouched):

```rust
#![cfg(target_arch = "wasm32")]

use lumen_core::{signal, Effect};
use lumen_view::el;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn mount_counter_click_updates_text() {
    let window = web_sys::window().unwrap();
    let document = window.document().unwrap();

    // Fresh container per test: tests share one page/document.
    let container = document.create_element("div").unwrap();
    container.set_id("browser-counter-test");
    document.body().unwrap().append_child(&container).unwrap();

    let count = signal(0i64);
    let label = signal("Klicks: 0".to_string());
    let _mirror = Effect::new({
        let (c, l) = (count.clone(), label.clone());
        move || l.set(format!("Klicks: {}", c.get()))
    });

    let view = el("div")
        .child(el("p").child(label).build())
        .child(
            el("button")
                .onclick({
                    let c = count.clone();
                    move || c.update(|n| *n += 1)
                })
                .child("Zähler erhöhen")
                .build(),
        )
        .build();

    let _mount = lumen_web::mount(&view, &container); // keep alive

    let p = container.query_selector("p").unwrap().unwrap();
    assert_eq!(p.text_content().unwrap(), "Klicks: 0");

    let button = container.query_selector("button").unwrap().unwrap();
    let click = web_sys::Event::new("click").unwrap();
    button.dyn_ref::<web_sys::Node>().unwrap()
        .dispatch_event(&click).unwrap();
    assert_eq!(p.text_content().unwrap(), "Klicks: 1");

    button.dyn_ref::<web_sys::Node>().unwrap()
        .dispatch_event(&click).unwrap();
    assert_eq!(p.text_content().unwrap(), "Klicks: 2");

    drop(_mount);
    container.remove();
}
```

Notes for the implementer:

- Keep `_mount` **and** `_mirror` alive until after the assertions;
  dropping either disables updates (`Mount` drop disposes effects +
  listeners, `lib.rs:17-23,43-54`). Cleanup order: drop handles,
  then remove the container.
- Query **within the container**, never `document`-wide — sibling
  tests share the page.
- Dispatching a real `click` `Event` on the button node exercises
  the actual listener registration; it does not need focus or layout.
- Assert exact `text_content` of the `<p>` (the `Dynamic` node), not
  `container` text, so a static-text or button-label regression
  cannot hide behind a substring match.
- Optional second assert in the same test, only if free: after
  `drop(_mount)`, `count.update(...)` must not change the detached
  `<p>` — proves disposal, foreshadowing hydration acceptance tests
  (`docs/hydration.md` §11) without growing scope.

## 7. Commands (for B1–B3 implementers)

```bash
# Native regression gate (always):
cargo test -p lumen-web

# Browser test (needs B1+B2 and a provisioned driver, §4):
CHROMEDRIVER=/path/to/arm64/chromedriver-matching-chrome-158 \
WASM_BINDGEN_TEST_WEBDRIVER_JSON=/path/to/webdriver.json \
cargo test -p lumen-web --target wasm32-unknown-unknown --test browser_counter
```

`wasm_bindgen_test_configure!(run_in_browser)` makes
`WASM_BINDGEN_USE_BROWSER=1` unnecessary. Expected failure modes, in
the order you will meet them: `failed to find a suitable WebDriver
binary` (§3.3), driver/Chrome version mismatch (§3.5), headless
launch exit 133 (§2). Each is a provisioning defect, not a test
failure — report it as such.

## 8. Open questions

- Can aarch64 Chrome headless be made to launch in this container at
  all (exit 133)? If not, route B (§4) becomes the recommendation
  and this box keeps compile-only wasm coverage.
- Which exact `wasm-bindgen-test` 0.3.x is the newest whose
  `rust-version` the MSRV gate tolerates — or is the wasm32 test job
  exempt from MSRV 1.74 by explicit decision?
- Does `webdriver.json` resolve relative to the workspace root or
  the crate directory under `cargo test -p lumen-web`? Verify in B4
  before committing any path.
- Once B3 passes, hydration tests (`docs/hydration.md` §11) are the
  follow-on consumers — identity assertions (`isSameNode`, child
  counts, focus retention) need `web-sys` features beyond today's
  list; that audit is hydration ticket H2's job, not H0's.

## Sources

- Repo: `AGENTS.md`; `docs/hydration.md` §11/§13 (H0); `docs/ci-wasm.md`;
  `docs/wasm-build.md`; `crates/lumen-web/src/lib.rs`;
  `crates/lumen-web/Cargo.toml`; `crates/lumen/tests/demo_snapshot.rs`.
- wasm-bindgen guide at `0.2.130` (`wasm-bindgen-test/browsers.md`,
  `wasm-bindgen-test/usage.md`) via Context7 (`/wasm-bindgen/wasm-bindgen`).
- Installed runner source:
  `wasm-bindgen-cli-0.2.130/src/wasm_bindgen_test_runner/headless.rs`
  (driver lookup, capabilities, headless args) and
  `wasm_bindgen_test_runner.rs` (`NO_HEADLESS`, timeouts).
- crates.io metadata for `wasm-bindgen-test 0.3.80` (`cargo info`;
  manifest pins `wasm-bindgen =0.2.130`, `rust-version = 1.81`).
- Local read-only checks: `rustup target list --installed`,
  `command -v` for all tools in §1, Playwright-cache Chrome
  `--version` and headless `--dump-dom` launches (exit 133).
