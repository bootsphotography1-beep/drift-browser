"""Compare floe builds on Windows. Every round runs each build once, in turn, so a
busy machine slows them all alike.

uv run --with websocket-client --with psutil python tools/speed.py PART --exe old.exe --exe new.exe

Parts: startup, tabs, awake, load, idle. Run one at a time: they share the processor.
The GNU build needs its matching WebView2Loader.dll beside each executable.
Profiles are disposable, and pages come from a server on this machine.
"""

import argparse
import ctypes
import http.server
import json
import os
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

import psutil

sys.path.insert(0, str(Path(__file__).parent.parent / "tests"))
from perf import App, Target, wait_for
from startup import forget_key

ASSETS = 120
STEPS = ("main", "session loaded", "window built", "chrome view created",
         "shell prepared", "chrome ready", "window shown")


class Pages(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        if self.path.startswith("/asset"):
            kind, body = "text/javascript", b"window.seen=(window.seen||0)+1;" + b" " * 2000
        elif self.path.startswith("/heavy"):
            kind = "text/html"
            body = ("<!doctype html><title>Heavy</title><h1>Heavy</h1>" + "".join(
                f"<script defer src=/asset-{i}.js></script>" for i in range(ASSETS))).encode()
        else:
            kind = "text/html"
            body = f"<!doctype html><title>Page {self.path}</title><h1>{self.path}</h1>".encode()
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass

    def handle(self):
        try:
            super().handle()
        except ConnectionError:  # a browser that closes does not say goodbye
            pass


def windows_of(pid):
    """The browser windows of a process. Tao keeps another one for its events, and
    closing that would stop the loop."""
    user32, found = ctypes.WinDLL("user32"), []

    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    def visit(hwnd, _):
        owner = ctypes.c_ulong()
        title = ctypes.create_unicode_buffer(16)
        user32.GetWindowThreadProcessId(ctypes.c_void_p(hwnd), ctypes.byref(owner))
        user32.GetWindowTextW(ctypes.c_void_p(hwnd), title, 16)
        if owner.value == pid and title.value == "floe":
            found.append(hwnd)
        return True

    user32.EnumWindows(visit, 0)
    return found


def seed(root):
    """A profile as somebody has it who used floe for a while. It is sealed by the
    first start."""
    files = root / "floe"
    files.mkdir(exist_ok=True)
    entry = lambda value, i: {"value": value, "title": f"Title {i}", "last": i + 1, "visits": 1}
    (files / "history.json").write_text(json.dumps({
        "pages": [entry(f"https://example.test/{i}", i) for i in range(1500)],
        "searches": [entry(f"query {i}", i) for i in range(250)],
    }))
    (files / "preferences.json").write_text(
        json.dumps({"onboarded": True, "sidebar_mode": "push", "glass": True}))


def start(exe, root):
    """One start without a debugger. Milliseconds from the spawn to each step."""
    env = dict(os.environ, LOCALAPPDATA=str(root), APPDATA=str(root / "Roaming"),
               FLOE_DIAGNOSTICS="1", FLOE_DOWNLOADS=str(root / "files"))
    env.pop("WEBVIEW2_USER_DATA_FOLDER", None)
    seen, shown = {}, threading.Event()
    began = time.time() * 1000
    proc = subprocess.Popen([exe], env=env, stderr=subprocess.PIPE)

    def read():
        for raw in proc.stderr:
            name, _, at = raw.decode(errors="replace").strip().partition("\t")
            name = name.removeprefix("floe: ")
            if name in STEPS and at:
                seen.setdefault(name, float(at) - began)
            if name == "window shown":
                shown.set()

    reader = threading.Thread(target=read, daemon=True)
    reader.start()
    try:
        if not shown.wait(30):
            raise TimeoutError(f"{exe} was not shown: {seen}")
        time.sleep(0.4)
        # Close as a person does, so the session is saved.
        for hwnd in windows_of(proc.pid):
            ctypes.WinDLL("user32").PostMessageW(ctypes.c_void_p(hwnd), 0x10, 0, 0)
        proc.wait(15)
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    reader.join(3)
    return {name: seen[name] for name in STEPS if name in seen}


def startup(exes, rounds, _url):
    out = {}
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        used = {}
        for n, exe in enumerate(exes):
            used[exe] = Path(folder) / f"used-{n}"
            used[exe].mkdir()
            seed(used[exe])
            start(exe, used[exe])
        try:
            for i in range(rounds):
                for exe in exes if i % 2 else exes[::-1]:
                    fresh = Path(folder) / f"fresh-{i}-{exes.index(exe)}"
                    fresh.mkdir()
                    (fresh / "floe").mkdir()
                    (fresh / "floe" / "preferences.json").write_text('{"onboarded": true}')
                    for kind, root in (("fresh", fresh), ("used", used[exe])):
                        for step, ms in start(exe, root).items():
                            out.setdefault((f"{kind}: {step}", exe), []).append(ms)
                    forget_key(fresh)
        finally:
            for root in used.values():
                forget_key(root)
    return out


# Counts turns of the event loop, not frames, so 144 Hz does not round the result.
WAIT = """window.until=async(ok)=>{const c=new MessageChannel();
  const turn=()=>new Promise(r=>{c.port1.onmessage=r;c.port2.postMessage(0)});
  const end=performance.now()+8000;
  while(!ok()){if(performance.now()>end)throw Error('late: '+ok);await turn()}};
  window.painted=()=>new Promise(r=>requestAnimationFrame(()=>{const c=new MessageChannel();
    c.port1.onmessage=r;c.port2.postMessage(0)}));
  window.now=()=>performance.timeOrigin+performance.now();"""
STILL = "active().title.startsWith('Page') && !active().loading && !active().fresh"


def visit(app, url):
    app.js(f"send({{go:{json.dumps(url)}}})")
    app.check(f"active().url==={json.dumps(url)} && {STILL}")


def watcher(app, url):
    """The page notes when it draws again after it was hidden."""
    page = Target(app.port, url)
    page.js("window.seen=0;document.addEventListener('visibilitychange',()=>"
            "document.hidden||requestAnimationFrame(()=>"
            "seen=performance.timeOrigin+performance.now()));1")
    return page


def wake(app, note, exe, times):
    """Turning in circles until the page is there would take the processor from it,
    so the chrome notes when the host tells it something."""
    app.js("""(()=>{window.woke=null;for(const name of ['render','pageChanged']){const was=window[name];
      window[name]=(...a)=>{const r=was(...a),w=window.woke;
        if(w&&state.active===w.id){const t=performance.now()-w.from;w.listed??=t;
          if(!active().loading)w.came??=t}
        return r}}})()""")
    for _ in range(times):
        app.check("floeCurve.resting && state.tabs.some(t=>t.asleep)")
        app.js("""(()=>{const id=state.tabs.find(t=>t.asleep).id;
          window.woke={id,from:performance.now()};send({select:id})})()""")
        for _ in range(100):
            time.sleep(0.1)
            if app.js("woke.came!==undefined"):
                break
        listed, came = app.js("[woke.listed,woke.came]")
        note("wake a sleeping tab, sidebar", exe, listed)
        note("wake a sleeping tab, page loaded", exe, came)
        app.check(STILL)


def awake(exes, rounds, url):
    out = {}
    note = lambda name, exe, ms: out.setdefault((name, exe), []).append(ms)
    for i in range(rounds):
        for exe in exes if i % 2 else exes[::-1]:
            with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
                root = Path(folder)
                app = App(exe, root, None)
                try:
                    app.attach()
                    app.look()
                    visit(app, url + "/a")
                    app.js("state.tabs.filter(t=>t.id!==state.active).forEach(t=>send({close:t.id}))")
                    app.check("state.tabs.length===1")
                    for path in "bcdefg":
                        app.js("send('new')")
                        app.check("active().url==='about:blank'")
                        visit(app, f"{url}/{path}")
                    wake(app, note, exe, 12)
                    app.close()
                finally:
                    app.cleanup()
                    forget_key(root)
    return out


def tabs(exes, rounds, url):
    out = {}
    note = lambda name, exe, ms: out.setdefault((name, exe), []).append(ms)
    for i in range(rounds):
        for exe in exes if i % 2 else exes[::-1]:
            with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
                root = Path(folder)
                app = App(exe, root, None)
                watch = []
                try:
                    app.attach()
                    app.look()
                    app.js(WAIT)
                    visit(app, url + "/a")
                    app.js("send('new')")
                    app.check("active().url==='about:blank'")
                    visit(app, url + "/b")
                    # The first run brings tabs of its own.
                    app.js("""state.tabs.filter(t=>!['/a','/b'].some(p=>t.url.endsWith(p)))
                      .forEach(t=>send({close:t.id}))""")
                    app.check("state.tabs.length===2 && floeCurve.resting")
                    a, b = app.js("['/a','/b'].map(p=>state.tabs.find(t=>t.url.endsWith(p)).id)")
                    watch += [watcher(app, url + path) for path in ("/a", "/b")]

                    def cycle(size):
                        for _ in range(8):
                            ms = app.js("""(async()=>{const from=state.active,t=performance.now();send('new');
                              await until(()=>state.active!==from&&active().url==='about:blank'&&document.activeElement.matches('.start input'));
                              const ready=performance.now()-t;await painted();
                              const both=[ready,performance.now()-t];
                              const made=state.active;send({close:made});await until(()=>state.active!==made);
                              if(state.active!==from){send({select:from});await until(()=>state.active===from)}
                              return both})()""")
                            note(f"new tab takes typing, {size}", exe, ms[0])
                            note(f"new tab painted, {size}", exe, ms[1])
                            app.check("floeCurve.resting")
                        for n in range(10):
                            to, page = ((a, watch[0]), (b, watch[1]))[n % 2]
                            if app.js("state.active") == to:
                                continue
                            page.js("seen=0")
                            began, listed = app.js(f"""(async()=>{{const t=now();send({{select:{to}}});
                              await until(()=>state.active==={to});return [t,now()-t]}})()""")
                            wait_for(lambda p=page: p.js("seen"))
                            note(f"switch in the sidebar, {size}", exe, listed)
                            note(f"switched page drawn, {size}", exe, page.js("seen") - began)
                            app.check("floeCurve.resting")

                    cycle("2 tabs")
                    # Exceed the four-hidden-page ceiling even on a roomy machine.
                    for path in "cdefg":
                        app.js("send('new')")
                        app.check("active().url==='about:blank'")
                        visit(app, f"{url}/{path}")
                    wake(app, note, exe, 8)
                    app.js(f"state.tabs.filter(t=>![{a},{b}].includes(t.id)).forEach(t=>send({{close:t.id}}))")
                    app.check("state.tabs.length===2")
                    for tab, path, n in ((a, "/a", 0), (b, "/b", 1)):
                        app.js(f"send({{select:{tab}}})")
                        app.check(f"state.active==={tab} && {STILL}")
                        watch[n].ws.close()
                        watch[n] = watcher(app, url + path)
                    app.js("for(let i=0;i<150;i++)send('new')")
                    wait_for(lambda: app.js("state.tabs.length===152 && floeCurve.resting"), 40)
                    app.js(f"send({{select:{a}}})")
                    app.check(f"state.active==={a}")
                    cycle("152 tabs")
                    drawer = []
                    for _ in range(3):
                        for _ in range(2):
                            drawer += app.frames("cycleSidebar()")["dt"]
                    for ms in drawer:
                        note("sidebar frame", exe, ms)
                    assert not app.errors, app.errors[:1]
                    for page in watch:
                        page.ws.close()
                    app.close()
                finally:
                    app.cleanup()
                    forget_key(root)
    return out


def load(exes, rounds, url):
    out = {}
    note = lambda name, exe, ms: out.setdefault((name, exe), []).append(ms)
    for i in range(rounds):
        for exe in exes if i % 2 else exes[::-1]:
            with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
                root = Path(folder)
                app = App(exe, root, None)
                try:
                    app.attach()
                    app.js(WAIT)
                    visit(app, url + "/a")
                    page = Target(app.port, url + "/a")
                    for n in range(9):
                        cpu = app.host.cpu_times()
                        app.js(f"send({{go:'{url}/heavy-{n}'}})")
                        app.check(f"active().url.endsWith('/heavy-{n}') && active().title==='Heavy' && !active().loading")
                        wait_for(lambda: page.js("performance.getEntriesByType('navigation')[0].loadEventEnd>0"))
                        after = app.host.cpu_times()
                        nav, seen = page.js("[performance.getEntriesByType('navigation')[0].loadEventEnd,window.seen]")
                        assert seen == ASSETS, seen
                        if n:  # The first one starts the renderer.
                            note(f"load, {ASSETS} scripts", exe, nav)
                            note("host CPU per load", exe,
                                 1000 * (after.user + after.system - cpu.user - cpu.system))
                    page.ws.close()
                    app.close()
                finally:
                    app.cleanup()
                    forget_key(root)
    return out


def tree(app):
    total = 0.0
    for p in [app.host] + app.host.children(recursive=True):
        try:
            t = p.cpu_times()
            total += t.user + t.system
        except psutil.NoSuchProcess:
            pass
    return total


def idle(exes, rounds, url):
    out = {}
    note = lambda name, exe, ms: out.setdefault((name, exe), []).append(ms)
    for i in range(rounds):
        for exe in exes if i % 2 else exes[::-1]:
            with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
                root = Path(folder)
                app = App(exe, root, None)
                try:
                    app.attach()
                    visit(app, url + "/a")
                    time.sleep(4)
                    note("memory of all processes, 1 page (MiB)", exe, app.memory()[2])
                    note("memory of the host (MiB)", exe, app.memory()[1])
                    host, all_of = app.host.cpu_times(), tree(app)
                    time.sleep(12)
                    after = app.host.cpu_times()
                    note("idle CPU, host (% of a core)", exe,
                         (after.user + after.system - host.user - host.system) / 0.12)
                    note("idle CPU, all processes (% of a core)", exe, (tree(app) - all_of) / 0.12)
                    for n in "bc":
                        app.js("send('new')")
                        app.check("active().url==='about:blank'")
                        visit(app, f"{url}/{n}")
                    time.sleep(3)
                    note("memory of all processes, 3 pages (MiB)", exe, app.memory()[2])
                    app.close()
                finally:
                    app.cleanup()
                    forget_key(root)
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("part", choices=("startup", "tabs", "awake", "load", "idle"))
    parser.add_argument("--exe", action="append", required=True)
    parser.add_argument("--rounds", type=int, default=3)
    args = parser.parse_args()
    exes = [str(Path(exe).resolve()) for exe in args.exe]
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    began = time.perf_counter()
    out = globals()[args.part](exes, args.rounds, f"http://127.0.0.1:{server.server_port}")
    print(f"{args.part}, {args.rounds} rounds, {time.perf_counter() - began:.0f} s, "
          f"processor {psutil.cpu_percent(1):.0f}% busy afterwards")
    print("median [middle half] (n), in ms unless said, for", " | ".join(Path(e).name for e in exes))
    for name in dict.fromkeys(name for name, _ in out):
        cells = []
        for exe in exes:
            a = sorted(out.get((name, exe), []))
            low, _, high = statistics.quantiles(a, method="inclusive") if len(a) > 1 else a * 3
            cells.append(f"{statistics.median(a):8.2f} [{low:.2f}-{high:.2f}] ({len(a)})" if a else "-")
        print(f"{name:44}", " | ".join(cells))


if __name__ == "__main__":
    main()
