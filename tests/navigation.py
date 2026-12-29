"""Windows after cargo build: uv run --with websocket-client --with psutil python tests/navigation.py [--exe path]
macOS: python3 tests/navigation.py

The address must name the page that can be seen. Loads that fail, are canceled,
become a download or go through redirects run in the real app, on loopback only.
The GNU build needs WebView2Loader.dll beside the executable (see README.md).
"""
import argparse
import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from contextlib import ExitStack
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FREE = threading.Event()  # lets go of every page that hangs


class Site(BaseHTTPRequestHandler):
    dead = ""

    def log_message(self, *args):
        pass

    def reply(self, code=200, body="", **headers):
        self.send_response(code)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.end_headers()
        self.wfile.write(body.encode())

    def do_GET(self):
        path = self.path.split("?")[0]
        if path in ("/a", "/b"):
            name = path[1:].upper()
            self.reply(body=f"<title>Page {name}</title><body>PAGE {name}")
        elif path == "/hang":
            FREE.wait(40)
        elif path == "/drop":
            pass
        elif path == "/none":
            self.reply(204)
        elif path == "/file":
            self.reply(body="floe", Content_Disposition="attachment; filename=floe.bin")
        elif path == "/to-dead":
            self.reply(302, Location=self.dead)
        elif path == "/to-hang":
            self.reply(302, Location="/hang")
        elif path == "/to-b":
            self.reply(302, Location="/to-b-again")
        elif path == "/to-b-again":
            self.reply(307, Location="/b")
        elif path == "/part":
            # The rest of a page that is already there never comes.
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", "90000")
            self.end_headers()
            self.wfile.write(b"<title>Page P</title><body>PAGE P" + b" " * 4000)
            self.wfile.flush()
            FREE.wait(40)
        else:
            self.reply(404)


def mac(site, other, dead, root):
    build = subprocess.check_output(["cargo", "test", "--locked", "--test", "mac_pages",
                                     "--no-run", "--message-format=json"], cwd=ROOT)
    exe = next(item["executable"] for item in map(json.loads, build.splitlines())
               if item.get("reason") == "compiler-artifact" and item.get("executable")
               and item["target"]["name"] == "mac_pages")
    env = dict(os.environ, HOME=str(root), CFFIXED_USER_HOME=str(root), FLOE_DOWNLOADS=str(root))
    done = subprocess.run([exe, "--navigation", site, other, dead], env=env, timeout=150)
    raise SystemExit(done.returncode)


def windows(exe, site, other, dead, root):
    import websocket

    sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "tests")]
    from perf import App, wait_for
    from startup import forget_key

    failed = []
    app = App(str(exe), root, f"{site}/a")

    def page():
        """The document that can be seen, as the engine has it."""
        with urllib.request.urlopen(f"http://127.0.0.1:{app.port}/json/list", timeout=2) as f:
            found = [p for p in json.load(f) if p["type"] == "page" and p["title"] != "floe"
                     and not p["url"].startswith(("data:", "http://floe", "https://floe"))]
        for target in found:
            ws = websocket.create_connection(target["webSocketDebuggerUrl"], suppress_origin=True, timeout=5)
            try:
                ws.send(json.dumps({"id": 1, "method": "Runtime.evaluate", "params": {
                    "expression": "JSON.stringify([location.href, document.body?.innerText.slice(0,60) || '', document.visibilityState])",
                    "returnByValue": True}}))
                while (reply := json.loads(ws.recv())).get("id") != 1:
                    pass
                href, text, seen = json.loads(reply["result"]["result"]["value"])
                if seen == "visible" and "floeCurve" not in href:
                    yield href, text, target["webSocketDebuggerUrl"]
            finally:
                ws.close()

    def script(code, method="Runtime.evaluate"):
        ws = websocket.create_connection(next(page())[2], suppress_origin=True, timeout=5)
        ws.send(json.dumps({"id": 1, "method": method, "params": {"expression": code} if code else {}}))
        ws.recv()
        ws.close()

    def go(url):
        app.js(f"send({{go:{json.dumps(url)}}})")

    def shown():
        return app.js("JSON.stringify([active().url, active().title, address.value, !!active().loading])")

    def expect(name, url, title, text, loading=False):
        """What the tab and the bar say, next to what the page is."""
        def right():
            tab, called, bar, busy = json.loads(shown())
            real = next(page(), ("", "", ""))
            bar_ok = bar == url or (loading and bar == "")
            return tab == url and called == title and bar_ok and busy == loading and text in real[1]
        try:
            wait_for(right, 6)
            time.sleep(0.3)
            assert right()
            print(f"PASS {name}")
        except (TimeoutError, AssertionError):
            failed.append(name)
            print(f"FAIL {name}: tab, title, bar, loading {shown()} page {[p[:2] for p in page()]}")

    def back_to_a():
        go(f"{site}/a")
        app.check("active().title==='Page A' && !active().loading")

    a = (f"{site}/a", "Page A", "PAGE A")
    try:
        app.attach()
        app.check("active().title==='Page A' && !active().loading")
        # No answer yet: the old page is still there, so its address is too.
        go(f"{other}/hang")
        time.sleep(1)
        expect("while the next page has not answered", *a, loading=True)
        script("", "Page.stopLoading")
        expect("a load that is called off", *a)
        go(f"{other}/to-hang")
        time.sleep(1)
        expect("while a redirect has not answered", *a, loading=True)
        go(f"{other}/b")
        expect("a load replaced by another", f"{other}/b", "Page B", "PAGE B")
        back_to_a()
        for name, path in (("no content", "/none"), ("a download", "/file")):
            go(f"{other}{path}")
            time.sleep(1.2)
            expect(name, *a)
        # The page sends itself away and changes its own address meanwhile.
        script(f"location.href='{other}/hang'; setTimeout(()=>history.pushState(0,'','/a?own'),200)")
        time.sleep(1)
        tab = json.loads(shown())[0]
        print("PASS" if (ok := tab.startswith(f"{site}/a")) else "FAIL", "a page that leaves and stays:", tab)
        if not ok:
            failed.append("a page that leaves and stays")
        script("", "Page.stopLoading")
        go(f"{other}/to-b")
        expect("redirects that arrive", f"{other}/b", "Page B", "PAGE B")
        # WebView2 has an error page of its own. The old page is gone then.
        for name, url, end in (("a refused connection", dead, dead), ("a dropped connection", f"{other}/drop", f"{other}/drop"),
                               ("a redirect to a refused connection", f"{other}/to-dead", dead)):
            back_to_a()
            go(url)
            time.sleep(1.5)
            wait_for(lambda: not json.loads(shown())[3], 15)
            tab, called, bar, _ = json.loads(shown())
            seen = next(page(), ("", "", ""))
            old = "PAGE A" in seen[1]
            fine = tab == bar == (f"{site}/a" if old else end) and (called == "Page A") == old
            print("PASS" if fine else "FAIL", name + ":", tab, called, seen[:2])
            if not fine:
                failed.append(name)
        assert not app.errors, app.errors[:1]
    finally:
        FREE.set()
        app.proc.kill()
        app.proc.wait()
        forget_key(root)
    if failed:
        raise SystemExit(f"{len(failed)} failed: {', '.join(failed)}")
    print("PASS WebView2 address follows the page that is shown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", default=Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "debug/floe.exe")
    exe = Path(parser.parse_args().exe).resolve()
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        Site.dead = f"http://localhost:{probe.getsockname()[1]}/gone"
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder, ExitStack() as stack:
        servers = [stack.enter_context(ThreadingHTTPServer(("127.0.0.1", 0), Site)) for _ in range(2)]
        for server in servers:
            server.daemon_threads = True
            threading.Thread(target=server.serve_forever, daemon=True).start()
            stack.callback(server.shutdown)
        stack.callback(FREE.set)
        site, other = (f"http://{host}:{s.server_port}" for host, s in zip(("127.0.0.1", "localhost"), servers))
        if sys.platform == "darwin":
            mac(site, other, Site.dead, Path(folder))
        else:
            windows(exe, site, other, Site.dead, Path(folder))
