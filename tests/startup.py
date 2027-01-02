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

import psutil

sys.path.insert(0, str(Path(__file__).parent.parent / "tools"))
from perf import App, Fixture, Hand, STILL, wait_for

REST = "!!state && floeCurve.resting"
SAID = "document.getElementById('message').textContent"


HEARD = []  # what the server was sent: the page and its cookies


class Site(Fixture):
    def do_GET(self):
        HEARD.append((self.headers.get("Host"), self.path, self.headers.get("Cookie")))
        if self.path == "/attachment":
            body = b"Synthetic download 1229"
            self.send_response(200)
            self.send_header("Content-Disposition", 'attachment; filename="review-note.txt"')
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path == "/broken":
            self.send_response(500)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b"<title>Server error</title>")
            return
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
        return [f.read_bytes() for f in (self.files / "quarantine").glob("*/*")]

    def __exit__(self, *error):
        for app in self.apps:
            if error[0] and app.ws:
                print("  shown:", app.js("JSON.stringify([state.current,active(),state.tabs.length])"))
            if error[0] and app.lines:
                print("  last words:", app.lines[-6:], app.errors[-1:])
            app.cleanup()
        forget_key(self.root)
        self.folder.cleanup()


def wait_dialog(pid, timeout=15):
    """Find the native Win32 recovery MessageBoxW owned by `pid`."""
    user32 = ctypes.WinDLL("user32")
    WNDENUMPROC = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    found = []

    def text_of(hwnd):
        n = user32.GetWindowTextLengthW(hwnd)
        buf = ctypes.create_unicode_buffer(n + 1)
        user32.GetWindowTextW(hwnd, buf, n + 1)
        return buf.value

    def cls_of(hwnd):
        buf = ctypes.create_unicode_buffer(64)
        user32.GetClassNameW(hwnd, buf, 64)
        return buf.value

    def visit(hwnd, _):
        owner = ctypes.c_ulong()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user32.IsWindowVisible(hwnd) and cls_of(hwnd) == "#32770":
            title = text_of(hwnd)
            body = []
            buttons = {}

            def child(c, _):
                k = cls_of(c)
                if k == "Static":
                    t = text_of(c)
                    if t:
                        body.append(t)
                elif k == "Button":
                    buttons[user32.GetDlgCtrlID(c)] = text_of(c).replace("&", "")
                return True

            user32.EnumChildWindows(hwnd, WNDENUMPROC(child), 0)
            defid = user32.SendMessageW(hwnd, 0x0400, 0, 0) & 0xFFFF  # DM_GETDEFID
            found.append((hwnd, title, "\n".join(body), buttons, defid))
            return False
        return True

    def check():
        found.clear()
        user32.EnumWindows(WNDENUMPROC(visit), 0)
        return found[0] if found else None

    return wait_for(check, timeout)


def answer_dialog(hwnd, button_id):
    ctypes.WinDLL("user32").SendMessageW(hwnd, 0x0111, button_id, 0)  # WM_COMMAND


IDCANCEL = 2
IDTRYAGAIN = 10
IDCONTINUE = 11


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
        original = (place.files / "session.json").read_bytes()
        broken = place.damage("session.json")
        # 1. Default is Try Again; restoring the file in place avoids quarantine.
        app = place.start(attach=False)
        hwnd, title, body, buttons, defid = wait_dialog(app.proc.pid)
        assert "session.json" in body and defid == IDTRYAGAIN, (title, body, buttons, defid)
        (place.files / "session.json").write_bytes(original)
        answer_dialog(hwnd, IDTRYAGAIN)
        app.attach()
        app.check(REST)
        assert not (place.files / "quarantine").exists()
        assert app.js("active().url") == f"{base}/fixture"
        app.close()
        # 2. Cancel/Quit leaves the damaged file untouched with no quarantine folder.
        broken = place.damage("session.json")
        app = place.start(attach=False)
        hwnd, _, body, _, _ = wait_dialog(app.proc.pid)
        assert "session.json" in body
        answer_dialog(hwnd, IDCANCEL)
        app.proc.wait(timeout=10)
        assert (place.files / "session.json").read_bytes() == broken
        assert not (place.files / "quarantine").exists()
        # 3. Continue moves the exact damaged bytes into quarantine/<UUID>/session.json
        #    and brings back pins without a duplicate post-start toast.
        app = place.start(attach=False)
        hwnd, _, body, _, _ = wait_dialog(app.proc.pid)
        assert "session.json" in body
        answer_dialog(hwnd, IDCONTINUE)
        app.attach()
        app.check(REST)
        assert app.js(SAID) == "", "no duplicate toast after native prompt"
        assert not app.js("state.setup")
        assert app.js("state.tabs.filter(t=>t.pinned).length") == 1, "the pin is in a file of its own"
        assert place.kept() == [broken]
        # It works and reopens without another prompt.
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
        # Cancel leaves damaged preferences untouched.
        app = place.start(attach=False)
        hwnd, _, body, _, defid = wait_dialog(app.proc.pid)
        assert "preferences.json" in body and defid == IDTRYAGAIN
        answer_dialog(hwnd, IDCANCEL)
        app.proc.wait(timeout=10)
        assert (place.files / "preferences.json").read_bytes() == broken
        assert not (place.files / "quarantine").exists()
        # Continue sets it aside in quarantine/<UUID>/, skips setup, and shows no duplicate toast.
        app = place.start(attach=False)
        hwnd, _, body, _, _ = wait_dialog(app.proc.pid)
        assert "preferences.json" in body
        answer_dialog(hwnd, IDCONTINUE)
        app.attach()
        app.check(REST)
        assert app.js(SAID) == "", "no duplicate toast after native prompt"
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


def saved_rows_unload_remove_and_restart(exe, base):
    with Place(exe, base) as place:
        url = base + "/fixture"
        app = place.start(url)
        app.check("active().title==='Local fixture' && !active().loading")
        hand = Hand(app)
        row = f"cells.get({app.js('state.active')})"
        app.js("send({addFolder:[true,state.active]})")
        app.check("!!naming")
        app.js("naming.end(true)")
        app.check("!!active().folder && active().pinned && " + STILL)
        for section in ["folder", "saved"]:
            if section == "saved":
                x, y = hand.press(row + ".select")
                hand.carry(x, y + 10)
                hand.carry(*hand.center("savedHead"))
                hand.drop()
                app.check("active().saved && " + STILL)
            hand.send("mouseMoved", *hand.center(row + ".select"))
            app.js(f"send({{close:{row}.id}})")
            app.check(f"{row}.tab.asleep && !!{row}.tab.{section} && " + STILL)
            before = len(HEARD)
            hand.click(row + ".select")
            app.check(f"active().url==='{url}' && !active().asleep && !active().loading && " + STILL)
            assert any(path == "/fixture" for _, path, _ in HEARD[before:])
        hand.send("mouseMoved", *hand.center(row + ".select"))
        app.check(f"getComputedStyle({row}.close).opacity==='1'")
        hand.click(row + ".close")
        app.check(f"!{row} && !!state.removed && !!$('message').firstElementChild && " + STILL)
        hand.click("$('message').firstElementChild")
        app.check(f"active().saved && active().url==='{url}' && !active().loading")
        # The shortcut for a closed tab undoes it as well.
        row = f"cells.get({app.js('state.active')})"
        hand.send("mouseMoved", *hand.center(row + ".select"))
        app.check(f"getComputedStyle({row}.close).opacity==='1' && " + STILL)
        hand.click(row + ".close")
        app.check(f"!{row} && !!state.removed && state.canRestore && " + STILL)
        app.js("send('restore')")
        app.check(f"active().saved && active().url==='{url}' && !active().loading")
        app.close()
        for name in ["session.json", "pins.json"]:
            data = (place.files / name).read_bytes()
            assert data.startswith(b"FLOE\x00\x01") and url.encode() not in data
        app = place.start()
        app.check(f"state.tabs.some(t => t.saved && t.asleep && t.url==='{url}')")
        assert len(app.js("state.folders")) == 1
        app.close()


def a_deleted_folder_and_its_pins_come_back(exe, base):
    """Deleting a folder and removing a pin that was in it each have an Undo."""
    with Place(exe, base) as place:
        url = base + "/fixture"
        app = place.start(url)
        app.check("active().title==='Local fixture' && !active().loading")
        hand = Hand(app)
        app.js("send({addFolder:[true,state.active]})")
        app.check("!!naming")
        app.js("naming.end(true)")
        app.check("!!active().folder && active().pinned && " + STILL)
        folder = app.js("active().folder")
        undo = "$('message').querySelector('button')"
        saved = f"!state.folders.length && state.tabs.some(t => t.saved && t.url==='{url}') && "
        app.js(f"send({{deleteFolder:{folder}}})")
        app.check(saved + f"state.deletedFolder==={folder} && !!{undo} && " + STILL)
        hand.click(undo)
        app.check(f"state.tabs.some(t => t.folder==={folder} && t.pinned && !t.saved) && " + STILL)
        app.js(f"send({{deleteFolder:{folder}}})")
        app.check(saved + STILL)
        row = f"cells.get({app.js('state.tabs.find(t => t.saved).id')})"
        hand.send("mouseMoved", *hand.center(row + ".select"))
        app.check(f"getComputedStyle({row}.close).opacity==='1' && !document.querySelector('.act.remove') && " + STILL)
        hand.click(row + ".close")
        app.check(f"!{row} && !!state.removed && {SAID}.startsWith('Removed from Saved') && !!{undo} && " + STILL)
        hand.click(undo)
        app.check(saved + f"active().url==='{url}' && !active().loading && " + STILL)
        app.close()
        app = place.start()
        app.check(f"!state.folders.length && state.tabs.filter(t => t.pinned).length===1 && state.tabs.some(t => t.saved && t.url==='{url}')")
        app.close()


def a_pin_comes_home(exe, base):
    """Wherever its page went, closing a pin takes it back to where it was pinned."""
    with Place(exe, base) as place:
        home, broken = base + "/icon-board", base + "/broken"
        app = place.start(home)
        app.check("active().title==='Local fixture' && !active().loading && !!active().icon")
        icon = app.js("active().icon")
        pin = app.js("state.active")
        row = f"cells.get({pin})"
        app.js(f"send({{pin:{pin}}})")
        app.check("active().pinned && " + STILL)
        rests = (f"{row}.tab.asleep && {row}.tab.pinned && {row}.tab.url==='{home}'"
                 f" && {row}.tab.title==='Local fixture' && {row}.tab.icon==='{icon}'")
        hand = Hand(app)

        def leave():
            app.js(f"send({{select:{pin}}})")
            app.check(f"state.active==={pin} && active().url==='{home}' && !active().loading")
            app.js(f"send({{go:'{broken}'}})")
            app.check(f"active().url==='{broken}' && active().title==='Server error' && !active().loading")

        for way in ["shortcut", "behind"]:
            leave()
            if way == "shortcut":
                app.js("send('closeActive')")
            else:
                # A new tab is opened from the pin and goes somewhere else.
                app.js("send('new')")
                app.check("active().url==='about:blank'")
                app.js(f"send({{go:'{base}/account'}})")
                app.check("active().title==='anonymous' && !active().loading")
                assert app.js(row + ".tab.url") == broken
                app.js(f"send({{close:{pin}}})")
            app.check(rests + f" && state.active!=={pin} && " + STILL)
        before = len(HEARD)
        app.js(f"send({{select:{pin}}})")
        app.check(f"active().url==='{home}' && !active().loading")
        paths = [path for host, path, _ in HEARD[before:] if base.endswith(host)]
        assert "/icon-board" in paths and "/broken" not in paths, paths
        # It is away when floe quits, and still knows its home afterwards.
        leave()
        app.close()
        app = place.start()
        app.check(f"{row}.tab.pinned && {row}.tab.asleep && {row}.tab.url==='{broken}'")
        app.js(f"send({{close:{pin}}})")
        app.check(rests)
        # The × takes it off the list for good.
        hand = Hand(app)
        hand.send("mouseMoved", *hand.center(row + ".select"))
        app.check(f"getComputedStyle({row}.close).opacity==='1' && " + STILL)
        hand.click(row + ".close")
        app.check(f"!{row} && state.removed==={pin} && " + STILL)
        app.close()
        app = place.start()
        app.check("state.tabs.length > 0 && !state.tabs.some(t => t.pinned)")
        app.close()


def download_records_are_sealed(exe, base):
    with Place(exe, base) as place:
        app = place.start()
        for count in (1, 2):
            app.js(f"send({{go:'{base}/attachment'}})")
            app.check(f"downloads.list.length==={count} && downloads.list[0].state==='completed'")
        app.close()
        paths = sorted((place.root / f"files-{place.root.name}").glob("*.txt"))
        assert [p.name for p in paths] == ["review-note (1).txt", "review-note.txt"]
        for path in paths:
            assert path.read_bytes() == b"Synthetic download 1229"
            assert "ZoneId=3" in Path(str(path) + ":Zone.Identifier").read_text()
        data = (place.files / "downloads.json").read_bytes()
        assert data.startswith(b"FLOE\x00\x01") and b"review-note" not in data


def engine_forgets_visit_urls(exe, base):
    with Place(exe, base) as place:
        app = place.start()
        marker = "floe-review-marker-1229"
        for space in ("Personal", "Work"):
            if space == "Work":
                app.js("send({addWorkspace:['Work',null]})")
                app.check("state.spaces.length===2 && state.current===state.spaces[1][0]")
            url = f"{base}/{marker}-{space}"
            app.js(f"send({{go:'{url}'}})")
            app.check(f"active().url==='{url}' && active().title==='Local fixture' && !active().loading")
            time.sleep(0.7)
        engines = psutil.Process(app.proc.pid).children()
        app.close()
        _, alive = psutil.wait_procs(engines, timeout=10)
        assert not alive
        assert not any(marker in line or "cleanup" in line for line in app.lines)
        assert len(list(place.files.glob("history*.json"))) == 2
        for path in place.files.glob("*.json"):
            data = path.read_bytes()
            assert data.startswith(b"FLOE\x00\x01") and marker.encode() not in data, path
        for root in ("WebView2", "Containers"):
            folder = place.files / root
            assert folder.is_dir()
        assert not marker_files(place.files, marker), marker_files(place.files, marker)


def marker_files(folder, marker):
    # Include SQLite journals and large cache files. Do not skip a busy file.
    def contains_marker(path):
        with path.open("rb") as f:
            tail = b""
            while chunk := f.read(1024 * 1024):
                data = tail + chunk
                if any(marker.encode(enc) in data for enc in ("ascii", "utf-16-le")):
                    return True
                tail = data[-2 * len(marker):]
        return False

    return [str(f.relative_to(folder)) for f in folder.rglob("*") if f.is_file() and contains_marker(f)]


def legacy_temp_files_are_sealed(exe, base):
    with Place(exe, base) as place:
        place.files.mkdir()
        for phase in ("upgrade", "restart"):
            samples = {
                "session.4242.tmp": b'{"tabs":[{"url":"https://session-fixture.example/"}]}',
                "preferences.json.tmp": b'{"sidebar_mode":"push"}',
                ".tmpABC123": b'{"example":"old-named-tempfile"}',
            }
            for name, sample in samples.items():
                (place.files / name).write_bytes(sample)
            app = place.start()
            app.close()
            readable = [name for name, sample in samples.items()
                        if not (place.files / name).read_bytes().startswith(b"FLOE\x00\x01")
                        or sample in (place.files / name).read_bytes()]
            assert not readable, (phase, readable)
            assert not place.kept()


def malformed_history_requires_consent(exe, base):
    with Place(exe, base) as place:
        place.files.mkdir()
        path = place.files / "history.json"
        broken = b'{"pages":['
        path.write_bytes(broken)
        for decision in (IDTRYAGAIN, IDCANCEL, IDCONTINUE):
            if decision != IDCANCEL:
                app = place.start(attach=False)
            hwnd, _, body, _, default = wait_dialog(app.proc.pid)
            assert path.name in body and default == IDTRYAGAIN
            assert path.read_bytes() == broken and not place.kept()
            answer_dialog(hwnd, decision)
            if decision == IDCANCEL:
                app.proc.wait(timeout=10)
                assert path.read_bytes() == broken and not place.kept()
        app.attach()
        app.check(REST)
        app.js(f"send({{go:'{base}/floe-review-marker-1229'}})")
        app.check("active().title==='Local fixture' && !active().loading")
        app.close()
        assert place.kept() == [broken]
        assert path.read_bytes().startswith(b"FLOE\x00\x01")


def loaded_pin_survives_automatic_eviction(exe, base):
    with Place(exe, base) as place:
        app = place.start(base + "/pin")
        app.check("active().title==='Local fixture' && !active().loading")
        app.js("window.kept=state.active;send({pin:kept})")
        app.check("active().pinned")
        for name in "abcdef":
            app.js("send('new')")
            app.check("active().url==='about:blank'")
            app.js(f"send({{go:'{base}/{name}'}})")
            app.check(f"active().url.endsWith('/{name}') && active().title==='Local fixture' && !active().loading")
        app.check(f"{REST} && state.tabs.some(t=>t.url==='{base}/a' && t.asleep)")
        assert app.js("state.tabs.some(t=>t.id===kept && t.pinned && !t.asleep) && !active().asleep")
        app.close()


def no_address_is_shown_before_its_page(exe, base):
    """While a tab wakes, the page before it is still on screen. It must not be
    seen under the address of the one that is on its way."""
    with Place(exe, base) as place:
        app = place.start()
        for name in "abcdefg":
            if name != "a":
                app.js("send('new')")
                app.check("active().url==='about:blank'")
            app.js(f"send({{go:'{base}/{name}'}})")
            app.check(f"active().url.endsWith('/{name}') && active().title==='Local fixture' && !active().loading")
        app.check(f"{REST} && state.tabs.some(t=>t.asleep && t.url.startsWith({json.dumps(base)}))")
        app.js(f"""(()=>{{window.told=[];const was=window.render;window.render=s=>{{const r=was(s),t=active();
            told.push([t.id,t.going,t.loading,t.asleep,address.value,address.placeholder]);return r}};
            window.woken=state.tabs.find(t=>t.asleep && t.url.startsWith({json.dumps(base)}));send({{select:woken.id}})}})()""")
        app.check("active().id===woken.id && !active().loading && !active().asleep")
        first, *later = [t for t in app.js("told") if t[0] == app.js("woken.id")]
        assert first[1:] == [True, True, False, "", "Opening\u2026"], first
        assert later and later[-1][1] is False and later[-1][4] == app.js("woken.url"), later
        # In a split the one that was chosen can be awake while the other has to wake.
        ours = f"t.url.startsWith({json.dumps(base)})"
        app.js(f"state.tabs.filter(t=>!{ours}).forEach(t=>send({{close:t.id}}))")
        app.check(f"{REST} && state.tabs.length===7")
        app.js("send('split')")
        app.check(f"{REST} && state.panes.length===2 && !state.tabs.some(t=>state.panes.includes(t.id) && (t.asleep||t.loading))")
        app.js("window.pair=state.panes.slice()")
        half = "state.tabs.filter(t=>pair.includes(t.id)&&t.asleep).length===1"
        for other in app.js("state.tabs.filter(t=>!pair.includes(t.id)).map(t=>t.id)"):
            if not app.js(half):
                app.js(f"send({{select:{other}}})")
                app.check(f"{REST} && state.active==={other} && !active().loading && !active().asleep")
        app.check(half)
        app.js("told.length=0;window.awake=state.tabs.find(t=>pair.includes(t.id)&&!t.asleep);send({select:awake.id})")
        app.check("active().id===awake.id && !state.tabs.some(t=>pair.includes(t.id)&&(t.asleep||t.loading))")
        first, *later = app.js("told")
        assert first[0] == app.js("awake.id") and first[1] and first[4] == "", first
        assert later and later[-1][1] is False and later[-1][4] == app.js("awake.url"), later
        app.close()


TESTS = [loaded_pin_survives_automatic_eviction, no_address_is_shown_before_its_page,
         engine_forgets_visit_urls, legacy_temp_files_are_sealed, malformed_history_requires_consent,
         download_records_are_sealed,
         saved_rows_unload_remove_and_restart, a_deleted_folder_and_its_pins_come_back,
         a_pin_comes_home, a_damaged_session_starts_clean, damaged_settings_start_clean,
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
