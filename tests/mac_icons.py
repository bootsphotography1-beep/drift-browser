"""macOS: python3 tests/mac_icons.py

Site icons in the real shell, off screen and in a disposable home. The sites are
on this computer. They also check that a request for an icon carries nothing that
says who asks, or from which page.
"""
import json
import os
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PICTURES = {f"/{name}.png": (ROOT / f"assets/sites/{name}.png").read_bytes() for name in ("google", "wikipedia", "youtube")}
DOT = b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="8" fill="#e33"/></svg>'
LINKS = {"/svg": "<link rel=icon type=image/svg+xml href=/dot.svg>", "/broken": "<link rel=icon href=/broken.png>"}
LATE = """<script>setTimeout(() => {
  const l = document.createElement("link"); l.rel = "icon"; l.href = "/wikipedia.png"; document.head.append(l);
  let i = 0; const t = setInterval(() => { location.hash = `inbox/${++i}`; if (i === 7) clearInterval(t) }, 120);
}, 700)</script>"""


def serve(way):
    class Site(BaseHTTPRequestHandler):
        def do_GET(self):
            path = self.path.split("?")[0]
            icon = path == "/favicon.ico" or path in PICTURES or path.endswith((".svg", ".png"))
            if icon:
                server.icons.append((self.path, {k.lower(): v for k, v in self.headers.items()}))
            if way == "slow" and icon:
                time.sleep(0.4)
            if server.broken and icon:
                return self.say(503, b"")
            if path == "/favicon.ico" and way == "sent on":
                return self.say(302, b"", Location="/youtube.png")
            if path in PICTURES:
                return self.say(200, PICTURES[path], "image/png")
            if path == "/dot.svg":
                return self.say(200, DOT, "text/plain")  # many servers say so
            if icon:
                return self.say(404, b"<html>not here", "text/html")
            server.broken = path == "/broken"
            body = f"<!doctype html><head><title>{path}</title>{LINKS.get(path, '')}</head><body>{LATE if path == '/late' else ''}"
            self.say(200, body.encode(), "text/html", **{"Set-Cookie": "who=secret; Path=/"})

        def say(self, status, body, kind="text/plain", **more):
            self.send_response(status)
            for name, value in ({"Content-Type": kind, "Content-Length": len(body)} | more).items():
                self.send_header(name, str(value))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Site)
    server.icons, server.broken = [], False
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


if __name__ == "__main__":
    build = subprocess.check_output(["cargo", "test", "--locked", "--test", "mac_pages",
                                     "--no-run", "--message-format=json"], cwd=ROOT)
    exe = next(item["executable"] for item in map(json.loads, build.splitlines())
               if item.get("reason") == "compiler-artifact" and item.get("executable")
               and item["target"]["name"] == "mac_pages")
    sites = [serve(way) for way in ("sent on", "bare", "slow")]
    with tempfile.TemporaryDirectory() as home:
        env = dict(os.environ, HOME=home, CFFIXED_USER_HOME=home, FLOE_DOWNLOADS=home)
        done = subprocess.run([exe, "--site-icons"] + [f"http://127.0.0.1:{s.server_port}" for s in sites], env=env, timeout=170)
    assert done.returncode == 0, "an icon is missing"
    asked = [request for site in sites for request in site.icons]
    assert asked
    for path, headers in asked:
        assert not {"cookie", "referer", "authorization"} & set(headers), (path, headers)
        assert "secret" not in str(headers)
    print(f"PASS {len(asked)} requests for icons, none with a cookie or a referrer")
