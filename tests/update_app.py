"""One installed floe becomes the next one, in the real Windows app.

Build floe twice, with the two versions in Cargo.toml and assets/floe.rc, then run
uv run --with websocket-client --with psutil --with cryptography python tests/update_app.py
    --old <floe 0.1.1.exe> --new <floe 0.2.0.exe> --loader <WebView2Loader.dll> [--stills folder] [name ...]

Both have to be debug builds: only those take a server on this machine for GitHub. The
installers come from packaging/windows/floe.iss, with an id of their own for every run
and without shortcuts. Nothing touches an installed floe or its profile.
"""
import argparse
import base64
import hashlib
import http.server
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import traceback
import uuid
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import psutil
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

ROOT = Path(__file__).parent.parent
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "tests")]
from perf import App, wait_for
from startup import forget_key

RELEASES = "/bootsphotography1-beep/drift-browser/releases/"
ISCC = Path(os.environ["LOCALAPPDATA"]) / "Programs/Inno Setup 6/ISCC.exe"
GO = "document.querySelector('#update .does button')"


class Signer:
    """minisign, written down once more, so floe is not only held against itself."""

    def __init__(self):
        self.key, self.id = Ed25519PrivateKey.generate(), os.urandom(8)
        raw = self.key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)
        self.public = base64.b64encode(b"Ed" + self.id + raw).decode()

    def sign(self, data):
        own = self.key.sign(hashlib.blake2b(data).digest())
        about = b"floe test"
        lines = ["untrusted comment: test", base64.b64encode(b"ED" + self.id + own).decode(),
                 "trusted comment: " + about.decode(), base64.b64encode(self.key.sign(own + about)).decode()]
        return ("\n".join(lines) + "\n").encode()


class GitHub:
    """Serves one release. `slow` is how long the setup takes."""

    def __init__(self, signer, setup, version="0.2.0", slow=0):
        self.slow, self.asked, self.files = slow, [], {}
        name = f"floe-{version}-windows-x64-setup.exe"
        about = {"target": "windows-x64", "name": name, "size": len(setup), "sha256": hashlib.sha256(setup).hexdigest()}
        listed = json.dumps({"schema": 1, "app": "org.floe.browser", "version": version, "files": [about]}).encode()
        for place in ("latest/download/", f"download/v{version}/"):
            self.files[place + "floe-update.json"] = listed
            self.files[place + "floe-update.json.minisig"] = signer.sign(listed)
        self.setup = f"download/v{version}/{name}"
        self.files[self.setup] = setup
        hub = self

        class Site(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_GET(self):
                hub.asked.append((self.path, {k.title(): v for k, v in self.headers.items()}))
                place = self.path.removeprefix(RELEASES)
                # As GitHub does it: the address of a file leads to another one.
                if place in hub.files:
                    self.send_response(302)
                    self.send_header("Location", "/asset/" + place)
                    self.end_headers()
                    return
                body = hub.files.get(self.path.removeprefix("/asset/"))
                self.send_response(200 if body else 404)
                self.send_header("Content-Length", str(len(body or b"")))
                self.end_headers()
                steps = 40 if self.path.endswith(".exe") and hub.slow else 1
                part = len(body or b"") // steps + 1
                try:
                    for i in range(steps):
                        self.wfile.write((body or b"")[i * part:(i + 1) * part])
                        time.sleep(hub.slow / steps)
                except OSError:
                    pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.base = f"http://127.0.0.1:{self.server.server_port}/"


class Seen:
    """A process that somebody else has started, for `App`."""

    def __init__(self, process):
        self.process, self.pid = process, process.pid

    def poll(self):
        return None if self.process.is_running() else 0


class Installed:
    def __init__(self, args, base, hub, signer, real):
        self.base = base
        self.local, self.folder = base / "Local", base / "Programs" / "floe"
        self.local.mkdir()
        self.exe = self.folder / "floe.exe"
        if real:
            run_setup(real, self.folder)
        else:
            self.folder.mkdir(parents=True)
            shutil.copy(args.old, self.exe)
            shutil.copy(args.loader, self.folder / "WebView2Loader.dll")
            (self.folder / "unins000.exe").write_bytes(b"")
        self.env = {"FLOE_TEST_UPDATES": hub.base, "FLOE_TEST_UPDATE_KEY": signer.public}
        self.apps = []

    def open(self, url=None):
        before = dict(os.environ)
        # `App` takes the environment of this process, which several runs share.
        with LOCK:
            os.environ.update(self.env)
            try:
                app = App(str(self.exe), self.local, url, keep=bool(self.apps))
            finally:
                os.environ.clear()
                os.environ.update(before)
        self.apps.append(app)
        app.attach()
        return app

    def again(self, old, seconds=60):
        """The floe that came up by itself after `old`."""
        def find():
            for p in self.running():
                if p.pid != old.proc.pid:
                    return p

        app = App.__new__(App)
        app.__dict__.update(old.__dict__ | {"ws": None, "seq": 0, "errors": [], "lines": [], "start": time.perf_counter()})
        app.host = wait_for(find, seconds)
        app.proc = Seen(app.host)
        self.apps.append(app)
        app.attach()
        return app

    def running(self):
        found = []
        for p in psutil.process_iter(["exe"]):
            if p.info["exe"] and Path(p.info["exe"]) == self.exe:
                found.append(p)
        return found

    def version(self):
        return version_of(self.exe)

    def close(self):
        for p in psutil.process_iter(["exe"]):
            path = p.info["exe"]
            if path and str(self.base).lower() in path.lower():
                p.kill()
        for app in self.apps:
            if app.ws:
                app.ws.close()
        gone = self.folder / "unins000.exe"
        if gone.exists() and gone.stat().st_size:
            subprocess.run([str(gone), "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"], check=False, timeout=60)
        forget_key(self.local)


LOCK = threading.Lock()


def version_of(path):
    text = f"(Get-Item -LiteralPath '{path}').VersionInfo.ProductVersion"
    return subprocess.run(["powershell", "-NoProfile", "-Command", text], capture_output=True, text=True).stdout.strip()


def run_setup(setup, folder):
    subprocess.run(f'"{setup}" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CURRENTUSER /DIR="{folder}"', check=True, timeout=120)


def setups(args, base, versions):
    """The installers of both versions, under an id that no installed floe has."""
    text = (ROOT / "packaging/windows/floe.iss").read_text(encoding="utf8")
    text = text.replace("6D6F3D5E-8B37-4D87-9F11-4F7A4D2F0C1B", str(uuid.uuid4()).upper())
    text = re.sub(r"\[Icons\].*?(?=\n\[|\n;)", "", text, flags=re.S).replace("lzma2/max", "lzma2/fast")
    text = text.replace("UninstallDisplayName={#AppName}", "UninstallDisplayName=floe update test")
    text = text.replace("..\\..\\", str(ROOT) + "\\").replace("=assets\\", f"={ROOT}\\packaging\\windows\\assets\\")
    text = text.replace(",assets\\", f",{ROOT}\\packaging\\windows\\assets\\")
    script = base / "floe-test.iss"
    script.write_text(text, encoding="utf8")
    made = []
    for version in versions:
        exe = {"0.1.1": args.old, "0.2.0": args.new}[version]
        subprocess.run([str(ISCC), "/Qp", f"/DAppVersion={version}", f"/DAppExe={exe}", f"/DLoaderDll={args.loader}",
                        f"/DOutputDir={base}", str(script)], check=True, stdout=subprocess.DEVNULL)
        made.append(base / f"floe-{version}-windows-x64-setup.exe")
    return made


def phase(app, name, seconds=40):
    wait_for(lambda: app.js(f"state.update.phase === '{name}' && floeCurve.resting"), seconds)


def still(args, app, name):
    if args.stills:
        time.sleep(.5)
        app.snap(str(Path(args.stills) / name))


def press(app):
    app.js(f"{GO}.click()")


def an_update_goes_in_and_the_tabs_come_back(args, base):
    signer = Signer()
    old, new = setups(args, base, ["0.1.1", "0.2.0"])
    hub = GitHub(signer, new.read_bytes(), slow=6)
    pages = [hub.base + "one", hub.base + "two"]
    floe = Installed(args, base, hub, signer, old)
    try:
        assert floe.version() == "0.1.1"
        app = floe.open()
        for url in pages:
            app.js("send('new')")
            time.sleep(.5)
            app.js(f"send({{go: {json.dumps(url)}}})")
            app.check(f"state.tabs.some(t => t.url === {json.dumps(url)})")
        app.js("send('new')")
        app.check("state.tabs.find(t => t.id === state.active).url === 'about:blank'")
        tabs = app.js("state.tabs.map(t => t.url)")
        phase(app, "available")
        app.check("document.querySelector('.update-card') && state.update.prompt && floeCurve.resting")
        still(args, app, "popup")
        # Only the name that GitHub wants to see, and nothing about this copy.
        for path, sent in hub.asked:
            if path.startswith(RELEASES):
                assert sent["User-Agent"] == "floe", sent
                assert not {"Cookie", "Referer", "Authorization"} & set(sent) and "0.1.1" not in str(sent), sent
        app.js("document.querySelector('.update-card .no').click()")
        app.check("!document.querySelector('.update-card') && floeCurve.resting")
        still(args, app, "available")
        press(app)
        wait_for(lambda: app.js("state.update.phase === 'downloading' && state.update.part > .4"), 30)
        still(args, app, "downloading")
        assert floe.version() == "0.1.1"
        phase(app, "ready")
        still(args, app, "ready")
        assert floe.version() == "0.1.1", "it was changed while it ran"
        press(app)
        app.host.wait(30)
        after = floe.again(app)
        assert floe.version() == "0.2.0"
        assert after.js("state.tabs.map(t => t.url)") == tabs, (tabs, after.js("state.tabs.map(t => t.url)"))
        after.check("document.querySelector('.update-card.note') && floeCurve.resting")
        assert "Updated to v0.2.0" in after.js("document.querySelector('.note').innerText")
        still(args, after, "updated")
        # There is nothing newer now, and the folder is empty again.
        wait_for(lambda: not list((floe.local / "floe" / "updates").iterdir()), 30)
        assert after.js("state.update.phase") == "idle"
    finally:
        floe.close()


def the_next_launch_has_it_without_a_restart(args, base):
    signer = Signer()
    old, new = setups(args, base, ["0.1.1", "0.2.0"])
    hub = GitHub(signer, new.read_bytes())
    floe = Installed(args, base, hub, signer, old)
    try:
        app = floe.open()
        phase(app, "available")
        app.js("send({update: 'nextLaunch'})")
        phase(app, "ready")
        assert app.js("state.update.later")
        app.js("send('quit')")
        app.host.wait(30)
        wait_for(lambda: floe.version() == "0.2.0", 60)
        time.sleep(3)
        assert not floe.running(), "it opened by itself"
        after = floe.open()
        after.check("!!document.querySelector('.update-card.note')")
    finally:
        floe.close()


def a_changed_download_is_refused(args, base):
    signer = Signer()
    setup = os.urandom(300_000)
    hub = GitHub(signer, setup)
    hub.files[hub.setup] = setup[:-1] + bytes([setup[-1] ^ 1])
    floe = Installed(args, base, hub, signer, None)
    try:
        app = floe.open()
        before = floe.exe.read_bytes()
        phase(app, "available")
        press(app)
        phase(app, "failed")
        assert app.js("state.update.reason") == "mismatch"
        still(args, app, "error")
        assert not list((floe.local / "floe" / "updates").iterdir()), "the file is still there"
        # Quitting now installs nothing, and the same floe opens again.
        app.js("send('quit')")
        app.host.wait(30)
        time.sleep(1)
        assert floe.exe.read_bytes() == before and not floe.running()
    finally:
        floe.close()


def a_release_that_someone_else_signed_is_not_offered(args, base):
    signer = Signer()
    hub = GitHub(Signer(), b"evil")
    floe = Installed(args, base, hub, signer, None)
    try:
        app = floe.open()
        wait_for(lambda: any(path.endswith("minisig") for path, _ in hub.asked), 40)
        time.sleep(1)
        assert app.js("state.update.phase") == "idle"
        app.js("send({update: 'menu'})")
        app.check("document.getElementById('message').textContent.includes('signed')")
        assert not any(path.endswith(".exe") for path, _ in hub.asked)
        # An old release, signed by the right one, is no update either.
        hub.files.update(GitHub(signer, b"old", version="0.1.0").files)
        app.js("send({update: 'menu'})")
        app.check("document.getElementById('message').textContent.includes('newest version')")
        assert app.js("state.update.phase") == "idle"
    finally:
        floe.close()


def a_setup_that_breaks_leaves_the_old_floe(args, base):
    signer = Signer()
    hub = GitHub(signer, b"This was signed, and it is no program.")
    floe = Installed(args, base, hub, signer, None)
    try:
        app = floe.open()
        before = floe.exe.read_bytes()
        phase(app, "available")
        press(app)
        phase(app, "ready")
        press(app)
        app.host.wait(30)
        after = floe.again(app)
        assert floe.exe.read_bytes() == before
        phase(after, "failed")
        assert after.js("state.update.reason") == "install"
    finally:
        floe.close()


TESTS = [an_update_goes_in_and_the_tabs_come_back, the_next_launch_has_it_without_a_restart,
         a_changed_download_is_refused, a_release_that_someone_else_signed_is_not_offered,
         a_setup_that_breaks_leaves_the_old_floe]


def run(args, test):
    with tempfile.TemporaryDirectory(prefix="floe-update-", ignore_cleanup_errors=True) as base:
        start = time.perf_counter()
        try:
            test(args, Path(base))
            print(f"PASS {test.__name__} ({time.perf_counter() - start:.0f} s)", flush=True)
            return 0
        except Exception:
            print(f"FAIL {test.__name__}\n{traceback.format_exc()[-1500:]}", flush=True)
            return 1


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for name in ("--old", "--new", "--loader"):
        parser.add_argument(name, required=True, type=lambda p: Path(p).resolve())
    parser.add_argument("--stills")
    parser.add_argument("names", nargs="*")
    args = parser.parse_args()
    if args.stills:
        args.stills = Path(args.stills).resolve()
        args.stills.mkdir(parents=True, exist_ok=True)
    chosen = [t for t in TESTS if not args.names or any(n in t.__name__ for n in args.names)]
    # They wait for floe most of the time, so they can wait together.
    with ThreadPoolExecutor(3) as pool:
        sys.exit(min(1, sum(pool.map(lambda t: run(args, t), chosen))))
