#!/usr/bin/env python3
"""Lumivy WASM dev server with auto-rebuild, optional wasm-opt, and live reload."""

from __future__ import annotations

import argparse
import http.server
import json
import mimetypes
import os
import posixpath
import shutil
import socketserver
import subprocess
import sys
import threading
import time
from pathlib import Path

LIVE_RELOAD_SNIPPET = """
<script>
(function(){
  var ver = null;
  setInterval(function(){
    fetch('/__lumivy_version', {cache:'no-store'})
      .then(function(r){ return r.text(); })
      .then(function(v){
        if (ver === null) { ver = v; }
        else if (v !== ver) { location.reload(); }
      })
      .catch(function(){});
  }, 700);
})();
</script>
"""


def parse_args() -> argparse.Namespace:
    p = argparse.ArgumentParser(description="Lumivy WASM auto-rebuild dev server")
    p.add_argument(
        "--example",
        default="todo-app",
        help="Example directory under examples/ (default: todo-app)",
    )
    p.add_argument("--port", type=int, default=8080, help="HTTP port (default: 8080)")
    p.add_argument(
        "--release",
        action="store_true",
        help="Build in --release mode and run wasm-opt -Oz if available",
    )
    return p.parse_args()


def read_cargo_meta(manifest: Path) -> tuple[Path, str]:
    out = subprocess.check_output(
        ["cargo", "metadata", "--manifest-path", str(manifest), "--no-deps", "--format-version", "1"],
        encoding="utf-8",
    )
    data = json.loads(out)
    target_dir = Path(data["target_directory"])
    for package in data["packages"]:
        if Path(package["manifest_path"]).resolve() == manifest.resolve():
            for target in package["targets"]:
                if "cdylib" in target["crate_types"]:
                    return target_dir, target["name"]
    raise ValueError(f"{manifest} needs a [lib] target with crate-type cdylib")


def scan_mtimes(roots: list[Path]) -> dict[str, float]:
    exts = {".rs", ".toml", ".html", ".css"}
    mtimes: dict[str, float] = {}
    for root in roots:
        if not root.exists():
            continue
        for dirpath, dirnames, filenames in os.walk(root):
            dirnames[:] = [d for d in dirnames if d not in ("target", ".git", "node_modules")]
            for fn in filenames:
                p = Path(dirpath) / fn
                if p.suffix in exts:
                    try:
                        mtimes[str(p)] = p.stat().st_mtime
                    except OSError:
                        pass
    return mtimes


def build_once(
    repo_root: Path,
    manifest: Path,
    example_dir: Path,
    target_dir: Path,
    pkg_name: str,
    dist_dir: Path,
    release: bool,
) -> bool:
    profile = "release" if release else "debug"
    cmd = [
        "cargo",
        "build",
        "--lib",
        "--manifest-path",
        str(manifest),
        "--target",
        "wasm32-unknown-unknown",
    ]
    if release:
        cmd.append("--release")

    print(f"[lumivy-dev] building {manifest} ({profile})...", flush=True)
    res = subprocess.run(cmd, cwd=repo_root)
    if res.returncode != 0:
        print("[lumivy-dev] build failed; waiting for changes.", flush=True)
        return False

    wasm_in = target_dir / "wasm32-unknown-unknown" / profile / f"{pkg_name}.wasm"
    if not wasm_in.exists():
        print(f"[lumivy-dev] missing wasm artifact: {wasm_in}", flush=True)
        return False

    dist_dir.mkdir(parents=True, exist_ok=True)
    wb = shutil.which("wasm-bindgen")
    if not wb:
        print("[lumivy-dev] wasm-bindgen not found in PATH.", flush=True)
        return False

    res_wb = subprocess.run(
        [
            wb,
            "--target",
            "web",
            "--no-typescript",
            *(["--remove-name-section", "--remove-producers-section"] if release else []),
            "--out-dir",
            str(dist_dir),
            str(wasm_in),
        ],
        cwd=repo_root,
    )
    if res_wb.returncode != 0:
        print("[lumivy-dev] wasm-bindgen failed.", flush=True)
        return False

    bg_wasm = dist_dir / f"{pkg_name}_bg.wasm"
    if release and bg_wasm.exists():
        wasm_opt = shutil.which("wasm-opt")
        if wasm_opt:
            before = bg_wasm.stat().st_size
            opt_res = subprocess.run([wasm_opt, "-Oz", str(bg_wasm), "-o", str(bg_wasm)])
            if opt_res.returncode == 0:
                after = bg_wasm.stat().st_size
                print(f"[lumivy-dev] wasm-opt -Oz: {before} -> {after} bytes", flush=True)

    index_src = example_dir / "index.html"
    if index_src.exists():
        html = index_src.read_text(encoding="utf-8")
        if "</body>" in html:
            html = html.replace("</body>", f"{LIVE_RELOAD_SNIPPET}</body>", 1)
        else:
            html += LIVE_RELOAD_SNIPPET
        (dist_dir / "index.html").write_text(html, encoding="utf-8")

    print(f"[lumivy-dev] ready -> {dist_dir}", flush=True)
    return True


def make_handler(dist_dir: Path, get_version):
    mimetypes.add_type("application/wasm", ".wasm")
    mimetypes.add_type("application/javascript", ".js")

    class LumivyHandler(http.server.SimpleHTTPRequestHandler):
        def __init__(self, *args, **kwargs):
            super().__init__(*args, directory=str(dist_dir), **kwargs)

        def do_GET(self):
            clean = self.path.split("?", 1)[0]
            if clean == "/__lumivy_version":
                body = str(get_version()).encode("ascii")
                self.send_response(200)
                self.send_header("Content-Type", "text/plain; charset=ascii")
                self.send_header("Cache-Control", "no-store")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                return

            rel = posixpath.normpath(clean).lstrip("/")
            fs_target = dist_dir / rel
            if clean != "/" and not fs_target.exists() and "." not in Path(clean).name:
                self.path = "/index.html"
            super().do_GET()

        def log_message(self, fmt, *args):
            pass

    return LumivyHandler


def main() -> int:
    args = parse_args()
    repo_root = Path(__file__).resolve().parent.parent
    example_dir = repo_root / "examples" / args.example
    manifest = example_dir / "Cargo.toml"
    if not manifest.exists():
        print(f"Example not found: {manifest}", file=sys.stderr)
        return 1

    target_dir, pkg_name = read_cargo_meta(manifest)
    dist_dir = repo_root / "target" / f"dist-{args.example}"

    version_lock = threading.Lock()
    version = [1]

    def get_version() -> int:
        with version_lock:
            return version[0]

    def bump_version() -> None:
        with version_lock:
            version[0] += 1

    build_once(repo_root, manifest, example_dir, target_dir, pkg_name, dist_dir, args.release)

    watch_roots = [repo_root / "crates", example_dir]
    stop_event = threading.Event()

    def watcher_loop() -> None:
        prev = scan_mtimes(watch_roots)
        while not stop_event.wait(0.6):
            cur = scan_mtimes(watch_roots)
            if cur != prev:
                prev = cur
                if build_once(
                    repo_root,
                    manifest,
                    example_dir,
                    target_dir,
                    pkg_name,
                    dist_dir,
                    args.release,
                ):
                    bump_version()

    t = threading.Thread(target=watcher_loop, daemon=True)
    t.start()

    class ReusableTCP(socketserver.ThreadingMixIn, socketserver.TCPServer):
        allow_reuse_address = True

    handler = make_handler(dist_dir, get_version)
    with ReusableTCP(("127.0.0.1", args.port), handler) as httpd:
        print(f"[lumivy-dev] serving http://127.0.0.1:{httpd.server_port} (example: {args.example})", flush=True)
        try:
            httpd.serve_forever()
        except KeyboardInterrupt:
            stop_event.set()
            print("\n[lumivy-dev] stopped.", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
