# CSS size: `MATERIAL_CSS` + LIGHT/DARK vars vs. perf budget #3

Measured 2026-12-14, `gzip 1.14`, this machine. No code changed — measurement
only, to give `docs/perf-budget.md` budget #3 exact Ist-Werte instead of its
current estimate.

Caps (`docs/perf-budget.md:24`, hard cap): the reference
`MATERIAL_CSS + LIGHT.to_css_vars(":root") + DARK.to_css_vars(".dark")`
must be **<= 6'144 bytes raw** and **<= 1'536 bytes gzip**.

## Result: under both caps, but `perf-budget.md` numbers are stale

| Reference (budget #3 order) | Raw bytes | gzip default (-6) | gzip -9 |
|---|---:|---:|---:|
| `MATERIAL_CSS` (`crates/lumen-material/src/lib.rs:20-44`) | 2'517 | 707 | 707 |
| `LIGHT.to_css_vars(":root")` (36 vars) | 1'066 | 364 | 364 |
| `DARK.to_css_vars(".dark")` (36 vars) | 1'066 | 369 | 369 |
| **Total (= cap reference)** | **4'649** | **1'205** | **1'206** |
| Cap | 6'144 | 1'536 | 1'536 |
| Headroom | 1'495 (24.3 % of cap unused) | 331 | 330 |
| Utilisation | 75.7 % | 78.5 % | 78.5 % |

Gzip sizes are not additive: the parts compress to 707+364+369 = 1'440
standalone, but the concatenated 4'649 bytes compress to 1'206 because the
repeated `--md-…:` names compress against each other. Always measure the
concatenated reference, in the cap's order.

From here the total can still grow **+32.2 % raw / +27.4 % gzip-9** before
hitting the cap. Note the separate regression rule in `perf-budget.md`
(blocks > +20 % vs. baseline): +20 % on today's values would be 5'578 raw /
1'447 gzip-9 — still under the absolute caps, but already merge-blocking.

Stale estimate in `perf-budget.md:29-32` vs. measured:

| | `perf-budget.md` estimate | Measured | Delta |
|---|---:|---:|---:|
| `MATERIAL_CSS` | 1'895 | 2'517 | +622 (+32.8 %) |
| One palette | ~1'065 | 1'066 | ~0 (correct) |
| Total raw | ~4'027 | 4'649 | +622 |
| Total gzip-9 | ~757 | 1'206 | +449 |

The palette estimate was right; all growth is in `MATERIAL_CSS` (the present
stylesheet has 23 rules — button/card/app-bar/chip/field/switch/checkbox/
headline/body — see breakdown below). The cap still holds, but the estimate
must be updated in a follow-up edit to `perf-budget.md` (not done here:
this ticket touches only this file). The safety margin shrank mostly on the
gzip side (757 claimed → 1'206 actual of a 1'536 cap).

For orientation only (not the cap reference): the demo page ships just
LIGHT + `MATERIAL_CSS` in its `<style>` — 3'583 raw / 1'002 gzip (both
levels). The whole demo HTML file is 3'978 bytes including the trailing
newline from `println!` (395 bytes of HTML around the style block).

## How measured (exact, reproducible)

All sizes via shell (`wc -c`, `gzip -n -c | wc -c`; `-n` drops name/timestamp
from the header, byte size identical).

1. `MATERIAL_CSS`: extracted byte-exact from source — the contents of the
   `r#"… "#` raw string in `crates/lumen-material/src/lib.rs:20-44`,
   including its leading and trailing newline: 2'517 bytes.
2. LIGHT: `cargo run --release -p lumen-demo` (exit 0). Its `<style>` block
   is 3'583 bytes = `LIGHT.to_css_vars(":root")` (1'066) + `MATERIAL_CSS`
   (2'517), verified byte-identical to both extractions above. So the demo
   output itself confirms the source extraction.
3. DARK: no shipped output emits DARK (demo and todo both emit only Light).
   DARK vars were regenerated from the `DARK` table and the emission logic
   in `crates/lumen-material/src/palette.rs` (`to_css_vars`, lines 146-207:
   33 roles in fixed order + `--md-surface-screen/-item/-raised`, dark
   mapping screen=`surface`, item=`surface_container`,
   raised=`surface_container_high`). This regeneration is exact, not
   estimated: applying the identical reconstruction to LIGHT reproduced the
   demo's LIGHT block byte-for-byte, and `:root`/`.dark` selectors are the
   same length (5 chars). Caveat: if `to_css_vars` changes, DARK must be
   re-measured the same way.

Each palette emits 36 declarations (33 M3 roles + 3 layered surfaces), and
LIGHT/DARK expose the identical name set (enforced by
`crates/lumen-material/tests/dark_css.rs`).

`cargo test -p lumen-material` after the measurement: 30 passed, 0 failed
(8 unit + 12 components + 4 dark_css + 6 seeds). No code was changed.

## Breakdown

### `MATERIAL_CSS` per rule (bytes incl. trailing newline; +1 leading newline = 2'517)

| Bytes | Selector |
|---:|---|
| 223 | `.md-checkbox` |
| 221 | `.md-btn` |
| 198 | `.md-field-input` |
| 194 | `.md-chip` |
| 164 | `.md-switch` |
| 154 | `.md-card` |
| 137 | `.md-app-bar` |
| 124 | `.md-chip-selected` |
| 118 | `body` |
| 109 | `.md-checkbox-checked` |
| 96 | `.md-btn-outlined` |
| 95 | `.md-btn-tonal` |
| 91 | `.md-headline` |
| 75 | `.md-switch-on` |
| 72 | `.md-btn-filled` |
| 71 | `.md-body` |
| 69 | `.md-field-label` |
| 61 | `.md-btn-text` |
| 57 | `.md-field` |
| 55 | `.md-field-input:focus` |
| 54 | `.md-app-bar-title` |
| 51 | `.md-checkbox-check` |
| 27 | `.md-btn:active` |

Component groups: checkbox 383 (223+109+51), field 379 (57+69+198+55),
chip 318 (194+124), button variants tonal/outlined/text 252 (95+96+61),
switch 239 (164+75).

### Palette vars: referenced vs. not referenced by `MATERIAL_CSS`

Of the 36 emitted vars per palette (1'066 bytes), only **13 are referenced**
via `var(--md-…)` inside `MATERIAL_CSS` (387 bytes per palette including
selector/closing brace):

`--md-primary`, `--md-on-primary`, `--md-on-secondary-container`,
`--md-secondary-container`, `--md-on-surface`, `--md-on-surface-variant`,
`--md-surface`, `--md-surface-container-lowest`,
`--md-surface-container-highest`, `--md-surface-screen` (the 3rd surface),
`--md-outline`, `--md-outline-variant`, `--md-scrim`.

The other **23 declarations (679 bytes per palette)** are not used by the
stylesheet: `primary-container`/`on-primary-container`, `secondary`,
`on-secondary`, tertiary ×4, error ×4, `background`/`on-background`,
`surface-variant`, `surface-container-low/-container/-high`, inverse ×3,
`--md-surface-item`, `--md-surface-raised`. Repo-wide, the only other
`var(--md-…)` mention is `--md-error` in `docs/forms.md` (planned form
error styling) — i.e. these vars are the public token surface for
consumers/future components, not dead weight by accident.

## Proposed cuts (simulated exactly, from the 4'649 raw / 1'206 gzip-9 baseline)

| Cut | Raw after | gzip-9 after | Saving |
|---|---:|---:|---:|
| A. Referenced-vars-only palettes (both) | 3'291 | 917 | −1'358 raw / −289 gz |
| B. Demo-subset `MATERIAL_CSS` only (8 of 23 rules, 874 B) + full vars | 3'006 | 904 | −1'643 raw / −302 gz |
| A+B combined | 1'648 | 618 | −3'001 raw / −588 gz |
| C. Remove all newlines (vars + stylesheet) | 4'549 | 1'194 | −100 raw / −12 gz |
| D. Shorten doubled hex (`#FFFFFF`→`#FFF`, `#000000`→`#000`) | 4'625 | 1'203 | −24 raw / −3 gz |
| C+D (full vars) | 4'525 | 1'190 | −124 raw / −16 gz |
| A+C+D (referenced vars, minified, hex-shortened) | 3'225 | 905 | −1'424 raw / −301 gz |
| A+B+C+D | 1'598 | 607 | −3'051 raw / −599 gz |

Lines for a shipped page are smaller still: LIGHT-only with referenced vars
is 2'904 raw / 839 gz, and the demo's realistic subset (8 rules +
referenced LIGHT vars) is 1'261 raw / 543 gz. That is the actual wire size
if an app opts in — the cap deliberately counts both full schemas.

Recommendations, in order:

1. **A is the only big lever (−29 % raw), but do it as an opt-in, not by
   shrinking `to_css_vars`.** It would break the documented token contract
   and tests (`dark_css.rs` requires identical LIGHT/DARK name sets and
   spot-checks `background`, `surface-item`, `surface-raised`;
   `docs/forms.md` plans `--md-error`). Add e.g. a minimal/subset emitter
   (or a `used_by_material_css` constant) and keep the full 36-var output as
   default. Low risk to existing users, biggest saving where it matters.
2. **B as per-component stylesheet constants, keeping `MATERIAL_CSS` as the
   aggregate.** The demo uses 8/23 rules; apps not using checkbox/field/
   chip/switch ship ~1.6 KB of rules they never render. Splitting must keep
   the aggregate constant (tests in
   `crates/lumen-material/tests/components.rs` sweep that every emitted
   class is defined in `MATERIAL_CSS`), so this is additive API, no break.
   Note B's saving is app-dependent — the library total under the cap does
   not change unless apps actually opt in.
3. **C (newlines) is nearly free but buys almost nothing under gzip**
   (−100 raw, −12 gz): vars contribute 38 newlines/palette, the stylesheet
   24. Worth doing only in generated var output, and only with test updates
   (`dark_css.rs::var_names` parses line-by-line). Removing newlines from
   the hand-written `MATERIAL_CSS` source trades readability
   (priority #2 per `AGENTS.md`) for −24 raw / ~0 gz — not recommended.
4. **D (hex shortening): −24 raw / −3 gz** from 8 doubled-pair occurrences
   (6× `#FFFFFF` + scrim `#000000` in LIGHT, scrim in DARK). Apply only in a
   minified emitter; keep the `Palette` constants at full `#RRGGBB`
   (seed colours are data/tests compare against them).
5. **Not worth it:** deduplicating `--md-scrim` (the only var identical in
   LIGHT and DARK) saves 20 raw / 1 gz and couples dark to `:root` being
   present. Aliasing duplicate values via `var(--md-…)` is a loss — e.g.
   `--md-surface-raised:#EFEDF4;` (28 B) vs.
   `--md-surface-raised:var(--md-surface-container);` (48 B); likewise
   `--md-background` aliasing costs +10 B. Lowercasing hex saves 0 bytes;
   the 20 spaces in `MATERIAL_CSS` are value separators and cannot go.

Nothing here needs to happen now: at 4'649 / 1'206 the stylesheet sits at
~76–79 % of both caps. The urgent follow-up is only documentation honesty —
replace the stale 1'895 / ~4'027 / ~757 estimate in `perf-budget.md` with
the measured 2'517 / 4'649 / 1'205-1'206, so the >20 % regression rule has
a real baseline. Cuts A/B become relevant when the next component lands:
one more component group (~250–380 raw by the groups above) is affordable,
but two or three would breach the gzip cap first (330 bytes of headroom).
