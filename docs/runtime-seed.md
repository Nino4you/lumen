# Runtime seed switching: why it is hard, options, recommendation

Analysis only — no code exists for this today and nothing here is
implemented. Sources: `crates/lumen-material/src/palette.rs`,
`crates/lumen-material/src/lib.rs`, `crates/lumen-material/Cargo.toml`,
`docs/css-delivery.md`, `docs/perf-budget.md`, and the upstream generator
`/root/projects/mitschrift/src/ui/theme/palette.ts` that produced the
current tables.

## 1. Current state

- The palette is **two compile-time tables**, `LIGHT` and `DARK`
  (`palette.rs:63`, `palette.rs:99`), each holding all 33 M3 colour roles
  for the fixed brand seed `BRAND_SEED = "#4F5BD5"` (`palette.rs:8`),
  generated offline with `SchemeTonalSpot` at standard contrast. The file
  header says so explicitly: *"Static tables instead of runtime HCT math:
  zero cost at startup, readable as data. Regenerate with the TS source if
  the seed changes"* (`palette.rs:1`).
- `Palette::for_scheme` (`palette.rs:136`) only selects between those two
  tables. There is no seed parameter anywhere in the Rust code.
- Every `Palette` field is a `&'static str` (`palette.rs:27`), and
  `Palette` derives `Clone, Copy`. `surfaces()` likewise returns
  `&'static str` triples (`palette.rs:211`).
- `Palette::to_css_vars(selector)` (`palette.rs:146`) renders any
  `Palette` value as a CSS-variable block under any selector, so
  light/dark switching today is a class swap on an ancestor (see
  `docs/css-delivery.md` §5), not a re-render.
- Components never see a colour: they emit semantic classes only
  (`components.rs:3`), and `MATERIAL_CSS` uses only `var(--md-*)`
  (`lib.rs:18`). A hex literal appears in the Rust sources only in
  `palette.rs`, its tests, and comments.

## 2. Why runtime seed switching is hard

The difficulty splits into two very different problems. Only one of them
is actually hard.

### 2.1 Applying a new palette is *not* hard

Because styling is entirely CSS variables, switching the seed means
replacing one variable block (`--md-primary: …`, 36 variables in total).
No component changes, no View-tree re-render: on the server, regenerate
the page string; in the browser, replace the variable values on
`:root`/`.dark`. This part already works for any `Palette` value.

### 2.2 Generating the palette from a seed does not exist in Rust

A seed (`#4F5BD5`, or any other colour) is not a palette. Turning one
hex value into 33 role colours is the whole Material 3 dynamic-colour
algorithm, and in this project it lives only in TypeScript upstream
(`mitschrift/src/ui/theme/palette.ts:55`): parse the seed to ARGB,
convert to HCT (hue/chroma/tone, built on the CAM16 appearance model and
the L* lightness scale), build a `SchemeTonalSpot`, then resolve each of
the 33 `MaterialDynamicColors` roles through its tone rules for the
requested light/dark scheme. Lumen has no equivalent: `lumen-material`
depends only on `lumen-core` and `lumen-view`
(`crates/lumen-material/Cargo.toml`), and there is no colour-math code
anywhere in the repo. **The missing piece is a generator, not a switch.**

### 2.3 The `&'static str` representation locks out computed colours

`LIGHT`/`DARK` work because every hex string is a string literal with
static lifetime. A palette computed at runtime produces owned strings
whose lifetime is tied to the computation — they cannot be stored in the
current `Palette` without leaking memory or changing the field types.
That change ripples: `Palette` is public API (AGENTS.md rule 7: do not
rename/remove existing public API), it is currently `Copy` precisely
because its fields are `&'static str`, and `surfaces()` returns
`&'static str`. Any runtime generation therefore starts with a
representation decision (owned strings, `[u8; 7]` hex arrays, or a
numeric colour formatted only inside `to_css_vars`) — before any colour
math is written.

### 2.4 The layered-surfaces heuristic assumes exactly one seed

`to_css_vars` picks the `--md-surface-screen/item/raised` mapping by
comparing `self.primary == LIGHT.primary` (`palette.rs:191`), not by an
explicit `Scheme`. With a single seed this happens to work; with any
other seed — including one whose primary coincidentally equals
`#545A92` — it silently picks the wrong mapping. `surfaces()` has the
explicit parameter; `to_css_vars` needs the same treatment before custom
palettes can be trusted.

### 2.5 Delivery is the caller's problem, today static

The library injects no stylesheet: examples concatenate
`to_css_vars(...)` + `MATERIAL_CSS` into one inline `<style>` per page
render, and the WASM entry point injects nothing, relying on the host
page (`docs/css-delivery.md` §2). There is no runtime theme toggle, no
`prefers-color-scheme` handling, and no persistence anywhere in the repo
(§5). So client-side seed switching in WASM additionally needs a mutable
style target provided by the host page — new delivery work, independent
of colour generation.

### 2.6 Scope: the brand seed is not the only derived colour

`SUCCESS_SEED`, `MARKER_SEED`, and `SUBJECT_COLORS` are independent
constants (`palette.rs:10`), not derived from `BRAND_SEED`, and Lumen has
no equivalents of upstream's `subjectTone`/`markerColors` derivations
(`mitschrift/src/ui/theme/subjectTone.ts`, `buildTheme.ts`). "Switch the
seed" must define whether it covers only the 33 M3 roles or also subject
and marker tones — upstream derives those from a full palette too.

## 3. Options

### Option A — Multiple pre-generated palettes (more static tables)

Generate additional `LIGHT`/`DARK` pairs offline with the existing TS
source (exactly how the current tables were made) and add them as
further constants, emitted only for the active seed.

- **Cost:** a build-time generation step and one table pair per seed
  (~33 short string literals per scheme — negligible in the binary).
  Zero runtime colour math, zero new dependencies, keeps `Copy` and the
  `'static` representation, deterministic and golden-testable.
- **Limit:** only finite, known-ahead seeds work. Delivery must emit
  just the active pair: measured today, one scheme block is 1'066 B raw
  CSS and both schemes ~2'132 B per seed, on top of `MATERIAL_CSS`
  (2'517 B) — budget #3 (`docs/perf-budget.md`) caps the current
  one-seed total at 6'144 B raw, so shipping several seed pairs up front
  in every page would breach it from the second seed. Per-page emission
  of only the active seed keeps the page cost unchanged, but
  client-side switching between seeds then needs the other blocks
  delivered lazily — there is no stylesheet file, server, or code-splitting
  for that today (`docs/css-delivery.md` §4–5).

### Option B — Port HCT / `SchemeTonalSpot` to Rust (runtime generation)

Implement seed → palette generation in `lumen-material`: sRGB/ARGB
parsing, CIE XYZ and CAM16 forward/inverse conversion, HCT tone solving
with gamut intersection, the six tonal palettes, `SchemeTonalSpot`
rules, and the per-role tone mapping for all 33 roles in light and dark
(standard contrast first), cached by seed+scheme like upstream's `Map`
(`palette.ts:52`).

- **Benefit:** arbitrary seeds at runtime — user colour picker,
  wallpaper-derived seeds, per-subject theming (upstream does exactly
  this in `buildTheme.ts:62`). Only the active palette's CSS is ever
  emitted, regardless of how many seeds exist.
- **Cost:** this is the expensive part, and it is mostly *verification*,
  not runtime speed. The port must reproduce upstream bit-for-bit-class
  output: `#4F5BD5` must yield exactly the current `LIGHT`/`DARK` tables
  (e.g. primary `#545A92`/`#BDC2FF`), and golden tests need many seeds
  including edge cases (greys, black/white, high-chroma colours that hit
  the gamut solver). Numerical code in CAM16/HCT is easy to get subtly
  wrong, and any drift shows up as wrong-but-plausible colours.
  Runtime *computation* is a non-issue — generation runs once per
  seed+scheme change and is cacheable — but the code is paid for in
  binary size by every user, including those who never switch seeds,
  against budget #4 (WASM ≤ 512 KiB, aspirational) and the "zero cost at
  startup" rationale in `palette.rs:4`. Whether an existing Rust crate
  can be depended on instead of vendoring a port is a separate
  due-diligence question; none is present today.
- **Prerequisite:** the representation change from §2.3 and the explicit
  `Scheme` fix from §2.4, plus a decision on scope (§2.6).

| | A: pre-generated tables | B: Rust HCT port |
|---|---|---|
| Arbitrary runtime seed | No — finite set only | Yes |
| Runtime colour math | None | Once per seed+scheme, cached |
| Startup / binary cost | ~Nothing | Colour-math code always shipped |
| Public API change | None | `Palette` representation (§2.3) |
| Parity risk vs upstream | None (same generator) | High until golden-tested |
| CSS delivery cost | Active pair only; lazy delivery needed for client switching | Active pair only |

## 4. Recommendation

**Keep the static tables; do not port HCT now.** The project priorities
are Performance > Readability > Design (AGENTS.md), the design rule
fixes the seed at `#4F5BD5`, and there is currently no product
requirement for an arbitrary seed — only for the brand palette. Option B
pays binary size and a large verification burden for a capability nobody
has asked Lumen for yet.

Concretely, in order:

1. **If seed switching is needed for a finite set** (brand variants, the
   ten `SUBJECT_COLORS`, …): use Option A. Generate with the existing TS
   source, add table pairs, emit only the active pair per page. First
   fix §2.4 (pass `Scheme` explicitly in `to_css_vars`) so a non-brand
   palette cannot silently get the wrong layered surfaces.
2. **Only if an arbitrary, user-supplied seed becomes an approved
   requirement** (colour picker, wallpaper, per-subject runtime
   theming): schedule Option B as its own ticket, scoped to include the
   representation decision (§2.3), golden parity tests against the TS
   output for `BRAND_SEED` plus edge-case seeds, a bundle-size
   measurement against budget #4, and the §2.6 scope decision. Do not
   leak generated strings to force them into `&'static str`.
3. **Independent of A/B:** client-side switching in WASM needs a mutable
   style block from the host page (§2.5) — treat that as delivery work,
   not colour work.

Open questions before any implementation: arbitrary vs finite seeds;
SSR-only switching or also client-side in WASM; persistence of the
choice; contrast levels beyond standard (current tables are
standard-contrast only).
