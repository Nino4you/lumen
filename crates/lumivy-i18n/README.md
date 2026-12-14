# lumivy-i18n

Minimal, dependency-light localization primitives for Lumivy: one
`Signal<Locale>` as the source of truth, string lookup with a fallback chain, and plain `{name}` interpolation. No plurals
and no locale-aware number/date formatting (see [`docs/i18n.md`](../../docs/i18n.md)).

- `Locale` — shipped languages, closed for v1: `En` (the default) and
  `De`. `Locale::ALL` lists every variant, `Locale::parse(tag)` /
  `FromStr` accept a BCP 47 tag by primary subtag (`"de-DE"`, `"en_US"`,
  case-insensitive; unknown input is `None` / an error), and `as_str()`
  yields `"en"` / `"de"`.
- `I18n` — long-lived context owning the locale signal, the fallback
  locale, and the app-supplied `(locale, key) -> template` dictionary.

Lookup resolution is **active locale -> fallback locale -> key verbatim**,
and never panics on missing data. `t()` is an untracked snapshot (event
handlers, setup); `t_tracked()` reads the locale signal inside an
effect/computed so the caller re-runs when the locale switches.
`t_with()` / `t_tracked_with()` additionally interpolate `{name}`
placeholders via `interpolate_tpl` (unknown placeholders stay verbatim,
unused params are ignored).

## Example

```rust
use lumivy_i18n::{I18n, Locale};

let i18n = I18n::with_entries(
    Locale::En,
    Locale::En,
    &[
        (Locale::En, "nav.home", "Home"),
        (Locale::De, "nav.home", "Start"),
        (Locale::En, "nav.settings", "Settings"),
    ],
);

assert_eq!(i18n.t("nav.home"), "Home");

i18n.set_locale(Locale::De);
assert_eq!(i18n.current_locale(), Locale::De);
assert_eq!(i18n.t("nav.home"), "Start");
// Missing in De, present in the En fallback.
assert_eq!(i18n.t("nav.settings"), "Settings");
// Missing everywhere: the key itself, verbatim.
assert_eq!(i18n.t("nav.missing"), "nav.missing");
```

Create one `I18n` at app setup and keep it alive for the tree's lifetime
(`I18n::new` takes a `HashMap` dictionary, `I18n::empty` an empty one,
`insert` adds or replaces a single entry). Clones of `i18n.locale` handed
out earlier observe `set_locale` changes.
