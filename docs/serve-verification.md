# Serve-Verification: `scripts/serve-demo.sh` (endet-zu-ende)

Datum: 2026-12-14. Repo: `/root/projects/lumen`. Port: `18080`.
Kein Code wurde geändert; diese Datei ist das einzige erstellte Artefakt
(`dist/` wird vom Skript erzeugt und ist per `.gitignore:2` ignoriert).
Geprüft wurden die drei Ticket-Kriterien per `curl` (HEAD/GET), kein
Browser-Lauf — ob das Modul im Browser mountet, ist damit nicht geprüft.

## Voraussetzungen (vor dem Start)

`scripts/serve-demo.sh` baut zuerst Release, prüft dann die
`wasm-bindgen`-CLI, erzeugt per wasm-bindgen `dist/`, kopiert
`examples/demo/index.html` nach `dist/index.html` und `exec`t
`python3 -m http.server ${PORT:-8080} -d dist`.

```text
$ which wasm-bindgen; echo exit:$?
/root/.cargo/bin/wasm-bindgen
exit:0
$ wasm-bindgen --version
wasm-bindgen 0.2.130
$ rustup target list --installed   # enthält wasm32-unknown-unknown
$ ls -lh target/wasm32-unknown-unknown/release/lumen_demo.wasm
-rwxr-xr-x. 2 root root 891K Dec 14 13:00 target/wasm32-unknown-unknown/release/lumen_demo.wasm
```

Die CLI ist also vorhanden (0.2.130, passend zum gelockten Crate laut
`docs/wasm-build.md`); kein `cargo install wasm-bindgen-cli` nötig. Vor
dem Lauf gab es noch kein `dist/`.

## Start (Hintergrund)

```bash
PORT=18080 bash scripts/serve-demo.sh > /tmp/opencode/serve-demo-18080.log 2>&1
```

Bereit nach dem ersten Abfrageversuch; Serverprozess:
`python3 -m http.server 18080 -d dist`.

```text
$ ls -lh dist/
total 120K
-rw-r--r--. 1 root root 4.5K Dec 14 13:05 index.html
-rw-r--r--. 1 root root  82K Dec 14 13:05 lumen_demo_bg.wasm
-rw-r--r--. 1 root root  804 Dec 14 13:05 lumen_demo_bg.wasm.d.ts
-rw-r--r--. 1 root root 1.8K Dec 14 13:05 lumen_demo.d.ts
-rw-r--r--. 1 root root  17K Dec 14 13:05 lumen_demo.js
$ wc -c dist/lumen_demo_bg.wasm dist/lumen_demo.js dist/index.html
 83604 dist/lumen_demo_bg.wasm
 16701 dist/lumen_demo.js
  4592 dist/index.html
104897 total
```

## Prüfung 1+2: HEAD `/` und `.wasm`-Asset

```text
$ curl -sI http://localhost:18080/
HTTP/1.0 200 OK
Server: SimpleHTTP/0.6 Python/3.14.4
Date: Mon, 14 Dec 2026 13:07:42 GMT
Content-type: text/html
Content-Length: 4592
Last-Modified: Mon, 14 Dec 2026 13:05:06 GMT

$ curl -sI http://localhost:18080/lumen_demo_bg.wasm
HTTP/1.0 200 OK
Server: SimpleHTTP/0.6 Python/3.14.4
Date: Mon, 14 Dec 2026 13:07:42 GMT
Content-type: application/wasm
Content-Length: 83604
Last-Modified: Mon, 14 Dec 2026 13:05:06 GMT
```

Zusätzlich (Bonus): `curl -sI http://localhost:18080/lumen_demo.js`
→ `HTTP/1.0 200 OK`, `Content-type: text/javascript`,
`Content-Length: 16701`.

## Prüfung 3: `id="app"` in `index.html`

```text
$ curl -s http://localhost:18080/ | grep -n 'id="app"'
78:<div id="app"></div>
```

Der Body ist die von `examples/demo/index.html` kopierte Host-Seite
(`<script type="module">import init from "./lumen_demo.js"; init();</script>`).

## Server-Log (während der Prüfung)

```text
    Finished `release` profile [optimized] target(s) in 0.42s
127.0.0.1 - - [14/Dec/2026 13:07:33] "GET / HTTP/1.1" 200 -
127.0.0.1 - - [14/Dec/2026 13:07:42] "HEAD / HTTP/1.1" 200 -
127.0.0.1 - - [14/Dec/2026 13:07:42] "HEAD /lumen_demo_bg.wasm HTTP/1.1" 200 -
127.0.0.1 - - [14/Dec/2026 13:07:42] "HEAD /lumen_demo.js HTTP/1.1" 200 -
127.0.0.1 - - [14/Dec/2026 13:07:42] "GET / HTTP/1.1" 200 -
serve-demo exit:143
```

## Aufräumen (Server gestoppt, verifiziert)

```bash
pkill -f "http.server 18080"   # ausgeführt als pkill -f "[h]ttp.server 18080"
                               # (Klammer-Trick, damit die eigene Shell nicht
                               #  auf das Muster matcht) -> Exit 0
```

Danach verifiziert: `curl -sI --max-time 3 http://localhost:18080/`
schlägt mit Exit 7 fehl (connection refused), `ss -ltnp | grep 18080`
leer (Port nicht lauschend), `pgrep -af "http.server 18080"` Exit 1
(kein Prozess). Das Hintergrund-Skript meldete `Terminated`
(Exit 143 = SIGTERM durch pkill). Es läuft kein Serverprozess mehr;
`dist/` bleibt als gitignoriertes Build-Artefakt liegen.

## Verdict: PASS

| Kriterium | Erwartet | Gemessen | Ergebnis |
|---|---|---|---|
| `GET/HEAD /` | 200 | `HTTP/1.0 200 OK`, `text/html`, 4592 Bytes | PASS |
| `HEAD /lumen_demo_bg.wasm` | 200 + `application/wasm` | `HTTP/1.0 200 OK`, `Content-type: application/wasm`, 83604 Bytes | PASS |
| Body von `/` enthält `id="app"` | vorhanden | Zeile 78: `<div id="app"></div>` | PASS |

`scripts/serve-demo.sh` serviert die Demo end-to-end korrekt auf
Port 18080 (Build → wasm-bindgen → `dist/` → Python-HTTP-Server).
Nicht geprüft: tatsächliches Mounten im Browser (kein Browser-Lauf,
nur `curl`-Serving-Checks).
