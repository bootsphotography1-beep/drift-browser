"""Sign-ins that ask for the name first and for the password later.

Windows after cargo build: uv run --with websocket-client --with psutil python tests/sign_in_steps.py
macOS: python3 tests/sign_in_steps.py

Loopback HTTP may host test pages, but it may never offer or fill logins.
The HTTPS form and encrypted bridge tests are in password_forms and vault_wire.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
from contextlib import ExitStack
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

from password_redirect import ROOT, cleanup_key

PAGES = ROOT / "tests/fixtures/sign-in"
NAME, OTHER, SECRET = "fixture-ada@yahoo.test", "fixture-bob@yahoo.test", "fixture-secret"
AWAY = f'<input type="text" name="username" value="{NAME}" class="away" tabindex="-1" aria-hidden="true" readonly>'
KEEPS = {"field": ("<strong>Hello</strong>", AWAY), "text": (f"<strong>{NAME}</strong>", ""),
         "nothing": ("<strong>f•••@yahoo.test</strong>", "")}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, body="", location=None):
        self.send_response(303 if location else 200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        if location:
            self.send_header("Location", location)
        self.end_headers()
        self.wfile.write(body.encode())

    def do_GET(self):
        url = urlparse(self.path)
        keeps = parse_qs(url.query).get("keeps", ["nothing"])[0]
        if url.path == "/yahoo":
            self.reply((PAGES / "yahoo-name.html").read_text("utf8").replace("{keeps}", keeps))
        elif url.path == "/yahoo/password":
            shown, account = KEEPS[keeps]
            self.reply((PAGES / "yahoo-password.html").read_text("utf8")
                       .replace("{shown}", shown).replace("{account}", account))
        elif url.path == "/google":
            self.reply((PAGES / "google.html").read_text("utf8"))
        elif url.path in ("/done", "/elsewhere"):
            self.reply(f"<title>{'Complete' if url.path == '/done' else 'Elsewhere'}</title>")
        else:
            self.send_error(404)

    def do_POST(self):
        form = parse_qs(self.rfile.read(int(self.headers["Content-Length"])).decode())
        if self.path == "/yahoo/next":
            self.reply(location="/yahoo/password?keeps=" + form["keeps"][0])
        else:
            self.reply(location="/done")


class Windows:
    def __init__(self, root):
        from perf import App, Beside, Hand, floating, wait_for
        self.Beside, self.Hand, self.wait_for = Beside, Hand, wait_for
        self.results = []
        build = ROOT / "target/debug"
        exe = shutil.copy(os.environ.get("FLOE_TEST_EXE", build / "floe.exe"), root / "floe.exe")
        shutil.copy(next(build.glob("build/webview2-com-sys*/**/out/x64/WebView2Loader.dll")), root)
        self.app = App(exe, root, None)
        self.app.attach()
        self.palette = floating(self.app)
        self.go("/elsewhere", "Elsewhere")

    def say(self, name, got, want):
        self.results.append(got == want)
        print("PASS" if got == want else "FAIL", name, "" if got == want else f"-> {got!r}, not {want!r}", flush=True)

    def go(self, path, title, at=None):
        url = json.dumps((at or source) + path)
        self.app.js("send({go:" + url + "})")
        try:
            self.app.check(f"active().url==={url} && active().title==={json.dumps(title)} && !active().loading")
        except TimeoutError as error:
            raise TimeoutError(self.app.js("JSON.stringify([state.active,state.tabs])")) from error

    def page(self, at=None):
        view = self.Beside(self.app, lambda p: p["url"].startswith(at or source))
        with view as page:
            page.rpc("Emulation.setFocusEmulationEnabled", enabled=True)
            # Chromium drops clicks on a page that has not been drawn yet.
            page.js("new Promise(r=>{requestAnimationFrame(()=>requestAnimationFrame(r));setTimeout(r,800)})")
        return view

    def type(self, selector, text):
        view = self.page()
        with view as page:
            page.js(f"document.querySelector({json.dumps(selector)}).focus()")
            page.rpc("Input.insertText", text=text)
        view.close()

    def press(self, title, selector="#login-signin, #next"):
        view = self.page()
        with view as page:
            self.Hand(page).click(f"document.querySelector({json.dumps(selector)})")
        view.close()
        self.app.check(f"active().title==={json.dumps(title)} && !active().loading")

    def name_step(self, path, name=NAME):
        self.go(path, "Name")
        self.type("[autocomplete^=username]", name)
        self.press("Password")

    def password_step(self, name):
        self.type("[type=password]", SECRET)
        self.press("Complete")
        with self.palette:
            self.say(name, self.app.js("!!(typeof state === 'object' && (state?.login || state?.vault))"), False)

    def run(self):
        for path in ("yahoo", "google"):
            for keeps in ("field", "nothing"):
                self.name_step(f"/{path}?keeps={keeps}")
                if keeps == "nothing":
                    view = self.page()
                    with view as page:
                        seen = page.js("JSON.stringify([document.documentElement.outerHTML,document.cookie,{...localStorage},{...sessionStorage},Object.keys(window)])")
                    view.close()
                    self.say(f"{path}: the next step cannot read the name that floe remembers", NAME in seen, False)
                self.password_step(f"{path} HTTP {keeps} cannot offer a login")
        self.go("/elsewhere", "Elsewhere", other)
        self.go("/yahoo/password?keeps=text", "Password")
        self.password_step("HTTP after a site change")

    def finish(self):
        self.palette.close()
        self.app.close()
        logs = "\n".join(self.app.lines)
        self.say("no name or password in the diagnostics", any(s in logs for s in (NAME, OTHER, SECRET, "fixture-typo")), False)


def windows(root):
    tour = None
    try:
        tour = Windows(root)
        tour.run()
        tour.finish()
    finally:
        if tour:
            tour.app.cleanup()
        cleanup_key(root)
        assert not list((root / "floe").glob("vault-*.bin"))
    print(f"{sum(tour.results)} passed, {tour.results.count(False)} failed")
    return all(tour.results)


def mac(root):
    build = subprocess.check_output(["cargo", "test", "--locked", "--test", "mac_pages",
                                     "--no-run", "--message-format=json"], cwd=ROOT)
    exe = next(m["executable"] for m in map(json.loads, build.splitlines()) if m.get("executable")
               and m["target"]["name"] == "mac_pages")
    (root / "profile").mkdir()
    env = dict(os.environ, HOME=str(root), CFFIXED_USER_HOME=str(root),
               FLOE_TEST_PROFILE_DIR=str(root / "profile"), FLOE_DIAGNOSTICS="1")
    result = subprocess.run([exe, "--sign-in-steps", source, other], env=env, capture_output=True, timeout=120)
    print(result.stdout.decode().strip())
    assert not any(s.encode() in result.stderr for s in (NAME, OTHER, SECRET, "fixture-typo"))
    if result.returncode:
        print(result.stderr.decode()[-1500:])
    return result.returncode == 0


if __name__ == "__main__":
    assert sys.platform in ("win32", "darwin")
    if sys.platform == "win32":
        sys.path.insert(0, str(ROOT / "tools"))
    for name in list(os.environ):
        if name.startswith("WEBVIEW2_"):
            del os.environ[name]
    with tempfile.TemporaryDirectory() as folder, ExitStack() as stack:
        servers = [stack.enter_context(ThreadingHTTPServer(("127.0.0.1", 0), Handler)) for _ in range(2)]
        for server in servers:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            stack.callback(server.shutdown)
        source = f"http://127.0.0.1:{servers[0].server_port}"
        other = f"http://localhost:{servers[1].server_port}"
        ok = (mac if sys.platform == "darwin" else windows)(Path(folder))
    sys.exit(not ok)
