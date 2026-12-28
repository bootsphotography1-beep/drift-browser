"""Windows: uv run --with psutil --with websocket-client python tools/search_speed.py 12 [baseline.exe] [--resident]

Writes JSONL to stdout and matched median / nearest-rank p95 to stderr.
Each release needs its matching WebView2Loader.dll alongside the executable.
Use --resident for a separate RAM pass. Walking working sets can disturb timings.
"""

import argparse
import http.server
import itertools
import json
import math
import os
import socket
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from pathlib import Path

import psutil
import websocket

CHROME = Path(os.environ["ProgramFiles"]) / "Google/Chrome/Application/chrome.exe"
FLOE = Path("target/release/floe.exe").resolve()
QUERIES = [
    "drift ice season",
    "lunar eclipse",
    "redwood national park",
    "how rainbows form",
    "pacific ocean depth",
    "rust programming language",
]
FORM = b"""<!doctype html><title>Search test</title>
<form action="https://www.bing.com/search"><input name=q autofocus></form>
<script>
const field = document.querySelector('input');
field.focus();
function ready() {
  if (document.activeElement === field && field.offsetWidth && !document.hidden)
    window.readyAt = performance.timeOrigin + performance.now();
  else requestAnimationFrame(ready);
}
requestAnimationFrame(ready);
</script>"""
# Label new headings before layout. Element Timing reports painted text, unlike FCP.
OBSERVE = """
window.resultPaint = null;
new PerformanceObserver(list => {
  for (const e of list.getEntries())
    if (e.identifier === 'result' && e.renderTime && e.intersectionRect.height)
      window.resultPaint ??= e.renderTime;
}).observe({type:'element', buffered:true});
new MutationObserver(records => {
  for (const r of records) for (const node of r.addedNodes) {
    if (node.nodeType !== 1) continue;
    const mark = h => { if (h.closest('#b_results .b_algo')) h.setAttribute('elementtiming','result'); };
    if (node.matches('h2, h2 a')) mark(node);
    node.querySelectorAll('h2, h2 a').forEach(mark);
  }
}).observe(document,{childList:true,subtree:true});
"""
READ = """
(() => {
 const n = performance.getEntriesByType('navigation')[0];
 if (!n?.loadEventEnd || location.protocol !== 'https:') return;
 return {path:location.origin+location.pathname, query:new URL(location).searchParams.get('q'),
   headings:[...document.querySelectorAll('#b_results .b_algo h2 a')].filter(h=>h.offsetWidth).length,
   origin:performance.timeOrigin, dcl:n.domContentLoadedEventEnd, load:n.loadEventEnd,
   ttfb:n.responseStart, dns:n.domainLookupEnd-n.domainLookupStart,
   connect:n.connectEnd-n.connectStart, paint:window.resultPaint,
   height:innerHeight, width:innerWidth,
   top:document.querySelector('#b_results .b_algo h2 a')?.getBoundingClientRect().top,
   fcp:performance.getEntriesByName('first-contentful-paint')[0]?.startTime};
})()
"""


class Form(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(FORM)

    def log_message(self, *args):
        pass


def wait(fn, seconds=30):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        try:
            value = fn()
            if value:
                return value
        except OSError:
            pass
        time.sleep(0.025)
    raise TimeoutError("target or measurement unavailable")


class Page:
    def __init__(self, port, url):
        def find():
            with urllib.request.urlopen(
                f"http://127.0.0.1:{port}/json/list", timeout=1
            ) as f:
                return next(
                    (
                        p["webSocketDebuggerUrl"]
                        for p in json.load(f)
                        if p["type"] == "page" and p["url"].startswith(url)
                    ),
                    None,
                )

        self.ws = websocket.create_connection(
            wait(find), suppress_origin=True, timeout=10
        )
        self.seq = 0

    def call(self, method, **params):
        self.seq += 1
        self.ws.send(json.dumps({"id": self.seq, "method": method, "params": params}))
        while True:
            msg = json.loads(self.ws.recv())
            if msg.get("id") == self.seq:
                if "error" in msg:
                    raise RuntimeError(msg["error"])
                return msg["result"]

    def js(self, expression):
        return self.call("Runtime.evaluate", expression=expression, returnByValue=True)[
            "result"
        ].get("value")


def memory(host, resident):
    total = 0
    for p in [host, *host.children(recursive=True)]:
        try:
            total += p.memory_full_info().uss if resident else p.memory_info().private
        except psutil.NoSuchProcess:
            pass
    return round(total / 2**20, 2)


def trial(row, url, root, exe, resident):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        debug = f"--remote-debugging-port={sock.getsockname()[1]}"
        port = sock.getsockname()[1]
    env = os.environ.copy()
    if row["app"] != "chrome":
        (root / "floe").mkdir()
        (root / "floe/preferences.json").write_text('{"onboarded":true}')
        env.pop("WEBVIEW2_USER_DATA_FOLDER", None)
        env.update(LOCALAPPDATA=str(root), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=debug)
        cmd = [exe, url]
    else:
        cmd = [
            CHROME,
            debug,
            f"--user-data-dir={root}",
            "--no-first-run",
            "--no-default-browser-check",
            "--window-size=1220,800",
            url,
        ]
    start = time.time_ns() / 1e6
    proc = subprocess.Popen(cmd, env=env)
    host = psutil.Process(proc.pid)
    try:
        page = Page(port, url)
        row["ready"] = wait(lambda: page.js("window.readyAt")) - start
        row["navigation"] = page.js("performance.timeOrigin") - start
        page.call("Page.enable")
        page.call(
            "Emulation.setDeviceMetricsOverride",
            width=1200,
            height=1200,
            deviceScaleFactor=1,
            mobile=False,
        )
        page.call("Page.addScriptToEvaluateOnNewDocument", source=OBSERVE)
        row["ua"] = page.js("navigator.userAgent")
        page.call("Input.insertText", text=row["q"])
        if page.js("field.value") != row["q"]:
            raise ValueError("typing failed")
        time.sleep(2)
        row["idle"] = memory(host, resident)
        submit = page.js(
            "(()=>{const t=performance.timeOrigin+performance.now();"
            "field.form.requestSubmit();return t})()"
        )
        data = wait(lambda: page.js(READ), 25)
        time.sleep(1)
        data = page.js(READ) or data
        active = memory(host, resident)
        # The load event can precede presentation. Keep the RAM sample fixed.
        deadline = time.monotonic() + 5
        while (
            data["headings"] >= 2
            and not data.get("paint")
            and time.monotonic() < deadline
        ):
            time.sleep(0.1)
            data = page.js(READ) or data
        if data["path"] != "https://www.bing.com/search":
            data.pop("query", None)
        row["response"] = data
        if (
            data["path"] != "https://www.bing.com/search"
            or data["query"] != row["q"]
            or data["headings"] < 2
        ):
            raise ValueError("unverified results")
        row["active"] = active
        row["dispatch"] = data["origin"] - submit
        for key in ("paint", "fcp", "dcl", "load", "ttfb"):
            if data.get(key):
                row[key] = row["dispatch"] + data[key]
        page.ws.close()
    finally:
        children = host.children(recursive=True) if host.is_running() else []
        for p in [host, *children]:
            try:
                p.kill()
            except psutil.NoSuchProcess:
                pass
        psutil.wait_procs([host, *children], timeout=3)


def summary(rows, apps):
    size = len(apps)
    for key in (
        "ready",
        "navigation",
        "paint",
        "fcp",
        "dcl",
        "load",
        "idle",
        "active",
        "dispatch",
        "ttfb",
    ):
        groups = [rows[i : i + size] for i in range(0, len(rows), size)]
        groups = [g for g in groups if len(g) == size and all(key in r for r in g)]
        for app in apps:
            xs = sorted(r[key] for g in groups for r in g if r["app"] == app)
            if xs:
                print(
                    key,
                    app,
                    len(xs),
                    round(statistics.median(xs), 2),
                    round(xs[math.ceil(0.95 * len(xs)) - 1], 2),
                    file=sys.stderr,
                )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rounds", type=int)
    parser.add_argument("baseline", nargs="?", type=Path)
    parser.add_argument("--resident", action="store_true")
    args = parser.parse_args()
    rows = []
    apps = {"floe": FLOE, "chrome": CHROME}
    if args.baseline:
        apps["baseline"] = args.baseline.resolve(strict=True)
    orders = list(itertools.permutations(apps))
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Form) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        url = f"http://127.0.0.1:{server.server_port}/"
        for i in range(args.rounds):
            order = orders[i % len(orders)]
            if (i // len(orders)) % 2 and len(apps) == 3:
                order = order[::-1]
            for app in order:
                row = {
                    "pair": i,
                    "app": app,
                    "q": QUERIES[i % len(QUERIES)],
                    "memory": "uss" if args.resident else "private",
                }
                with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
                    try:
                        trial(row, url, Path(folder), apps[app], args.resident)
                    except (
                        OSError,
                        RuntimeError,
                        ValueError,
                        psutil.Error,
                        websocket.WebSocketException,
                    ) as exc:
                        row["error"] = str(exc)
                rows.append(row)
                print(json.dumps(row), flush=True)
        server.shutdown()
    summary(rows, apps)
