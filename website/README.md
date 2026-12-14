# Lumivy website

The website for Lumivy, built with Lumivy. Every page is rendered to static
HTML at build time; the interactive parts (header, search, the live cart
demo, the code tour, the playground demos and the benchmark) are "islands"
that hydrate in the browser from one WebAssembly bundle.

## Build and preview

Needs the `wasm32-unknown-unknown` target and `wasm-bindgen-cli` 0.2.130
(the version pinned in `Cargo.toml`). `wasm-opt` from binaryen is optional
and makes the bundle smaller.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130

cd website
cargo run --release -- dev               # build into dist/, serve at http://127.0.0.1:8000
cargo run --release -- build             # build only
cargo run --release -- serve --port 8000 # serve an existing dist/
```

Options for `build`:

| Option | Default | Use |
|---|---|---|
| `--base /lumivy/` | `/` | Serve the site from a subfolder, e.g. GitHub Pages project sites |
| `--out <dir>` | `website/dist` | Output folder (only the default one is wiped before a build) |
| `--site-url https://...` | none | Absolute URL for canonical links, `sitemap.xml` and `robots.txt` |

In Git Bash, `--base /lumivy/` is rewritten into a Windows path; write
`--base lumivy` there (the build refuses a base that looks like a path).

The output is plain files: `index.html` per page, fingerprinted assets in
`assets/`, `404.html`, `robots.txt` and, with `--site-url`, `sitemap.xml`.
The site also serves `llms.txt` and `llms-full.txt`. The first is a short
index with links to individual Markdown files. The second combines the
listed sources. Edit `../llms.txt` to change their order or selection.
The builder reads the same recipes embedded in `lumivy guide`.

## Deployment

`.github/workflows/pages.yml` builds the site on every push to `main` and
publishes it with GitHub Pages at https://nino4you.github.io/lumivy/.

## Layout

| Path | What it is |
|---|---|
| `src/main.rs`, `src/site/` | The `site` command: pages, Markdown rendering, asset build, dev server |
| `src/content.rs` | All copy for the start page in English and German |
| `src/islands/` | Header and search, hero demo, code tour, benchmark |
| `src/demos/` | Playground demos; their source is shown on the page |
| `src/snippets/` | Code tour snippets, compiled and tested with the crate |
| `src/highlight.rs` | Syntax highlighter for Rust, shell, TOML and HTML |
| `build.rs` | Builds the search index from the headings in `../docs` |
| `assets/site.css` | The whole design: tokens, light and dark theme, components |
| `content/` | Website-only text, e.g. the English translation of `docs/tutorial.md` |

The docs pages come straight from `../docs/*.md`, `CHANGELOG.md` and the
performance budget, so they update with the repository. Links between
Markdown files become site links; links to source files go to GitHub.

`docs/tutorial.md` is written in German. The site shows the English
translation in `content/tutorial.en.md` at `/docs/tutorial/` and the German
original at `/docs/tutorial/de/`. Update both when the tutorial changes.

## Checks

```sh
cargo fmt --manifest-path website/Cargo.toml --check
cargo clippy --manifest-path website/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path website/Cargo.toml
cargo clippy --manifest-path website/Cargo.toml --lib --target wasm32-unknown-unknown -- -D warnings
```

CI runs the same four commands.
