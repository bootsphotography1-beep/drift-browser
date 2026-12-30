"""Every key ends up once, in order, in the field it was meant for.

Real keystrokes through the input queue of Windows, in the real app. After
cargo build, run
uv run --with websocket-client --with psutil python tests/keystrokes.py [--exe path] [name ...]

The keys go to whatever window is in front, so floe has to be. Before each word
this checks that it is, and stops otherwise. Do not use the PC for the
two minutes that it takes. tools/macos-keystrokes.sh is the same for WebKit.
"""
import argparse
import contextlib
import ctypes
import http.server
import json
import os
import random
import sys
import tempfile
import threading
import time
import urllib.request
from ctypes import wintypes
from pathlib import Path

import websocket

sys.path.insert(0, str(Path(__file__).parent.parent / "tools"))
sys.path.insert(0, str(Path(__file__).parent))
from perf import App, Fixture, wait_for
from startup import forget_key

user32, kernel32 = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
CTRL, SHIFT, VK = 0x11, 0x10, {"l": 0x4C, "t": 0x54, "k": 0x4B, "v": 0x56, "a": 0x41}
UP, UNICODE = 2, 4
user32.GetForegroundWindow.restype = user32.RealChildWindowFromPoint.restype = wintypes.HWND
user32.RealChildWindowFromPoint.argtypes = [wintypes.HWND, wintypes.POINT]
user32.ScreenToClient.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.POINT)]
user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]


class Key(ctypes.Structure):
    _fields_ = [("vk", wintypes.WORD), ("scan", wintypes.WORD), ("flags", wintypes.DWORD),
                ("time", wintypes.DWORD), ("extra", ctypes.c_size_t)]


class Input(ctypes.Structure):
    class U(ctypes.Union):
        _fields_ = [("ki", Key), ("size", ctypes.c_byte * 32)]
    _anonymous_, _fields_ = ("u",), [("type", wintypes.DWORD), ("u", U)]


def stroke(vk, up=False):
    return Input(1, Input.U(ki=Key(vk, user32.MapVirtualKeyW(vk, 0), UP if up else 0, 0, 0)))


def chord(key, *held):
    return [*(stroke(h) for h in held), stroke(key), stroke(key, True), *(stroke(h, True) for h in reversed(held))]


def letters(text):
    """One list of strokes for each letter. Others than ASCII come as from an input method."""
    for c in text:
        if c.isascii():
            key = user32.VkKeyScanW(ord(c))
            yield chord(key & 0xFF, *([SHIFT] if key & 0x100 else []))
        else:
            yield [Input(1, Input.U(ki=Key(0, ord(c), UNICODE | flag, 0, 0))) for flag in (0, UP)]


class Page(App):
    """Another document of the same app."""

    def __init__(self, link):
        self.ws, self.seq, self.errors = websocket.create_connection(link, suppress_origin=True, timeout=10), 0, []


class Desk:
    def __init__(self, apps, exe, root, url):
        self.args = apps, exe, root, url
        self.app = App(exe, root, url)
        apps.append(self.app)
        self.app.attach()
        self.app.check("active().title==='Fields' && !active().loading && floeCurve.resting")
        self.page = self.other(lambda t: t["title"] == "Fields")
        self.window = wait_for(self.find)
        self.to_front()

    def to_front(self):
        # A window may only come to the front on behalf of the one that is there,
        # or of whoever pressed the last key, and a tap of Alt is that key. A key
        # without a meaning before it is let go keeps the window menu closed.
        for some in ([stroke(0x12)], [stroke(0xE8), stroke(0xE8, True), stroke(0x12, True)]):
            user32.SendInput(len(some), (Input * len(some))(*some), ctypes.sizeof(Input))
            user32.SetForegroundWindow(self.window)
        wait_for(self.front, 5)

    @contextlib.contextmanager
    def fresh(self):
        """A floe that was never started before, in front of this one."""
        apps, exe, _, url = self.args
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            new = object.__new__(Desk)
            try:
                new.app = App(exe, Path(folder), "", setup=True)
                apps.append(new.app)
                new.app.attach()
                new.window = wait_for(new.find)
                new.to_front()
                yield new, url
            finally:
                apps.pop().cleanup()
                forget_key(Path(folder))
        self.to_front()

    @contextlib.contextmanager
    def another(self):
        """The app started afresh, in front of this one."""
        apps, exe, root, url = self.args
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            try:
                yield Desk(apps, exe, Path(folder), url)
            finally:
                apps.pop().cleanup()
                forget_key(Path(folder))
        self.to_front()

    def find(self):
        found = []

        @ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
        def each(hwnd, _):
            pid, name = wintypes.DWORD(), ctypes.create_unicode_buffer(16)
            user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
            user32.GetWindowTextW(hwnd, name, 16)
            if pid.value == self.app.proc.pid and user32.IsWindowVisible(hwnd) and name.value == "floe":
                found.append(hwnd)
            return True
        user32.EnumWindows(each, 0)
        return found and found[0]

    def front(self):
        return user32.GetForegroundWindow() == self.window

    def other(self, fits):
        def link():
            with urllib.request.urlopen(f"http://127.0.0.1:{self.app.port}/json/list") as f:
                return next((t["webSocketDebuggerUrl"] for t in json.load(f)
                             if t["type"] == "page" and t["webSocketDebuggerUrl"] != self.app.link and fits(t)), None)
        return Page(wait_for(link))

    def send(self, *strokes, gap=0):
        """With no gap all of them are waiting before floe sees the first one."""
        for some in ([sum(strokes, [])] if not gap else strokes):
            assert self.front(), "another window is in front, so nothing more is typed"
            assert user32.SendInput(len(some), (Input * len(some))(*some), ctypes.sizeof(Input)) == len(some)
            time.sleep((gap() if callable(gap) else gap) / 1000)

    def click(self):
        """On the empty middle of the page. It goes to the window of the page itself,
        so the pointer stays where it is and a notice of the system in front of it does not matter."""
        box, child = wintypes.RECT(), self.window
        user32.GetWindowRect(self.window, ctypes.byref(box))
        while True:
            at, over = wintypes.POINT((box.left + box.right) // 2, (box.top + box.bottom) // 2), child
            user32.ScreenToClient(over, ctypes.byref(at))
            child = user32.RealChildWindowFromPoint(over, at)
            if child in (None, over):
                break
        for message, held in ((0x201, 1), (0x202, 0)):  # left button down and up
            user32.PostMessageW(over, message, held, at.y << 16 | at.x)

    def rest(self, field=""):
        """Back on the page, with the keyboard in one of its fields or in none."""
        self.app.js("finish()")
        for _ in range(12):  # until a page that comes back takes it
            self.click()
            time.sleep(.05)
            if self.page.js("document.hasFocus()") and not self.app.js("document.hasFocus()"):
                break
            time.sleep(.2)
        else:
            raise TimeoutError("the page does not take the keyboard")
        self.page.js("document.activeElement.blur();plain.value='';" + (f"{field}.focus()" if field else "0"))
        time.sleep(.12)


FIELD = {"l": "address.value", "t": "views.find(v=>v.id===state.active)?.page?.querySelector('input')?.value"}


def settled(read, want):
    """What it says once it says it for a while."""
    end, last, since = time.monotonic() + 3, None, time.monotonic()
    while time.monotonic() < end:
        now = read()
        if now != last:
            last, since = now, time.monotonic()
        if time.monotonic() - since > (.35 if last == want else .9):
            break
        time.sleep(.03)
    return last


def typed(desk, open_, text, gap, keys=None, busy=False):
    app, page = desk.app, desk.page
    keys = keys or list(letters(text))
    desk.rest("" if open_ else "plain")
    if not open_:
        desk.send(*keys, gap=gap)
        return settled(lambda: page.js("plain.value"), text)
    before = app.js("state.active")
    try:
        if busy:
            app.host.suspend()
        try:
            desk.send(chord(VK[open_], CTRL), *keys, gap=gap)
        finally:
            if busy:
                app.host.resume()
        if open_ != "k":
            got = settled(lambda: app.js(FIELD[open_]), text)
        else:
            palette = desk.other(lambda t: t["title"] == "floe")
            got = settled(lambda: palette.js("mode==='commands' ? address.value : null"), text)
            palette.js("finish()")
            palette.ws.close()
        stray = page.js("plain.value")
        assert not stray, f"the page got {stray!r}"
        return got
    finally:
        if open_ == "t" and app.js("state.active") != before:
            app.js(f"send({{close:state.active}});send({{select:{before}}})")
            app.check(f"state.active==={before}")


def words(desk):
    """From the page, the address bar, a new tab and the palette, slowly and all at once."""
    for gap in (60, 0):
        for open_ in ("k", "l", "t", ""):
            for text in ("github", "Github"):
                yield f"{open_ and 'Ctrl+' + open_.upper() or 'page field'}, {text}, gap {gap}", text, typed(desk, open_, text, gap)


def first(desk):
    """Nothing is pressed before: the caret is in the address field over the tour."""
    with desk.fresh() as (new, url):
        wait_for(lambda: new.app.js("!!document.querySelector('#tour .ask input')"), 10)
        address = url.removeprefix("http://")
        new.send(*letters(address), gap=25)
        got = settled(lambda: new.app.js("document.querySelector('#tour .ask input')?.value"), address)
        yield "letters in the address field at the first launch", address, got
        new.send(chord(0x0D))
        got = settled(lambda: new.app.js("active().url"), url)
        yield "Enter opens it and ends the tour", [url, True], [got, new.app.js("prefs.onboarded")]


def cold(desk):
    """The palette still has to load the first time, and again after half a minute."""
    for gap in (0, 25, 60, 110):
        with desk.another() as fresh:
            yield f"first Ctrl+K, gap {gap}", "github", typed(fresh, "k", "github", gap)


def busy(desk):
    """The app does nothing while the word is typed, and catches up afterwards."""
    for open_ in ("k", "l", "t"):
        for gap in (0, 40):
            yield f"Ctrl+{open_.upper()}, gap {gap}", "github", typed(desk, open_, "github", gap, busy=True)


def paces(desk):
    """Every pace that a hand can make up, for a while."""
    seed = random.randrange(1 << 30)
    dice, end, n = random.Random(seed), time.monotonic() + 20, 0
    while time.monotonic() < end:
        open_, text, most = ("k", "l", "t", "")[n % 4], dice.choice(("github", "Github")), dice.choice((3, 20, 90))
        yield f"{open_ or 'page'}, {text}, gaps to {most}, seed {seed}", text, typed(desk, open_, text, lambda: dice.uniform(0, most))
        n += 1


def composed(desk):
    """Letters that no single key makes, and a whole composition."""
    for open_ in ("l", "t", "k", ""):
        yield f"{open_ or 'page'}, é and kana", "éあb", typed(desk, open_, "éあb", 40)
    desk.rest()
    desk.send(chord(VK["l"], CTRL))
    desk.app.check("document.activeElement===address && document.hasFocus()")
    for part in ("ｎ", "に", "にほ", "にほん"):
        desk.app.rpc("Input.imeSetComposition", text=part, selectionStart=len(part), selectionEnd=len(part))
    desk.app.rpc("Input.insertText", text="日本")
    desk.send(*letters("go"), gap=40)
    yield "composition, then go", "日本go", settled(lambda: desk.app.js("address.value"), "日本go")


def nowhere(desk):
    """Without a field the letters belong to the page, once each, and to nobody else."""
    desk.rest()
    desk.page.js("window.heard='';window.onkeydown=e=>{heard+=e.key};0")
    address = desk.app.js("address.value")
    desk.send(*letters("github"), gap=40)
    yield "heard by the page", "github", settled(lambda: desk.page.js("heard"), "github")
    desk.page.js("window.onkeydown=null")
    yield "address", address, desk.app.js("address.value")


def pasted(desk):
    """Ctrl+V right behind the shortcut. Gives the clipboard back afterwards."""
    text = "https://floe.test/github"
    with Clipboard(text):
        for gap in (60, 0):
            for open_ in ("l", "t", "k", ""):
                yield f"{open_ or 'page'}, gap {gap}", text, typed(desk, open_, text, gap, [chord(VK["v"], CTRL)])


def editors(desk):
    """The kinds of editors that sites have. One like that of X cancels the letter and writes it itself."""
    page, text = desk.page, "floe.test/github"

    def written(start, editor, keys, want, gap):
        desk.rest()
        page.js(f"rest('{start}')")
        time.sleep(.12)
        desk.send(*keys, gap=gap)
        return settled(lambda: page.js(f"read({editor})"), want)

    page.js("location.href='/composer'")
    page.check("document.title==='Composer' && document.readyState==='complete' && typeof rest==='function'")
    try:
        for one in ("draft", "modern", "drawn", "simple", "plain"):
            for gap, word in ((60, "Github"), (0, "github")):
                yield f"{one}, {word}, gap {gap}", word, written(one, one, letters(word), word, gap)
            yield f"{one}, key presses that the page hears", 6, page.js("downs")
            yield f"{one}, é and kana", "éあb", written(one, one, letters("éあb"), "éあb", 40)
            with Clipboard(text):
                yield f"{one}, pasted, then go", text + "go", written(one, one, [chord(VK["v"], CTRL), *letters("go")], text + "go", 60)
            desk.rest()
            page.js(f"rest('{one}')")
            for part in ("ｎ", "に", "にほ", "にほん"):
                page.rpc("Input.imeSetComposition", text=part, selectionStart=len(part), selectionEnd=len(part))
            page.rpc("Input.insertText", text="日本")
            time.sleep(.06)
            desk.send(*letters("go"), gap=40)
            yield f"{one}, composition, then go", "日本go", settled(lambda: page.js(f"read({one})"), "日本go")
        for gap in (60, 0):
            yield f"page shortcuts write nothing, gap {gap}", "", written("", "draft", letters("jkljk"), "", gap)
            yield f"page shortcuts, once each, gap {gap}", "jkljk", page.js("moves.join('')")
            yield f"n opens the composer, gap {gap}", "jkl", written("", "draft", letters("njkl"), "jkl", gap)
            yield f"no shortcuts while writing, gap {gap}", "", page.js("moves.join('')")
    finally:
        page.js("location.href='/fields'")
        page.check("document.title==='Fields' && document.readyState==='complete'")


class Clipboard:
    """Holds a text for a moment, and then puts back everything that was there."""
    TEXT, MADE = 13, {1, 7, 16}  # Windows makes these from the text

    def __init__(self, text):
        self.text = {self.TEXT: (text + "\0").encode("utf-16-le")}
        for f in (kernel32.GlobalAlloc, kernel32.GlobalLock, user32.GetClipboardData):
            f.restype = ctypes.c_void_p
        kernel32.GlobalSize.restype = ctypes.c_size_t
        kernel32.GlobalAlloc.argtypes = [wintypes.UINT, ctypes.c_size_t]
        for f in (kernel32.GlobalLock, kernel32.GlobalUnlock, kernel32.GlobalSize):
            f.argtypes = [ctypes.c_void_p]
        user32.SetClipboardData.argtypes = [wintypes.UINT, ctypes.c_void_p]

    def swap(self, new):
        wait_for(lambda: user32.OpenClipboard(None), 3)
        try:
            old, kind = {}, 0
            while kind := user32.EnumClipboardFormats(kind):
                if kind in self.MADE:
                    continue
                # Pictures and files are handles of another sort.
                assert kind == self.TEXT or kind >= 0xC000, f"the clipboard holds {kind}, so it is left alone"
                if held := user32.GetClipboardData(kind):
                    old[kind] = ctypes.string_at(kernel32.GlobalLock(held), kernel32.GlobalSize(held))
                    kernel32.GlobalUnlock(held)
            user32.EmptyClipboard()
            for kind, data in new.items():
                held = kernel32.GlobalAlloc(2, len(data))
                ctypes.memmove(kernel32.GlobalLock(held), data, len(data))
                kernel32.GlobalUnlock(held)
                user32.SetClipboardData(kind, held)
            return old
        finally:
            user32.CloseClipboard()

    def __enter__(self):
        self.old = self.swap(self.text)

    def __exit__(self, *_):
        self.swap(self.old)


TESTS = [first, cold, words, busy, composed, nowhere, pasted, editors, paces]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", default=Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "debug/floe.exe")
    parser.add_argument("only", nargs="*")
    args = parser.parse_args()

    composer = (Path(__file__).parent.parent / "tools/fixtures/composer.html").read_bytes()

    class Site(Fixture):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(composer if self.path == "/composer" else b"<title>Fields</title><input id=plain><p>floe")

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    front, wrong = user32.GetForegroundWindow(), 0
    apps = []
    limit = threading.Timer(150, lambda: (print("FAIL took too long", flush=True), [a.proc.kill() for a in apps], os._exit(1)))
    limit.daemon = True
    limit.start()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        try:
            desk = Desk(apps, Path(args.exe).resolve(), Path(folder), f"http://127.0.0.1:{server.server_port}/fields")
            for test in (t for t in TESTS if not args.only or t.__name__ in args.only):
                try:
                    for what, want, got in test(desk):
                        wrong += got != want
                        print("PASS" if got == want else "FAIL", f"{test.__name__}: {what}",
                              "" if got == want else f"-> {got!r}", flush=True)
                except (AssertionError, TimeoutError) as error:
                    wrong += 1
                    print("FAIL", f"{test.__name__}: {type(error).__name__} {error}", flush=True)
        finally:
            for app in apps:
                app.cleanup()
            forget_key(Path(folder))
            user32.SetForegroundWindow(front)
    print(f"{wrong} wrong")
    sys.exit(bool(wrong))


if __name__ == "__main__":
    main()
