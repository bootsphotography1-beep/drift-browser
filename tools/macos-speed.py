"""Compare floe builds on macOS 14+, one after the other in every round, so a busy
Mac slows them all alike. Python has all this needs.

python3 tools/macos-speed.py PART --exe old --exe new [--rounds 3]

Parts: startup, tabs, awake, load, idle. Windows open but do not take the focus.
Each run has a home of its own, and the Keychain of whoever uses this Mac is never
opened (see macos-probe.h).
"""
import argparse
import http.server
import json
import os
import shutil
import statistics
import subprocess
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).parent
STEPS = ("main", "session loaded", "window built", "chrome view created",
         "shell prepared", "chrome ready", "window shown")


class Pages(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        kind, body = "text/html", f"<!doctype html><title>Page {self.path}</title><h1>{self.path}</h1>"
        if self.path.startswith("/asset"):
            kind, body = "text/javascript", "window.seen=(window.seen||0)+1;" + " " * 2000
        elif self.path.startswith("/heavy"):
            body += "".join(f"<script defer src=/asset-{i}.js></script>" for i in range(120))
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body.encode())

    def handle(self):
        try:
            super().handle()
        except ConnectionError:
            pass

    def log_message(self, *_):
        pass


def home(folder, used=False):
    files = folder / "Library/Application Support/floe"
    files.mkdir(parents=True)
    (files / "preferences.json").write_text(
        json.dumps({"onboarded": True, "sidebar_mode": "push", "glass": True}))
    if used:  # sealed by the first start
        entry = lambda value, i: {"value": value, "title": f"Title {i}", "last": i + 1, "visits": 1}
        (files / "history.json").write_text(json.dumps({
            "pages": [entry(f"https://example.test/{i}", i) for i in range(1500)],
            "searches": [entry(f"query {i}", i) for i in range(250)]}))
    return folder


def run(exe, probe, folder, part, port):
    env = dict(os.environ, HOME=str(folder), CFFIXED_USER_HOME=str(folder), DYLD_INSERT_LIBRARIES=str(probe),
               FLOE_SPEED=part, FLOE_PORT=str(port), FLOE_DIAGNOSTICS="1")
    began = time.time() * 1000
    done = subprocess.run([exe], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=150)
    if "done\t0" not in done.stdout:
        raise RuntimeError(f"{exe}: {done.stderr[-1500:]}")
    if part != "startup":
        return [(n, float(v)) for n, v in (line.split("\t") for line in done.stdout.splitlines() if "\t" in line) if n != "done"]
    seen = {}
    for line in done.stderr.splitlines():
        name, _, at = line.partition("\t")
        name = name.replace("floe: ", "", 1)
        if at and name in STEPS:
            seen.setdefault(name, float(at) - began)
    return list(seen.items())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("part", choices=("startup", "tabs", "awake", "load", "idle"))
    parser.add_argument("--exe", action="append", required=True)
    parser.add_argument("--rounds", type=int, default=3)
    args = parser.parse_args()
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    out, base = {}, Path(tempfile.mkdtemp())
    try:
        probe = base / "speed.dylib"
        subprocess.run(["clang", "-dynamiclib", "-fobjc-arc", "-framework", "AppKit", "-framework", "WebKit",
                        "-framework", "Security", "-Wno-trigraphs", str(HERE / "macos-speed.m"), "-o", str(probe)], check=True)
        go = lambda exe, folder: run(exe, probe, folder, args.part, server.server_port)
        used = {}
        if args.part == "startup":
            for n, exe in enumerate(args.exe):
                used[exe] = home(base / f"used-{n}", used=True)
                go(exe, used[exe])
        for i in range(args.rounds):
            for exe in args.exe if i % 2 else args.exe[::-1]:
                kinds = [("", home(base / f"{i}-{args.exe.index(exe)}"))]
                if used:
                    kinds = [("fresh: ", kinds[0][1]), ("used: ", used[exe])]
                for kind, folder in kinds:
                    for name, value in go(exe, folder):
                        out.setdefault((kind + name, exe), []).append(value)
    finally:
        shutil.rmtree(base, ignore_errors=True)
    print(f"{args.part}, {args.rounds} rounds, load average {os.getloadavg()[0]:.1f}")
    print("median [middle half] (n), in ms unless said, for", " | ".join(args.exe))
    for name in dict.fromkeys(name for name, _ in out):
        cells = []
        for exe in args.exe:
            a = out.get((name, exe), [])
            low, _, high = statistics.quantiles(a, method="inclusive") if len(a) > 1 else (a or [0]) * 3
            cells.append(f"{statistics.median(a):8.2f} [{low:.2f}-{high:.2f}] ({len(a)})" if a else "-")
        print(f"{name:40}", " | ".join(cells))


if __name__ == "__main__":
    main()
