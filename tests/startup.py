"""Starting, starting again, and clearing, in the real Windows app.

After cargo build, run
uv run --with websocket-client --with psutil python tests/startup.py [--exe path] [name ...]

The GNU build needs WebView2Loader.dll beside the executable (see README.md).
Every run has a profile folder of its own, a server on this machine, and removes
the one key it leaves in the Windows credential store.
"""
import argparse
import ctypes
import http.server
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
import traceback
import uuid
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent.parent / "tools"))
from perf import App, Fixture, wait_for

REST = "!!state && floeCurve.resting"
SAID = "document.getElementById('message').textContent"


HEARD = []  # what the server was sent: the page and its cookies


class Site(Fixture):
    def do_GET(self):
        HEARD.append((self.headers.get("Host"), self.path, self.headers.get("Cookie")))
        super().do_GET()


def forget_key(root):
    """Only the key that this profile made for itself."""
    made = root / "floe" / "profile.key-id"
    if made.exists():
        name = f"{uuid.UUID(bytes=made.read_bytes()[:16])}.org.floe.browser.local-profile.v1"
        ctypes.WinDLL("advapi32").CredDeleteW(ctypes.c_wchar_p(name), 1, 0)


class Place:
    """A profile that is used by one start after the other."""

    def __init__(self, exe, base):
        self.exe, self.base, self.apps = exe, base, []
        self.folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.root = Path(self.folder.name)
        self.files = self.root / "floe"

    def __enter__(self):
        return self

    def start(self, url=None, attach=True):
        app = App(self.exe, self.root, url)
        self.apps.append(app)
        if attach:
            app.attach()
            app.check(REST)
        return app

    def again(self, *args):
        """Start floe while it runs. Returns how it ended and how long it took."""
        env = dict(os.environ, LOCALAPPDATA=str(self.root), APPDATA=str(self.root / "Roaming"),
                   FLOE_DOWNLOADS=str(self.root / "files"))
        start = time.perf_counter()
        done = subprocess.run([self.exe, *args], env=env, timeout=20, capture_output=True)
        return done.returncode, time.perf_counter() - start

    def damage(self, name):
        """The file ends early, as after a crash while it was written."""
        path = self.files / name
        whole = path.read_bytes()
        path.write_bytes(whole[: len(whole) // 2])
        return path.read_bytes()

    def kept(self):
        return [f.read_bytes() for f in (self.files / "quarantine").glob("*")]

    def __exit__(self, *error):
        for app in self.apps:
            if error[0] and app.ws:
                print("  shown:", app.js("JSON.stringify([state.current,active(),state.tabs.length])"))
            if error[0] and app.lines:
                print("  last words:", app.lines[-6:], app.errors[-1:])
            app.cleanup()
        forget_key(self.root)
        self.folder.cleanup()


def use(app, base):
    """A pinned tab and an open one. Returns how many there are."""
    app.js(f"send({{go:'{base}/account'}})")
    app.check("active().title==='anonymous' && !active().loading")
    app.js("send({pin:state.active})")
    app.check("active().pinned")
    app.js("send('new')")
    app.check("active().url==='about:blank'")
    app.js(f"send({{go:'{base}/fixture'}})")
    app.check("active().title==='Local fixture' && !active().loading")
    return app.js("state.tabs.length")


def a_damaged_session_starts_clean(exe, base):
    with Place(exe, base) as place:
        app = place.start()
        use(app, base)
        app.close()
        broken = place.damage("session.json")
        app = place.start()
        assert "tabs were damaged" in app.js(SAID), app.js(SAID)
        assert not app.js("state.setup")
        assert app.js("state.tabs.filter(t=>t.pinned).length") == 1, "the pin is in a file of its own"
        assert place.kept() == [broken]
        # It works, and says so only once.
        app.js(f"send({{go:'{base}/fixture'}})")
        app.check("active().title==='Local fixture' && !active().loading")
        app.close()
        app = place.start()
        assert app.js(SAID) == ""
        assert app.js("active().url") == f"{base}/fixture", "and keeps its tabs again"
        app.close()


def damaged_settings_start_clean(exe, base):
    with Place(exe, base) as place:
        app = place.start()
        many = use(app, base)
        app.close()
        broken = place.damage("preferences.json")
        app = place.start()
        assert "settings were damaged" in app.js(SAID), app.js(SAID)
        assert not app.js("state.setup"), "nobody has to go through the setup twice"
        assert app.js("state.tabs.length") == many
        assert place.kept() == [broken]
        app.js("send({preferences:{...state.prefs, theme:'asagi'}})")
        app.check("state.prefs.theme==='asagi'")
        app.close()
        app = place.start()
        assert app.js("state.prefs.theme") == "asagi" and app.js(SAID) == ""
        app.close()


def a_second_start_hands_its_link_over(exe, base):
    with Place(exe, base) as place:
        app = place.start()
        code, took = place.again(f"{base}/account")
        assert code == 0 and took < 5, (code, took)
        app.check(f"state.tabs.some(t=>t.url==='{base}/account' && t.title==='anonymous')")
        assert app.js("active().url") == f"{base}/account", "it is what was asked for"
        many = app.js("state.tabs.length")
        # Without a link, or with something that is none, it only shows the window.
        for more in ([], ["file:///C:/Windows/win.ini"], ["javascript:alert(1)"], ["--flag"]):
            code, took = place.again(*more)
            assert code == 0 and took < 5, (more, code, took)
        # Several at once all arrive.
        links = [f"{base}/fixture?{n}" for n in range(4)]
        with ThreadPoolExecutor() as pool:
            assert all(code == 0 for code, _ in pool.map(place.again, links))
        app.check(f"state.tabs.length==={many + 4}")
        assert app.js("state.tabs.map(t=>t.url).filter(u=>u.includes('?')).sort()") == links
        assert app.proc.poll() is None
        app.close()
        # The next start is a first one again.
        app = place.start(f"{base}/account")
        app.check("active().title==='anonymous'")
        app.close()


def personal_can_be_cleared(exe, base):
    with Place(exe, base) as place:
        app = place.start()

        def signed_in(name):
            app.js(f"send({{go:'{base}/login/{name}'}})")
            app.check("active().url.includes('/login/') && !active().loading")
            app.js(f"send({{go:'{base}/account'}})")
            app.check(f"active().title==='user={name}' && !active().loading")

        def known(words):
            """What the address bar offers for these words."""
            return app.js(f"""new Promise(done=>{{
              const was = window.receiveSuggestions;
              window.receiveSuggestions = (...a) => {{ window.receiveSuggestions = was; done(JSON.stringify(a)); }};
              send({{suggest:[987654, state.current, state.active, false, {json.dumps(words)}]}});
              setTimeout(() => done('nothing came'), 4000);
            }})""")

        signed_in("school")
        app.js("send({addWorkspace:['Work',null]})")
        app.check("state.spaces.length===2 && state.current===state.spaces[1][0]")
        signed_in("work")
        app.js("send({workspace:1})")
        app.check("state.current===1 && active().title==='user=school'")
        assert "login/school" in known("login"), known("login")
        app.js("send({clearData:1})")
        wait_for(lambda: app.js(SAID) == "Browsing data cleared.", 25)
        app.check("active().title==='anonymous' && !active().loading")
        assert "login/school" not in known("login"), known("login")
        app.js("send({workspace:state.spaces[1][0]})")
        app.check("active().title==='user=work'")
        assert "login/work" in known("login")
        app.close()
        # And it is still gone after a restart.
        app = place.start()
        before = len(HEARD)
        app.js("send({workspace:1})")
        app.check("state.current===1 && !active().asleep && !active().loading")
        host = base.removeprefix("http://")
        sent = wait_for(lambda: [c for h, p, c in HEARD[before:] if (h, p) == (host, "/account") and c != "user=work"])
        assert sent[0] is None, sent
        assert "login/school" not in known("login")
        app.close()


TESTS = [a_damaged_session_starts_clean, damaged_settings_start_clean,
         a_second_start_hands_its_link_over, personal_can_be_cleared]


def main():
    parser = argparse.ArgumentParser()
    target = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    parser.add_argument("--exe", default=target / "debug/floe.exe")
    parser.add_argument("only", nargs="*")
    args = parser.parse_args()
    exe = Path(args.exe).resolve()

    def run(test):
        # Each has a server, and so an origin, of its own.
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        base = f"http://127.0.0.1:{server.server_port}"
        try:
            test(exe, base)
            print("PASS", test.__name__, flush=True)
            return 0
        except Exception as error:
            traceback.print_exc(limit=-3)
            print("FAIL", test.__name__, f"{type(error).__name__}: {error}"[:700], flush=True)
            return 1

    chosen = [t for t in TESTS if not args.only or any(o in t.__name__ for o in args.only)]
    with ThreadPoolExecutor(2) as pool:
        sys.exit(min(1, sum(pool.map(run, chosen))))


if __name__ == "__main__":
    main()
