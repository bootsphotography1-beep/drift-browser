"""Windows after cargo build: uv run --with websocket-client --with psutil python tests/password_redirect.py
macOS: python3 tests/password_redirect.py

Exercise the real page, Rust handler and floating chrome. Mac uses a mock
keyring. On Windows only the throwaway profile key needs removal.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import uuid
from contextlib import ExitStack
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if sys.platform == "win32":
    sys.path.insert(0, str(ROOT / "tools"))
    from perf import App, Beside, Hand, floating, wait_for


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, body="", location=None):
        self.send_response(303 if location else 200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        if location:
            self.send_header("Location", location)
        self.end_headers()
        self.wfile.write(body.encode())

    def do_GET(self):
        if self.path == "/login":
            self.reply("""<title>Login</title><form method=post action=/submit>
                <input autocomplete=username value=alice>
                <input type=password name=p><button>Log in</button></form>""")
        elif self.path == "/mfa":
            self.reply(location=callback + "/done?code=fixture-callback")
        elif self.path.startswith("/done"):
            self.reply("<title>Complete</title><input autofocus type=password>")
        else:
            self.send_error(404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path == "/submit" and body in (b"p=fixture-password", b"p=fixture-updated"):
            self.reply(location=provider + "/mfa")
        else:
            self.send_error(400)


def cleanup_key(root):
    marker = root / "floe/profile.key-id"
    if marker.exists():
        account = uuid.UUID(bytes=marker.read_bytes()[:16])
        subprocess.run(["cmdkey", f"/delete:{account}.org.floe.browser.local-profile.v1"],
                       stdout=subprocess.DEVNULL, check=True)


def login(app, site):
    url = site + "/login"
    app.js("send({go:" + json.dumps(url) + "})")
    app.check("active().title==='Login' && !active().loading")
    view = Beside(app, lambda p: p["url"] == url)
    with view as page:
        page.js("document.querySelector('[type=password]').focus()")
        page.rpc("Input.insertText", text="fixture-password")
        Hand(page).click("document.querySelector('button')")
    view.close()
    app.check("active().title==='Complete' && !active().loading")


def windows(root):
    build = ROOT / "target/debug"
    exe = shutil.copy(build / "floe.exe", root)
    shutil.copy(next(build.glob("build/webview2-com-sys*/**/out/x64/WebView2Loader.dll")), root)
    app = App(exe, root, None)
    try:
        app.attach()
        palette = floating(app)
        login(app, source)
        with palette:
            app.check("!!document.querySelector('.login-offer') && !document.hidden")
            app.check("!document.querySelector('.login-offer').getAnimations().length")
            assert app.js("document.querySelector('#login-title').innerText") == "Save password?"
            assert app.js("document.querySelector('.login-offer bdi').textContent") == source
            assert app.js("document.querySelector('.login-fields input').value") == "alice"
            assert app.js("!JSON.stringify(state.login).includes('fixture-password')")
            Hand(app).click("document.querySelector('.login-offer footer button')")
        # Never must have been applied to the submitting site. The hidden
        # palette keeps its old DOM, so check for a fresh offer by its token.
        with palette:
            token = app.js("state.login.token")
        wait_for(lambda: any((root / "floe").glob("*.logins")))
        login(app, source)
        with palette:
            assert app.js("state.login?.token") == token
        login(app, callback)
        with palette:
            app.check("state.login?.token !== " + json.dumps(token))
            assert app.js("document.querySelector('.login-offer bdi').textContent") == callback
        palette.close()
        app.close()
        assert not any("fixture-password" in s or "fixture-callback" in s for s in app.lines)
    finally:
        app.cleanup()
        cleanup_key(root)
    print("PASS WebView2 login, two redirects, save prompt origin, Never and diagnostics")


def mac(root):
    build = subprocess.check_output(["cargo", "test", "--locked", "--test", "mac_pages",
                                     "--no-run", "--message-format=json"], cwd=ROOT)
    exe = next(m["executable"] for m in map(json.loads, build.splitlines()) if m.get("executable")
               and m["target"]["name"] == "mac_pages")
    (root / "profile").mkdir()
    (root / "redirect-test").touch()
    env = dict(os.environ, HOME=str(root), CFFIXED_USER_HOME=str(root),
               FLOE_TEST_PROFILE_DIR=str(root / "profile"), FLOE_DIAGNOSTICS="1")
    result = subprocess.run([exe, "--login-redirect", source, callback], env=env,
                            capture_output=True, timeout=35)
    logs = result.stdout + result.stderr
    assert all(value not in logs for value in (b"fixture-password", b"fixture-updated", b"fixture-callback"))
    assert result.returncode == 0 and b"PASS WKWebView" in logs, logs[-1800:]
    print(result.stdout.decode().strip())


if __name__ == "__main__":
    assert sys.platform in ("win32", "darwin")
    for name in list(os.environ):
        if name.startswith("WEBVIEW2_"):
            del os.environ[name]
    with tempfile.TemporaryDirectory() as folder, ExitStack() as stack:
        servers = [stack.enter_context(ThreadingHTTPServer(("127.0.0.1", 0), Handler))
                   for _ in range(3)]
        for server in servers:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            stack.callback(server.shutdown)
        source = f"http://127.0.0.1:{servers[0].server_port}"
        provider = f"http://localhost:{servers[1].server_port}"
        callback = f"http://localhost:{servers[2].server_port}"
        (mac if sys.platform == "darwin" else windows)(Path(folder))
