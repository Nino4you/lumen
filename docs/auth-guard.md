# Auth guard sketch: nav guard + token signal

Status: **sketch only — nothing implemented, and this document contains
no code.** It depends on the *proposed* navigation guards in
`docs/nav-guards.md` (itself "design proposal only — nothing
implemented", §1/§3 there). Priorities follow `AGENTS.md`:
**Performance > Readability > Design**. This ticket touches exactly
this one file; no Cargo/workspace/`lib.rs` change, no new public API
in `lumen-core`/`lumen-router`, and no existing API renamed or removed
(`AGENTS.md` rules 1 and 7).

> **Frontend-only warning, up front:** the guard sketched here is a
> navigation/UX gate, not authentication and not a security boundary.
> It sequences in-app page transitions based on whether a token-shaped
> value is present in a client-side signal. Anyone who controls the
> client can bypass it. Real access control must be enforced by a
> server on every request (§6). If that sentence makes the sketch
> useless for your app, that is the correct conclusion — do not ship
> this as protection.

## 1. Goal and non-goals

Goal: show, on paper, how an app-level "login wall" fits the nav-guard
pipeline from `docs/nav-guards.md` — specifically its per-route guard,
its `Redirect` decision, and its snapshot-at-attempt-time reading
model (§2 rules 1–3, §3.1, §4 there) — driven by a single app-owned
token signal. The motivating example is the one `docs/nav-guards.md`
already uses (§1, §7): a logged-out attempt at a protected page lands
on the login page, and after "login" the user can continue to the
originally requested page.

| In scope for this sketch | Explicitly out of scope |
|---|---|
| One app-owned token signal; presence = "some session-shaped value is set" | Any real auth server: no network call, no credential verification, no token issuance |
| One reusable auth guard registered for each protected route pattern | Token format, signing, expiry checks, refresh, rotation, revocation |
| Redirect from a protected target to `/login` while logged out, remembering the target (`next`) | Cookies, `localStorage`/`sessionStorage` persistence, OAuth/OIDC flows |
| Login/logout as local signal transitions in app handlers | Roles/permissions/claims (the guard knows presence only, §3) |
| Inherited behaviour for deep links, Back/Forward, SSR (§4) | A login page design/UI (Material 3 rule in `AGENTS.md` applies to any later UI ticket; none is proposed here) |
| Security caveats of a purely frontend gate (§6) | Protecting data: there is no backend in this sketch, so there is nothing server-side to protect |

## 2. The token signal (app state, not router state)

The token lives in app state owned at the root next to the `Router`,
created once at setup — the same lifetime rule `docs/nav-guards.md`
§3 gives guard registration (registering inside a component body
would stack duplicates per call). Conceptually:

- **State:** one signal holding an optional token string. `None`
  (or an empty string, normalised away by app login/logout helpers)
  means "no session-shaped value present"; `Some(token)` means
  "a value is present". That is the entire meaning.
- **Presence is not validity.** In this sketch the guard checks only
  that a non-empty value is present. It does not parse, verify a
  signature, check expiry/issuer/audience, or compare against anything
  server-issued, because there is no server. A hand-typed placeholder
  set by demo login code (§5) passes exactly like a real token would.
  That is intentional for a UX sketch and disqualifying for security
  use (§6).
- **In-memory only.** The signal is seeded empty on load. Reloading
  the page therefore returns to logged-out, and a deep link after
  reload is judged logged-out (§4). Persistence — where, in what
  form, with what theft/XSS exposure — is a separate security-reviewed
  ticket, deliberately not sketched here (§6.3).
- **Guard reads are snapshots.** The guard reads the signal untracked
  at navigation-attempt time (`docs/nav-guards.md` §4): it subscribes
  to nothing, re-evaluates on every attempt and every redirect hop,
  and changing the token later does not by itself re-run any guard or
  eject the user from the page they are on. Views that want to show
  auth chrome (a logout button, an avatar placeholder) may read the
  same signal tracked in their own bindings — presence only, again.
- **The value is never displayed or logged by the guard.** The guard
  needs presence, not contents, so it should not clone the token into
  outcomes, logs, or the URL. The redirect URL carries the attempted
  destination (`next`), never the token (§5, §6.4).

A future real system would replace "presence" with a server-validated
session; at that point the guard's snapshot read would more likely be
a synchronous "session snapshot" signal fed by app code — the seam
`docs/nav-guards.md` §9 already names for slow/async checks. Nothing
in this sketch designs that.

## 3. Guard placement and decisions

Registration follows `docs/nav-guards.md` §3/§3.1: guards are added
once at root setup, the auth guard is a per-route guard
(`add_route_guard`) registered for each protected pattern, and guards
decide by return value — they must not navigate themselves (§3 note
there). One shared guard closure capturing a clone of the token
signal handle can be registered for every protected pattern; the
router stays generic and gains no auth types.

Example route split used in this sketch (app-chosen, not framework
prescription): `/` and `/login` public; patterns such as
`/dashboard/*` and `/admin/*` protected. Only patterns present in the
route table can ever be the resolved pattern a route guard keys on
(`docs/nav-guards.md` §3); a protected pattern forgotten at
registration is unprotected — an app-side checklist concern, and one
more reason this is not a security boundary.

Per navigation attempt, the decision table is:

| Attempted target | Token signal | Auth-guard decision |
|---|---|---|
| Protected pattern | present, non-empty | Allow |
| Protected pattern | absent or empty | Redirect to the login path with the attempted target remembered as `next` |
| `/login` itself | any | Allow — no route guard is registered for it in this sketch, so no exemption logic is needed; if a global guard is ever used instead, it must exempt `/login` explicitly or the loop detector stops the attempt (`docs/nav-guards.md` §3.1, §6) |
| Unmatched path (`pattern: None`) | any | Route guard does not fire; the app's existing 404 handling applies unchanged (`docs/nav-guards.md` §3.1) |
| Public pattern | any | No auth guard registered; Allow |

Notes:

- **Redirect, not Block.** Unlike a dirty-form guard, a logged-out
  user has a recovery path, so the decision is `Redirect`, and the
  pipeline re-runs all guards for the login hop (§3.1 there), commits
  exactly once at the final target, and never paints or pushes
  history for the intermediate protected target (§2 rules 1–2, §5.1
  there). `Blocked`/`RedirectLoop` outcomes remain possible from
  *other* guards or a misconfigured login exemption; the calling
  handler owns feedback from the outcome (an app snackbar signal),
  per `docs/nav-guards.md` §4.
- **Per-route over global, for v1 readability.** A single global
  allowlist guard (default-deny, exempting public patterns) is the
  alternative; it is rejected here because per-route registration
  makes "which pages need a token?" greppable at setup, and both
  kinds share one decision type (`docs/nav-guards.md` §9). If the
  protected set grows large, revisit — a default-deny global guard is
  the safer *UX* shape, still not a security control.
- **No roles.** "Logged in" is the only question this guard can ask.
  An admin-only area cannot be expressed by token presence; bolting
  role claims onto this signal without server validation would only
  deepen the false sense of security (§6.2). Deferred, §7.
- **Optional guest-only variant (not core sketch).** A route guard on
  `/login` could redirect an already-token-present visitor to the
  validated `next` or a default landing page. It composes: on the
  next hop the auth guard above allows, because the token is present.
  It is optional because it adds a second guard and a loop risk if
  the fallback is ever `/login` again (§6 backstop). Decide only when
  a real consumer appears.

Cost, per `docs/nav-guards.md` §8: one untracked presence check per
guard per hop, short-circuiting at the first decision; navigations
happen at human timescale, so no perf-budget concern, and no new
subscriptions are created if §2's untracked rule is honoured.

## 4. Flows and inherited edge cases

Login (demo form submit handler in app code, in this order):

1. The handler performs whatever *demo-only* local acceptance the
   example wants. There is no credential check worth the name, and
   none must be mistaken for one (§6.5).
2. The handler sets the token signal **first**, then navigates —
   ordering matters because guards judge a snapshot as of the attempt
   (`docs/nav-guards.md` §4). It navigates to the validated `next`
   target remembered from the redirect (§5), or to a fixed default
   landing page when none is usable.
3. On the attempt, the auth guard now sees a present token and
   allows; one commit lands on the final page.

Logout (app handler, mirror order): clear the token signal **and**
any sensitive app state that was rendered while "logged in" (already
painted DOM and other signals do not erase themselves), then
explicitly navigate to `/login`. Clearing the token alone ejects
nobody (`docs/nav-guards.md` §2 rule 3); before the explicit
navigation the user is still looking at the protected page, which is
fine for a UX gate and meaningless for security (§6).

Inherited behaviour, by reference to `docs/nav-guards.md` — the auth
guard changes none of it:

- **Deep link / initial load (§5.3 there):** no guard evaluation at
  startup; `Router::new` seeds the committed path from the URL. A
  deep link to a protected page therefore *loads* it in the shell
  while logged out. Optional app-level mitigation, still UX-only:
  bootstrap code (or the protected view itself) can treat an absent
  token as "show nothing sensitive / navigate to login" — but any
  code or data shipped in the bundle is already public (§6.1), and an
  effect-driven bounce may paint first. Do not present this as closing
  the hole.
- **Back/Forward (§5.2 there):** `popstate` cannot be vetoed; the
  planned repair rewrites the URL with `replaceState` and leaves the
  signal uncommitted on block/redirect-loop. For the auth guard that
  means Back into a protected entry while logged out ends up back on
  the login/from page after correction, with the known duplicated
  history-entry wart. The query-less `pathname`-only limitation
  there applies to `next` reconstruction too.
- **SSR (`render_to_string`):** runs no guards and renders the seeded
  path; the token signal is a client-session concept and is empty on
  the server unless app code seeds it. Server-rendered protected
  markup must contain nothing secret (§6.1).
- **Retries re-evaluate (§2 rule 3, §4 there):** the same protected
  target attempted before login redirects, and attempted again after
  login allows — no caching of the earlier verdict, no manual reset.

## 5. Remembering and validating `next`

The redirect carries the attempted target exactly as the nav-guard
pipeline presents it (the hop's `to`, including any query), mirroring
`docs/nav-guards.md` §7. Two inherited limitations ride along: there
is no percent-encoding/decoding anywhere in `parse_query`/
`match_path` today (separate concern, see §7 there), so targets with
reserved characters in `next` are not round-tripped reliably; and the
value sits in the URL, visible in history and logs (§6.4).

Because `next` reaches the post-login navigation, it must be treated
as untrusted input — the classic open-redirect shape. Validation
rules for the sketch (app handler responsibility, not router core):

- Accept only a local absolute path: starts with a single `/`, is not
  protocol-relative, carries no scheme or host, and is not `/login`
  itself (loop).
- Preferably require that it resolves to a known route pattern;
  anything else falls back to the fixed default landing page.
- On any doubt, use the default. `next` is a convenience, never a
  requirement, and a longer allowlist is a readability trade-off to
  make explicitly, not silently.

## 6. Security caveats (frontend-only)

This section is part of the sketch, not a footnote to it. The design
intentionally provides **no** real authentication.

### 6.1. Not a security boundary — bypass is trivial

`Router.current` is a public signal and `MemoryHistory::push` writes
independently; both bypass guards by construction (`docs/nav-guards.md`
§2 rule 5). Beyond those APIs, an attacker controls the client: they
can set the token signal to any value from devtools, edit the shipped
bundle, call the router directly, use a deep link (§4), or read the
protected components and data out of the downloaded application
without navigating at all. **Anything rendered, routed, or embedded
in the frontend is public information.** The guard only saves honest
users from typing a protected URL by hand.

### 6.2. No server, no enforcement

There is no auth server in this sketch: no issuance, validation,
expiry, refresh, revocation, or per-request check exists to consult.
Consequently the guard cannot authorise anything — not page access
(§6.1) and certainly not data or actions. A real application must
authenticate and authorise **on the server, per request**, and treat
every frontend route check as decoration. If an API ever returns
admin data to a client because a route guard "allowed" it, that is
the bug this sketch is warning about. Likewise, never encode trust in
client-side token contents: parsing expiry or claims from a
client-held token can at most drive a UX hint, since the holder can
forge all of it.

### 6.3. Token storage is the risk you inherit later

The sketch keeps the token in memory only (§2), accepting reload =
logged out. The moment a follow-up persists a *real* credential, the
storage choice becomes a security decision: browser storage readable
by script is one XSS hole away from theft; a cookie the guard cannot
read forces a different session-signal design; URLs must never carry
tokens. None of that is designed here, and none of it should be
bolted on without its own review (TLS, secure/httpOnly cookie
semantics, CSRF, rotation, revocation — server territory).

### 6.4. URL and redirect hygiene

`next` in the login URL leaks the intended destination — which may
contain object ids or query data — into history, server/proxy logs,
and referrers. Prefer a default landing page over `next` where the
destination is sensitive, and never put token material in query
strings. Unvalidated `next` handling is an open redirect (§5);
validated or not, login pages are phishing-shaped by nature, so a
lookalike origin serving this sketch is indistinguishable to users —
another reason the sketch must not be mistaken for a login system.

### 6.5. Demo login must not graduate

Whatever accepts the demo form submission (in the extreme, "any
non-empty input sets the token") is a placeholder with zero
credential semantics. It must not be reused, hardened incrementally,
or presented as a stepping stone to production auth: password
handling, throttling, breach checks, and session lifecycles belong to
a server-side design. Shipping this sketch's login flow against real
credentials would be a credential collection point, not a login.

### 6.6. What the guard *does* buy

Honest scoping cuts both ways: for a demo or a purely client-side app
with no secrets, the guard is a tidy UX pattern — logged-out users
are not greeted with a broken admin page, the attempt is remembered,
and after "login" (a local state flip) they continue where they meant
to go, with one clean history commit instead of set-then-revert
paint (`docs/nav-guards.md` §1, §9). That is a navigation nicety, in
the same category as hiding a menu item. Menu items and guards are
both cosmetics; the server is the lock.

## 7. Open questions / deferred

- **Bootstrap check for deep links** (§4): whether app startup should
  immediately attempt a guarded navigation (or render a placeholder)
  when seeded onto a protected path while logged out — UX polish with
  a possible first-paint flash; decide with a real consumer.
- **`next` fidelity:** percent-encoding/decoding for redirect targets
  (inherited limit, `docs/nav-guards.md` §7) and whether `next`
  should preserve the full query or only the path (§6.4).
- **Persistence and restore-on-reload** of the token signal (§2,
  §6.3): storage medium, multi-tab divergence (in-memory signals are
  per-tab and silently disagree), and restore timing versus the
  first guarded attempt. Security review required before any design.
- **Expiry/session-end handling:** a token that becomes stale while
  the user sits on a protected page — guards do not re-run on their
  own (§2), so any "session expired, eject" behaviour is an explicit
  app effect ending in navigation, designed separately.
- **Roles and finer-grained access** (§3): requires server-validated
  identity; explicitly not expressible by token presence here.
- **Guest-only `/login` redirect** (§3): optional variant, only if a
  real consumer appears.
- **Async validation:** a future server-backed session check is
  async, which `docs/nav-guards.md` §9 defers for guards generally
  (pending state, attempt generation). The synchronous snapshot
  signal in §2 is the seam such a design would feed.
- **Testing, when an implementation ticket exists:** scenario matrix
  only, no harness designed here — logged-out attempt redirects and
  commits only the login page; token-present attempt allows;
  `/login` never loops; empty token behaves as absent; retry after
  login re-evaluates and allows; logout then Back/Forward attempt is
  corrected per `docs/nav-guards.md` §5.2; invalid/`//`/`/login`
  `next` values fall back to the default landing page. Those belong
  to a future one-file implementation ticket under `AGENTS.md` rules
  1–2, gated on `docs/nav-guards.md` ticket G1 landing first.

## 8. Alternatives considered (brief)

- **Watcher effect on the router signal (set-then-revert):** rejected
  for the reasons in `docs/nav-guards.md` §1/§9 — paints the
  protected page for a pass, pollutes history, and fights the signal
  model. The guard pipeline's plan-then-commit-once is the point.
- **Hiding links/menu items when logged out:** insufficient alone —
  deep links and typed URLs skip the menu entirely (§4), and it
  duplicates the decision at every link. Fine as chrome, not a gate.
- **Wrapping every navigation call site by hand:** rejected — it is
  the scattered status quo `docs/nav-guards.md` §1 criticises, and
  every new call site is a fresh bypass opportunity.
- **Auth types/API in `lumen-router` core:** rejected for this
  sketch — the router stays generic; the token signal and guard
  closure are ordinary app state, exactly as the dirty-form guard in
  `docs/nav-guards.md` §7 is app state. A reusable app-level helper
  (one closure factory, registered per protected pattern) is the most
  structure proposed here, and even that belongs to a future
  implementation ticket, not this document.
- **Blocking instead of redirecting:** rejected — a block strands the
  user with no path to login (§3); redirect is the auth-shaped
  decision, and the pipeline's loop detector (§6 there) is the
  backstop if the login exemption is misconfigured.
