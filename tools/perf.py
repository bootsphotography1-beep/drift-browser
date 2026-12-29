"""Windows release host benchmark. Run with uv run --with websocket-client --with psutil --with pillow."""

import argparse
import base64
import contextlib
import http.server
import io
import itertools
import json
import os
import socket
import sqlite3
import statistics
import subprocess
import tempfile
import threading
import time
import urllib.request
from pathlib import Path

import psutil
import websocket

from fixtures import files as fixture_files

# site.html signs in with idp.html, which is on another host.
PAGES = Path(__file__).parent / "fixtures"
ICON = Path(__file__).parent.parent / "assets/sites/youtube.png"



FLAT = {
    "flat-dark": "<style>body{background:#0b1a2a;color:#cde}</style>",
    "flat-light": "<style>body{background:#f4efe6}</style>",
    "flat-none": "",
    "flat-scheme": "<meta name=color-scheme content=dark>",
}


class Fixture(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if fixture_files.serve(self):
            return
        if self.path == "/first-shield":
            # The parser requests this before the test driver attaches.
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b'<title>Local fixture</title><img src="https://pixel.doubleclick.net/first">')
            return
        if self.path in ("/site", "/idp"):
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write((PAGES / f"{self.path[1:]}.html").read_bytes())
            return
        if self.path.startswith("/media"):
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write((PAGES / "media.html").read_bytes())
            return
        if self.path in ("/login/school", "/login/work", "/account"):
            identity = self.headers.get("Cookie", "anonymous")
            self.send_response(200)
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Type", "text/html")
            if self.path.startswith("/login/"):
                name = self.path.split("/")[-1]
                self.send_header("Set-Cookie", f"user={name}; Path=/; Max-Age=3600")
            self.end_headers()
            self.wfile.write(f"<title>{identity}</title>".encode())
            return
        if self.path == "/icon.png":
            self.send_response(200)
            self.send_header("Content-Type", "image/png")
            self.end_headers()
            self.wfile.write(ICON.read_bytes())
            return
        if self.path == "/favicon.ico":
            self.send_error(404)
            return
        if "slow" in self.path:
            time.sleep(1.6)
        # Pages of one color, with and without a background of their own.
        flat = next((v for k, v in FLAT.items() if k in self.path), None)
        if flat is not None:
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(f"<title>Flat</title>{flat}<p>floe".encode())
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(
            (
                ("<link rel=icon href=/icon.png>" if "icon" in self.path else "")
                + "<title>Local fixture</title><style>body{background:repeating-linear-gradient("
                "35deg,#cbe9ff,#2171aa 70px,#fff 140px);height:200vh}</style>"
                "<h1>floe</h1>" + self.path
            ).encode()
        )

    def log_message(self, *args):
        pass


def wait_for(fn, timeout=10):
    until = time.monotonic() + timeout
    while time.monotonic() < until:
        if result := fn():
            return result
        time.sleep(0.012)
    raise TimeoutError(str(fn))


def sealed(path, *absent):
    data = path.read_bytes()
    assert data.startswith(b"FLOE\0\x01") and len(data) >= 46
    assert all(value.encode() not in data for value in absent)
    return data


class App:
    def __init__(self, exe, root, url, setup=False, port=None, keep=False, proxy=None):
        self.root = root
        settings = root / "floe"
        settings.mkdir(exist_ok=True)
        if not keep and not (settings / "profile.key-id").exists():
            (settings / "preferences.json").write_text(
                json.dumps({"onboarded": not setup, "sidebar_mode": "push", "glass": True})
            )
        self.port = port
        if port is None:
            with socket.socket() as s:
                s.bind(("127.0.0.1", 0))
                self.port = s.getsockname()[1]
        env = dict(
            os.environ,
            LOCALAPPDATA=str(root),
            APPDATA=str(root / "Roaming"),
            WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={self.port}",
            FLOE_DIAGNOSTICS="1",
            # Never the real folder.
            FLOE_DOWNLOADS=str(root / f"files-{root.name}"),
        )
        if proxy:
            env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] += f" --proxy-server={proxy}"
        # LOCALAPPDATA isolates this run. A process-wide WebView2 override
        # would force every container back into a single environment.
        env.pop("WEBVIEW2_USER_DATA_FOLDER", None)
        self.start = time.perf_counter()
        self.proc = subprocess.Popen(
            [exe] + ([url] if url else []), env=env, stderr=subprocess.PIPE
        )
        self.lines = []
        self.ready_ms = None

        def read_log():
            for raw in self.proc.stderr:
                # Diagnostics end in a tab and the time of day in ms.
                line = raw.decode(errors="replace").strip().split("\t")[0]
                if line == "floe: chrome ready":
                    self.ready_ms = round(1000 * (time.perf_counter() - self.start), 2)
                self.lines.append(line)

        self.reader = threading.Thread(target=read_log, daemon=True)
        self.reader.start()
        self.host = psutil.Process(self.proc.pid)
        self.errors = []
        self.seq = 0
        self.ws = None

    def attach(self):
        time.sleep(0.1)

        def target():
            if self.proc.poll() is not None:
                raise RuntimeError(self.lines[-8:])
            try:
                with urllib.request.urlopen(
                    f"http://127.0.0.1:{self.port}/json/list", timeout=2
                ) as f:
                    return next(
                        (
                            p["webSocketDebuggerUrl"]
                            for p in json.load(f)
                            if p["type"] == "page" and p["title"] == "floe"
                        ),
                        None,
                    )
            except OSError:
                return None

        self.link = wait_for(target, 30)
        self.ws = websocket.create_connection(
            self.link, suppress_origin=True, timeout=20
        )
        self.rpc("Runtime.enable")
        wait_for(lambda: self.js("typeof state === 'object' && !!state"))
        return round(1000 * (time.perf_counter() - self.start), 2)

    def look(self):
        """Be the window in front. The country stands still in any other one."""
        self.rpc("Emulation.setFocusEmulationEnabled", enabled=True)
        self.check("document.hasFocus()")

    def rpc(self, method, **params):
        self.seq += 1
        self.ws.send(json.dumps({"id": self.seq, "method": method, "params": params}))
        while True:
            response = json.loads(self.ws.recv())
            if response.get("method") == "Network.responseReceived" and hasattr(self, "responses"):
                reply = response["params"]["response"]
                self.responses[reply["url"]] = reply["status"]
            if response.get("method") == "Runtime.exceptionThrown":
                self.errors.append(response["params"]["exceptionDetails"])
            if response.get("id") == self.seq:
                return response["result"]

    def js(self, expression):
        r = self.rpc(
            "Runtime.evaluate",
            expression=expression,
            awaitPromise=True,
            returnByValue=True,
        )
        if "exceptionDetails" in r:
            raise RuntimeError(r["exceptionDetails"])
        return r["result"].get("value")

    def check(self, condition):
        try:
            wait_for(lambda: self.js(condition))
        except TimeoutError as error:
            raise TimeoutError(condition) from error

    def snap(self, name):
        data = self.rpc("Page.captureScreenshot")["data"]
        Path(name + ".png").write_bytes(base64.b64decode(data))

    def memory(self):
        procs = [self.host] + self.host.children(recursive=True)
        mem = []
        for p in procs:
            with contextlib.suppress(psutil.NoSuchProcess):
                mem.append(p.memory_info())
        return [
            round(n / 2**20, 2)
            for n in (
                mem[0].rss,
                mem[0].private,
                sum(m.private for m in mem),
                sum(m.rss for m in mem),
            )
        ]

    def frames(self, action):
        return self.js(
            """new Promise(resolve=>{
            let a=[],t=performance.now(),first,old=drawer.value,last=t;
            """
            + action
            + """;
            function sample(){
                const n=performance.now();
                a.push(n-last);last=n;
                if(first===undefined && old!==drawer.value)first=n-t;
                if(n-t<700 && (drawer.value!==drawer.target || room.value!==room.target || a.length<3))
                    return requestAnimationFrame(sample);
                resolve({first,dt:a,ms:n-t,w:main.w,open:drawer.value});
            }
            requestAnimationFrame(sample);
        })"""
        )

    def close(self, twice=False):
        t = time.perf_counter()
        self.js('send("closeWindow")' + (';send("closeWindow")' if twice else ""))
        self.ws.shutdown()
        self.ws = None
        assert self.proc.wait(15) == 0
        self.reader.join(3)
        return round(1000 * (time.perf_counter() - t), 2)

    def cleanup(self):
        if self.ws:
            self.ws.close()
        if self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait()


def summary(a):
    return {
        "n": len(a),
        "median": round(statistics.median(a), 2),
        "p95": round(sorted(a)[int(0.95 * (len(a) - 1))], 2),
        "max": round(max(a), 2),
    }


def bench(app, url, args):
    app.check("active().url.startsWith('http') && state.panes.length===1")
    time.sleep(2.4)
    baseline = app.js("typeof floeCurve==='undefined'")
    if baseline:
        app.js("railMode='wide';updateWidth()")
        time.sleep(0.8)
    print("idle MiB (host RSS/private, tree private/summed RSS)", app.memory())
    if not baseline:
        verify(app)
    hides, hovers, shows = [], [], []
    cpu = app.host.cpu_times()
    started = time.perf_counter()
    for i in range(args.loops):
        hide = app.frames("cycleSidebar()")
        if not i:
            print("first hide", hide)
        hides.extend(hide["dt"])
        assert hide["open"] == 0
        if not baseline:
            for yes in ("true", "false"):
                hover = app.frames(f"hovering={yes};updateWidth()")
                assert hover["w"] == hide["w"] and hover["open"] == int(
                    yes == "true"
                ), hover
                if yes == "true":
                    app.check("!!lastPeek && $('samples').children.length>0")
                if max(hover["dt"]) > 33:
                    print(
                        "long hover",
                        i,
                        yes,
                        round(max(hover["dt"]), 2),
                        hover["dt"].index(max(hover["dt"])),
                    )
                hovers.extend(hover["dt"])
        show = app.frames(
            "railMode='wide';updateWidth()" if baseline else "cycleSidebar()"
        )
        assert show["open"] == 1 and show["w"] < hide["w"]
        shows.extend(show["dt"])
    after = app.host.cpu_times()
    print(
        "host motion CPU % of one core",
        round(
            100
            * (after.user + after.system - cpu.user - cpu.system)
            / (time.perf_counter() - started),
            2,
        ),
    )
    print("show ms", summary(shows))
    print("hide ms", summary(hides))
    if hovers:
        print("hover ms", summary(hovers))
    assert not app.errors, app.errors
    print("after motion", app.memory())
    if args.stress:
        stress(app, url, args.rounds, args.soak)


def verify(app):
    # Order matches the 24 measured Laris Lite dimensions in the approved proof.
    actual = app.js("""(()=>{
      const rect=s=>document.querySelector(s).getBoundingClientRect(), style=s=>getComputedStyle(document.querySelector(s)),
        px=(s,key)=>parseFloat(style(s)[key]),row='.regular .tab',icon=row+' .mark',title=row+' .label';
      return [rect('.pane').x,rect('.pane').y,px('.pane','borderRadius'),rect(row).x,rect(row).width,
        rect(row).height,rect('.regular .tab:nth-child(2)').y-rect(row).y,px('.lit','borderRadius'),
        rect(icon).x-rect(row).x,rect(icon).width,rect(title).x-rect(icon).right,px(row,'fontSize'),px(row,'lineHeight'),
        px('#space','fontSize'),px('#space','lineHeight'),rect('#space span').x-rect('#space').x,px('#space','paddingTop'),
        px('#space','paddingBottom'),rect('#settings svg').width,rect('#foot').height,innerHeight-rect('#foot').bottom,
        rect('#back').width,rect('#field').height,px('#field','borderRadius')];
    })()""")
    expected = [
        256,
        8,
        14,
        12,
        232,
        36,
        38,
        8,
        10,
        16,
        10,
        14,
        20,
        12,
        16,
        36,
        16,
        6,
        16,
        36,
        12,
        32,
        40,
        8,
    ]
    assert all(abs(a - b) <= 0.1 for a, b in zip(actual, expected)), (actual, expected)
    assert app.js(
        "Object.keys(LUCIDE).length===45 && !scenic"
    )
    print("PASS sidebar 24 dimensions, 45 icons and no scenery", actual)


def stress(app, url, rounds, soak):
    j = app.js
    app.check("state.tabs.length===4 && state.active===1")
    j("for (const id of [2,3,4]) send({close:id})")
    app.check("state.tabs.length===1")
    start = time.perf_counter()
    peak = app.memory()
    samples, times = [], []

    def sample():
        current = app.memory()
        peak[:] = map(max, peak, current)
        return current

    for i in range(rounds):
        then = time.perf_counter()
        j("for(let i=0;i<16;i++) send('new')")
        app.check("state.tabs.length===17")
        sample()
        j("for(let i=0;i<16;i++) send('closeActive')")
        app.check("state.tabs.length===1 && state.active===1")
        times.append(1000 * (time.perf_counter() - then))
        # Each round creates fresh native pages. Confirm the model and actual
        # placement acknowledgement at 2, 3, 4 and back to one pane.
        for n in range(2, 5):
            j('send("new");send({go:' + json.dumps(f"{url}/{i}-{n}") + "})")
            app.check(f"state.tabs.length==={n} && active().title==='Local fixture'")
        ids = j("state.tabs.map(t=>t.id)")
        j("send({select:1})")
        app.check("state.active===1")
        for n, tab in enumerate(ids[1:], 2):
            j(f"send({{dropTab:{tab}}})")
            app.check(
                f"state.panes.length==={n} && !placing && JSON.parse(lastLayout).length==={n} && views.every(v=>still(...v.e))"
            )
        sample()
        j("send({select:1});send('split')")
        app.check(
            "state.panes.length===1 && state.active===1 && views.length===1 && !placing"
        )
        j("for(const id of " + json.dumps(ids[1:]) + ")send({close:id})")
        app.check("state.tabs.length===1 && goners.size===0 && !placing")
        assert not app.errors, app.errors[:1]
        samples.append(sample())
        print("round", i + 1, "MiB", samples[-1])
    print(
        "stress duration s",
        round(time.perf_counter() - start, 2),
        "16+16 burst ms",
        summary(times),
    )
    print("peak sampled MiB", peak)
    print("closed", 16 * rounds, "blank tabs and", 3 * rounds, "native tabs")
    assert j("cells.size===1 && views.length===1 && !placing && !goners.size")
    idle = [sample()]
    print("idle 0 s MiB", idle[0])
    for i in range(soak // 5):
        time.sleep(5)
        idle.append(sample())
        print("idle", 5 * (i + 1), "s MiB", idle[-1])
    print("idle delta MiB", [round(b - a, 2) for a, b in zip(idle[0], idle[-1])])
    assert not app.errors, app.errors[:1]
    assert j(
        "state.tabs.length===1 && state.panes.length===1 && !placing && !goners.size"
    )
    if soak >= 60:
        # Compare medians to suppress isolated working-set fluctuations.
        delta = [
            round(statistics.median(col[-5:]) - statistics.median(col[:5]), 2)
            for col in zip(*idle)
        ]
        print("idle last-five minus first-five medians MiB", delta)
        assert delta[0] < 10 and delta[1] < 5 and delta[2] < 32, (
            "sustained memory growth"
        )
    print("PASS stress")


def faces(app, selector):
    """The typefaces the engine really drew the words of an element with."""
    app.rpc("DOM.enable")
    app.rpc("CSS.enable")
    root = app.rpc("DOM.getDocument")["root"]["nodeId"]
    node = app.rpc("DOM.querySelector", nodeId=root, selector=selector)["nodeId"]
    assert node, selector
    fonts = app.rpc("CSS.getPlatformFontsForNode", nodeId=node)["fonts"]
    return sorted({f["familyName"] for f in fonts})


def reach_setup(app, watch="0"):
    """Skip the film and wait for the first page. `watch` runs before it comes in."""
    app.attach()
    app.look()
    app.check("film.playing || !!letterUI.node")
    app.check("film.on")
    app.js(watch)
    app.js("film.cut()")
    app.check("letterUI.open && letterUI.at===0")
    app.check("scenic && !!$('scenery').dataset.phase")


def key(app, name, code, text=""):
    app.rpc(
        "Input.dispatchKeyEvent",
        type="keyDown",
        key=name,
        windowsVirtualKeyCode=code,
        text=text,
    )
    app.rpc(
        "Input.dispatchKeyEvent", type="keyUp", key=name, windowsVirtualKeyCode=code
    )


def settings_ready(app):
    app.check(
        "active().url==='floe:settings' && settings.isConnected && "
        "settings.querySelector('.line')?.offsetHeight > 0 && floeCurve.resting && !wiping"
    )
    app.js("document.fonts.ready.then(()=>1)")


def click(app, selector):
    # Wait for a real hit target, including trays that scroll as they expand.
    point = """(async selector=>{
      const b=document.querySelector(selector);
      if(!b || b.closest('.more')?.getAnimations().length) return null;
      const r=b.getBoundingClientRect();
      await new Promise(requestAnimationFrame);
      const s=b.getBoundingClientRect(), x=s.x+s.width/2, y=s.y+s.height/2;
      return r.x===s.x && r.y===s.y && b.contains(document.elementFromPoint(x,y)) ? [x,y] : null;
    })"""
    try:
        x, y = wait_for(lambda: app.js(f"{point}({json.dumps(selector)})"))
    except TimeoutError as error:
        raise TimeoutError(selector) from error
    for kind in ("mousePressed", "mouseReleased"):
        app.rpc(
            "Input.dispatchMouseEvent",
            type=kind,
            x=x,
            y=y,
            button="left",
            clickCount=1,
        )


# Every word of the setup, frame by frame: how much of it is seen, with the
# opacity of everything around it. A word that comes or goes in a single frame
# is a pop. Time is the clock that animations run on, so a late frame is not
# taken for one. The title of the film is brushed in, so it is left out.
WORDS = """(()=>{
  const SEEN='#letter,#title,#skip',pops=[];let before=new Map(),last=0,frames=0;
  const look=n=>{let o=1,brushed=false;for(let e=n.parentElement;e&&e!==document.body;e=e.parentElement){
    const s=getComputedStyle(e);if(s.maskImage&&s.maskImage!=='none')brushed=true;
    if(s.display==='none'||(e===n.parentElement&&s.visibility==='hidden'))return[0,brushed];o*=+s.opacity}
    return[o<.01?0:o,brushed]};
  (function scan(){
    const now=document.timeline.currentTime,dt=now-last,words=new Map();last=now;frames++;
    for(const root of document.querySelectorAll(SEEN)){const w=document.createTreeWalker(root,4);
      for(let n;n=w.nextNode();){const t=n.data.trim();if(!t)continue;const [o,b]=look(n),old=words.get(t);
        words.set(t,[Math.max(o,old?.[0]||0),b||!!old?.[1]])}}
    if(frames>1)for(const t of new Set([...words.keys(),...before.keys()])){
      const [a,m]=before.get(t)||[0,false],[b,k]=words.get(t)||[0,false];
      if(!m&&!k&&Math.abs(b-a)>Math.max(.34,.02*dt))pops.push([t.slice(0,48),+a.toFixed(2),+b.toFixed(2),Math.round(dt)])}
    before=words;window.words={frames,pops};if(!window.wordsDone)requestAnimationFrame(scan)})()})();0"""


# Follows a sentence whose word is swapped, frame by frame. Nothing in it may
# move up or down, and there is never more than one copy of the old word.
SWAPPED = """(page=>new Promise(done=>{
  const h=document.querySelector(`#say-${page}`),w=h.querySelector('.w'),box=w.getBoundingClientRect();
  const seen={up:0,copies:0,tall:new Set(),words:new Set(),dim:1,tail:[]},t0=performance.now();
  (function look(){
    const all=[...document.querySelectorAll('#letter .ghosted')].filter(n=>h.contains(n));
    seen.copies=Math.max(seen.copies,all.length);
    for(const n of [w,...all]){const r=n.getBoundingClientRect();
      seen.up=Math.max(seen.up,Math.abs(r.y+r.height/2-box.y-box.height/2));seen.words.add(n.textContent)}
    seen.tall.add(h.offsetHeight);seen.dim=Math.min(seen.dim,+getComputedStyle(w).opacity);
    seen.tail.push(+h.querySelector('.tail').getBoundingClientRect().x.toFixed(1));
    if(performance.now()-t0<700)return requestAnimationFrame(look);
    done({...seen,tall:[...seen.tall],words:[...seen.words],left:document.querySelectorAll('#letter .ghosted').length})})();
}))"""


def swap(app, page, choose, words):
    """Pick another value and check how its word comes in."""
    seen = app.js(f"(()=>{{const seen={SWAPPED}('{page}');{choose};return seen}})()")
    assert seen["up"] < 0.6 and seen["copies"] == 1 and seen["left"] == 0, seen
    assert len(seen["tall"]) == 1 and seen["dim"] < 0.4, seen
    assert sorted(seen["words"]) == sorted(words), seen
    steps = [abs(b - a) for a, b in zip(seen["tail"], seen["tail"][1:])]
    travel = abs(seen["tail"][-1] - seen["tail"][0])
    assert travel < 4 or max(steps) < 0.6 * travel, seen["tail"]


# Follows a turn frame by frame: how much of every page and of its glass is seen.
TURN = """new Promise(done=>{const seen=[],frames=[],sheet=document.querySelector('#letter .sheet'),t0=document.timeline.currentTime;let last=performance.now(),begun=false;
  (function f(){requestAnimationFrame(()=>{const now=performance.now();frames.push(now-last);last=now;begun||=letterUI.turning;
    if(begun){const r=sheet.getBoundingClientRect();
      seen.push({t:document.timeline.currentTime,glass:+getComputedStyle(sheet).getPropertyValue('--on')*(sheet.style.visibility!=='hidden'),
        at:[r.x,r.y,r.width,r.height].join(),still:[...document.querySelectorAll('#letter .pg')].every(p=>getComputedStyle(p).transform==='none'),
        pages:[...document.querySelectorAll('#letter .pg')].map(p=>getComputedStyle(p).visibility==='hidden'?0:+getComputedStyle(p).opacity)})}
    if((begun&&!letterUI.turning)||frames.length>900)done({frames,seen});else f()})})()})"""


def setup(exe, url):
    """The first page, calm turns, four choices seen in the country, and the last page."""
    from PIL import ImageChops, ImageStat

    turns = []

    def turn(app, act, to, still=False):
        """Act like a person, then look at every frame until the page has settled."""
        was = app.js("letterUI.at")
        app.js(f"window.turned={TURN};0")
        act()
        out = app.js("turned")
        seen, frames = out["seen"], out["frames"]
        app.check(f"letterUI.at==={to} && !letterUI.turning")
        assert app.js(
            "[...document.querySelectorAll('#letter .pg')].filter(p=>getComputedStyle(p).visibility==='visible').length===1"
        )
        # One question is gone before the next one comes, and nothing moves.
        both = [x["pages"] for x in seen if sum(o > 0.01 for o in x["pages"]) > 1]
        assert not both, both[:3]
        assert len({x["at"] for x in seen}) == 1 and all(x["still"] for x in seen)
        assert not app.js("document.querySelector('#leaves,#gale')")
        leaves, comes = ([x["pages"][k] for x in seen] for k in (was, to))
        assert all(b <= a + 0.001 for a, b in zip(leaves, leaves[1:])), leaves
        assert all(b >= a - 0.001 for a, b in zip(comes, comes[1:])), comes
        took = seen[-1]["t"] - seen[0]["t"]
        if still:
            assert took < 420, took
        else:
            assert 1000 < took < 1500, took
            if to != 4 and was != 4:
                assert min(x["glass"] for x in seen) == 1, "the card stays"
            # Slow, quick, slow: a third of the way in, little of it has happened.
            start = next(x["t"] for x, o in zip(seen, comes) if o > 0.002)
            early = [o for x, o in zip(seen, comes) if x["t"] - start < 130]
            assert max(early) < 0.25, early
        print("  to page", to, "in", round(took), "ms, slowest frames ms", [round(x) for x in sorted(frames[1:])[-3:]])
        turns.extend(frames[1:])

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None, setup=True)
        try:
            reach_setup(app, WORDS)
            app.check("document.querySelector('.setup-import').hidden")
            j = app.js
            assert j("document.querySelector('#say-place').innerText").startswith("I look out on")
            drawn = faces(app, "#say-place")
            assert drawn and all(x.startswith("Junicode") for x in drawn), drawn
            assert j("film.paper") <= 0.07, j("film.paper")
            assert j("document.activeElement.matches('#letter .scenes [aria-checked=true]')")
            time.sleep(1)
            app.check("[...document.querySelectorAll('#letter .scenes canvas')].filter(c=>c.classList.contains('there')).length===4")
            print("PASS setup starts with the place, in front of the country itself")

            # What is picked is there at once, behind the card, and fades in.
            kept = Path(folder) / "floe/preferences.json"
            for place, name in (("bamboo", "Bamboo Mist"), ("alpine", "Alpine Snow"), ("coast", "Coastal Tide"), ("sakura", "Sakura")):
                before = shot(app)
                click(app, f"#letter [data-k=scene][data-v={place}]")
                app.check(f"$('scenery').dataset.place==='{place}' && state.prefs.scene==='{place}'")
                app.check("$('scenery').classList.contains('living') && !document.querySelector('.sky-was').width")
                assert j("document.querySelector('#say-place').textContent") == f"I look out on{name}."
                sealed(kept, '"scene"')
                time.sleep(0.6)
                part = (560, 60, 1180, 760)
                change = sum(ImageStat.Stat(ImageChops.difference(before.crop(part), shot(app).crop(part))).mean)
                assert change > 30, (place, change)
            print("PASS four places, each seen behind the card as soon as it is picked")

            # In a dark window the old place stays dark while it goes.
            j("choose('appearance','dark');daylight.preview(840);0")
            app.check("isNight() && daylight.now.minute===840")
            time.sleep(0.8)
            sky_ = lambda: ImageStat.Stat(shot(app).crop((560, 60, 1180, 760)).convert("L")).mean[0]
            before = sky_()
            j("document.querySelector('#letter [data-v=coast]').click();window.held=new Promise(done=>(function f(){const w=document.querySelector('.sky-was'),a=w.getAnimations()[0];a?(a.pause(),a.currentTime=0,done()):requestAnimationFrame(f)})());held")
            assert abs(sky_() - before) < 4, (before, sky_())
            j("document.querySelector('.sky-was').getAnimations()[0].play();choose('scene','sakura');choose('appearance','system');daylight.preview(null);0")
            app.check("$('scenery').dataset.place==='sakura' && !document.querySelector('.sky-was').width")
            print("PASS the last place leaves without a flash")

            # Rows line up from one question to the next, and corners share a center.
            lines = j("""(()=>{const box=s=>[...document.querySelectorAll(s)].map(n=>n.getBoundingClientRect()),r=s=>parseFloat(getComputedStyle(document.querySelector(s)).borderRadius),
              all=box('#letter .rows .opt'),first=box('#letter .rows .opt>:first-child'),sheet=box('#letter .sheet')[0];
              return {left:new Set(all.map(b=>b.x)).size,right:new Set(all.map(b=>b.right)).size,art:new Set(first.map(b=>b.x)).size,
                outer:r('#letter .sheet')-(all[0].x-sheet.x)-r('#letter .opt'),inner:r('#letter .opt')-(first[0].x-all[0].x)/1.5-r('#letter .scenes canvas'),
                top:new Set(box('#letter .rows').map(b=>b.y)).size}})()""")
            assert lines == {"left": 1, "right": 1, "art": 1, "outer": 0, "inner": 0, "top": 1}, lines
            print("PASS every row in one column, with corners inside corners")

            turn(app, lambda: click(app, "#letter .next"), 1)
            assert j("document.activeElement.matches('#letter .inks [aria-checked=true]')")
            named = (
                "[...document.querySelectorAll('.inks .opt')].every(o=>!/[a-zō]/i.test(o.innerText)"
                " && o.querySelector('.sw').offsetWidth>0 && /, /.test(o.ariaLabel))"
            )
            assert j(
                "document.querySelectorAll('#letter .inks .opt').length===6 && " + named
            )
            for ink, kanji in zip(
                ("asagi", "rokusho", "bengara", "shikon", "sumi", "gunjo"),
                ("浅葱", "緑青", "弁柄", "紫根", "墨", "群青"),
            ):
                was = j("document.querySelector('#say-ink .w').textContent")
                j("document.querySelector('#letter .inks').addEventListener('click',"
                  f"()=>window.inkFrames={SWAPPED}('ink'),{{once:true,capture:true}});0")
                click(app, f"#letter [data-k=theme][data-v={ink}]")
                app.check(f"state.prefs.theme==='{ink}' && !wiping")
                seen = j("inkFrames")
                assert seen["up"] == 0 and seen["dim"] < 0.4, seen
                assert seen["copies"] == 1 and seen["left"] == 0, seen
                assert seen["words"] == [was, kanji], seen
                assert j("document.querySelector('#say-ink').textContent") == f"I write in{kanji}."
                print("PASS", ink, kanji, "vertical displacement", seen["up"], "px")
            j("choose('theme','asagi')")
            app.check("state.prefs.theme==='asagi'")
            time.sleep(0.6)
            # An answer to an earlier choice does not bring the old word back.
            j("""(()=>{const old=structuredClone(state),w=document.querySelector('#say-ink .w');window.flips=[];
              new MutationObserver(()=>flips.push(w.textContent)).observe(w,{childList:true});
              choose('theme','gunjo');render(old)})()""")
            app.check("state.prefs.theme==='gunjo'")
            assert j("flips") == [j("THEMES.gunjo.kanji")], j("flips")
            time.sleep(0.6)
            # Not even when that earlier choice is the same as the newest one.
            # The answers are the real ones, held back and given one at a time.
            j("""(async()=>{const now=render,held=[],rest=ms=>new Promise(r=>setTimeout(r,ms));
              render=s=>held.push(s);
              for(const t of ['rokusho','gunjo','rokusho'])choose('theme',t),await rest(150);
              flips.length=0;render=now;
              for(const s of held)render(s),await rest(30);
              window.answers=held.map(s=>s.prefs.theme).join()})()""")
            app.check("window.answers")
            assert j("answers") == "rokusho,gunjo,rokusho", j("answers")
            assert j("prefs.theme==='rokusho'") and not j("flips"), j("flips")
            time.sleep(0.6)
            j("choose('theme','asagi')")
            app.check("state.prefs.theme==='asagi'")
            time.sleep(0.6)
            # The blossom has five petals. Every page lights more, the last one all.
            petals = "[...document.querySelectorAll('#letter .steps .blossom path')].map(p=>+p.matches('.on'))"
            assert j(petals) == [1, 1, 0, 0, 0], j(petals)
            turn(app, lambda: key(app, "Enter", 13, "\r"), 2)
            assert j(petals) == [1, 1, 1, 0, 0], j(petals)
            swap(app, "tabs", "choose('tabs','top')", ["at the side", "along the top"])
            swap(app, "tabs", "choose('tabs','side')", ["at the side", "along the top"])
            print("PASS words change in place, with nothing moving up or down")
            for value, test in [("top", "TOP()"), ("side", "!TOP()")]:
                click(app, f"#letter [data-k=tabs][data-v={value}]")
                app.check(test)
            turn(app, lambda: click(app, "#letter .back"), 1)
            turn(app, lambda: click(app, "#letter .next"), 2)
            # Whoever changes their mind half way sees no jump either.
            j(f"window.turned={TURN};0")
            click(app, "#letter .next")
            time.sleep(0.25)
            j("letterUI.turn(1);0")
            time.sleep(0.2)
            j("letterUI.turn(3);0")
            seen = j("turned")["seen"]
            for a, b in zip(seen, seen[1:]):
                step = max(abs(p - q) for p, q in zip(a["pages"], b["pages"]))
                assert step < max(0.1, 0.006 * (b["t"] - a["t"])), (a, b)
                assert sum(o > 0.01 for o in b["pages"]) < 2, b
            app.check("letterUI.at===3 && !letterUI.turning")
            print("PASS turned three times in half a second, with no jump")
            assert j(petals) == [1, 1, 1, 1, 0], j(petals)
            app.check("document.activeElement.matches('#letter .clarity input')")
            key(app, "ArrowRight", 39)
            app.check(
                "state.prefs.clarity===51 && settings.querySelector('.clarity input').value==='51'"
            )
            for value, word in ((0, "clear"), (100, "frosted"), (51, "51% frosted")):
                j(f"choose('clarity',{value})")
                app.check(f"state.prefs.clarity==={value}")
                app.check(f"document.querySelector('#say-clarity').textContent==='My glass is{word}.'")
            turn(app, lambda: click(app, "#letter .next"), 4)
            assert j(petals) == [1, 1, 1, 1, 1], j(petals)
            assert j(
                "[...new Set([...document.querySelectorAll('#letter [data-k]')].map(n=>n.dataset.k))].join()==='scene,theme,tabs'"
            )
            assert j("document.activeElement.matches('#letter .go input')")
            assert not j("/take me to/i.test(document.body.innerText)")
            print(
                "PASS place, ink, tabs and glass clarity, five petals, Back; one page out before the next on every turn"
            )
            print("page turn ms", summary(turns))

            app.rpc("Input.insertText", text="ftp://nowhere")
            key(app, "Enter", 13, "\r")
            app.check("!!document.querySelector('#go-hint.bad') && state.setup")
            time.sleep(0.5)
            words = j("window.wordsDone=true,words")
            # The setup asks nothing of the network. All of it is in the page.
            asked = j("performance.getEntriesByType('resource').map(r=>r.name).filter(n=>!n.startsWith('data:'))")
            assert not asked, asked
            assert words["frames"] > 200 and not words["pops"], words
            print("PASS no word of the setup appears or leaves at once:", words["frames"], "frames")
            j("document.querySelector('#letter .go input').select()")
            app.rpc("Input.insertText", text=url)
            key(app, "Enter", 13, "\r")
            app.check(
                "!state.setup && active().title==='Local fixture' && !letterUI.node"
            )
            assert j("state.prefs.theme==='asagi' && state.prefs.search==='google'")
            print("PASS last page: wrong address stays, right address opens")
            assert not app.errors, app.errors[:1]
        finally:
            app.cleanup()


def calm(exe, url):
    """The pointer is felt, everything stops when nobody looks, and nothing moves with reduced motion."""

    drawn = (
        "window.wiped=0;for(const k of ['clearRect'])if(!window.old_){window.old_=CanvasRenderingContext2D.prototype[k];"
        "CanvasRenderingContext2D.prototype[k]=function(...a){wiped++;return old_.apply(this,a)}};0"
    )
    leans = (
        "Object.fromEntries(['land','fog','tree','cloud','light'].map(k=>[k,document.querySelector('.sky-'+k)])"
        ".map(([k,n])=>[k,k==='light'?+n.style.opacity:Math.hypot(...(n.style.translate||'0').split(' ').map(parseFloat))]))"
    )
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None, setup=True)
        j = app.js
        try:
            reach_setup(app)
            app.check("$('scenery').classList.contains('living')")
            time.sleep(1)
            app.rpc("Input.dispatchMouseEvent", type="mouseMoved", x=1150, y=700)
            time.sleep(0.06)
            soon = j(leans)
            time.sleep(1.4)
            there = j(leans)
            assert there["cloud"] < there["land"] < there["fog"] < there["tree"] < 26, there
            assert soon["tree"] < 0.6 * there["tree"] and there["light"] > 0.9, (soon, there)
            print("PASS layers lean by depth, damped:", {k: round(v, 1) for k, v in there.items()})
            j("root.dispatchEvent(new PointerEvent('pointerleave'));0")
            time.sleep(1.6)
            assert max(j(leans).values()) < 0.3, j(leans)
            print("PASS everything returns when the pointer has left")

            j(drawn)
            time.sleep(1)
            assert 15 < j("wiped") < 45, j("wiped")
            # Another window comes to the front: the wind dies down, then nothing is drawn.
            j("dispatchEvent(new Event('blur'));0")
            app.check("!$('scenery').classList.contains('living')")
            j(drawn)
            time.sleep(1)
            app.rpc("Input.dispatchMouseEvent", type="mouseMoved", x=300, y=300)
            time.sleep(0.4)
            assert j("wiped") == 0 and max(j(leans).values()) < 0.3, (j("wiped"), j(leans))
            j("dispatchEvent(new Event('focus'));0")
            app.check("$('scenery').classList.contains('living')")
            j(drawn)
            time.sleep(0.6)
            assert j("wiped") > 8
            j("Object.defineProperty(document,'hidden',{get:()=>true,configurable:true});document.dispatchEvent(new Event('visibilitychange'));0")
            j(drawn)
            time.sleep(0.6)
            assert j("wiped") == 0 and not j("$('scenery').classList.contains('living')")
            j("delete document.hidden;document.dispatchEvent(new Event('visibilitychange'));0")
            app.check("$('scenery').classList.contains('living')")
            print("PASS nothing is drawn in a hidden window or behind another one")

            app.rpc("Emulation.setEmulatedMedia", features=[{"name": "prefers-reduced-motion", "value": "reduce"}])
            app.check("reduced() && !$('scenery').classList.contains('living')")
            j(drawn)
            app.rpc("Input.dispatchMouseEvent", type="mouseMoved", x=1100, y=200)
            time.sleep(0.5)
            assert j("wiped") == 0 and max(j(leans).values()) < 0.3
            begun = j("""(async()=>{const t=performance.now(),dim=[];letterUI.turn(1);
              while(letterUI.turning){dim.push([...document.querySelectorAll('#letter .pg')].filter(p=>p.style.visibility!=='hidden'&&+getComputedStyle(p).opacity>.01).length);await new Promise(requestAnimationFrame)}
              return [performance.now()-t,Math.max(...dim)]})()""")
            assert begun[0] < 420 and begun[1] <= 1, begun
            print("PASS reduced motion: no lean, no clock, a short fade of", round(begun[0]), "ms")
            assert not app.errors, app.errors[:1]
        finally:
            app.cleanup()


def handoff(exe, url):
    """Measure the first blank tab, including the whole 820 ms field morph."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None, setup=True)
        try:
            reach_setup(app)
            for page in (1, 2, 3, 4):
                click(app, "#letter .next")
                app.check(f"letterUI.at==={page} && !letterUI.turning")
            app.check("document.activeElement.matches('#letter .go input')")
            field = app.js("JSON.stringify(document.querySelector('#letter .slip').getBoundingClientRect())")
            frames = app.js("""new Promise(done=>{
              const frames=[],start=performance.now();
              let last=start;
              document.querySelector('#letter .next').click();
              function sample(){
                const now=performance.now();
                frames.push(now-last); last=now;
                if(now-start<2100) requestAnimationFrame(sample);
                else done(frames);
              }
              requestAnimationFrame(sample);
            })""")
            app.check(
                "!state.setup && active().url==='about:blank' && !letterUI.node && !!document.querySelector('.start form')"
            )
            print("first blank handoff ms", summary(frames))
            app.check("floeCurve.resting && !document.querySelector('.start').getAnimations({subtree:true}).length")
            a, b = json.loads(field), json.loads(
                app.js("JSON.stringify(document.querySelector('.start form').getBoundingClientRect())")
            )
            # Same slab, same height. It has only moved over with the page.
            assert abs(a["y"] - b["y"]) < 1 and a["height"] == b["height"] and a["width"] == b["width"], (a, b)
            assert not app.js("/take me to/i.test(document.body.innerText)")
            print("PASS the field of the last page becomes the field of the new tab")
            assert not app.errors, app.errors[:1]
        finally:
            app.cleanup()


def icons(exe, url):
    """Real tabs: a site with an icon, one without, and both after a restart."""
    bare = url.replace("127.0.0.1", "localhost")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        for run in ("first", "restored"):
            app = App(exe, Path(folder), None)
            try:
                app.attach()
                j = app.js
                if run == "first":
                    j("send({select:1})")
                    j("send({go:" + json.dumps(url + "-icon") + "})")
                    app.check("active().title==='Local fixture'")
                    j("send('new')")
                    app.check("active().url==='about:blank'")
                    j("send({go:" + json.dumps(bare) + "})")
                    app.check("active().title==='Local fixture'")
                app.check(
                    "state.tabs.some(t=>t.url.endsWith('-icon') && siteIcons.has(t.icon))"
                )
                app.check("!document.querySelector('.mark .sk')")
                kinds = j(
                    "Object.fromEntries([...document.querySelectorAll('.regular .tab')].map(t=>"
                    "[t.querySelector('.label').textContent+'|'+(t.querySelector('.mark').dataset.icon||''),"
                    "t.querySelector('.mark img')?.naturalWidth||t.querySelector('.mark').firstElementChild.tagName]))"
                )
                print(run, kinds)
                assert j(
                    "state.tabs.filter(t=>t.url.includes('localhost')).every(t=>!t.icon) && "
                    "[...document.querySelectorAll('.mark[data-icon=none] svg')].length>=1"
                )
                assert (
                    sum(isinstance(v, int) and v >= 16 for v in kinds.values()) >= 4
                ), kinds
                assert not app.errors, app.errors[:1]
                app.close()
            finally:
                app.cleanup()
    print("PASS own icon, globe without one, and both after a restart")


@contextlib.contextmanager
def search_palette(app):
    app.js('send("palette")')

    def palette():
        with urllib.request.urlopen(
            f"http://127.0.0.1:{app.port}/json/list"
        ) as response:
            return next(
                (
                    x["webSocketDebuggerUrl"]
                    for x in json.load(response)
                    if x["title"] == "floe" and x["webSocketDebuggerUrl"] != app.link
                ),
                None,
            )

    link = wait_for(palette)
    primary = app.ws
    app.ws = websocket.create_connection(link, suppress_origin=True, timeout=5)
    app.check(
        "typeof mode!=='undefined' && mode==='commands' && address===document.activeElement"
    )
    try:
        yield
    finally:
        app.ws.shutdown()
        app.ws = primary


def minimized(exe, url):
    """Nothing is drawn in a minimized window, and all of it comes back."""
    import ctypes

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), url)
        try:
            app.attach()
            app.check("active().title==='Local fixture' && !active().loading && !active().fresh")
            page = Target(app.port, url)
            page.js(
                "document.body.insertAdjacentHTML('beforeend','<input id=q>');"
                "q.focus();q.value='kept';window.n=0;(function f(){n++;requestAnimationFrame(f)})()"
            )
            window = windows_of(app)["floe"]

            def frames():
                before = page.js("n")
                time.sleep(0.5)
                return page.js("n") - before

            def show(how, seen):
                ctypes.windll.user32.ShowWindow(ctypes.c_void_p(window), how)
                app.check(f"document.visibilityState==='{seen}'")
                wait_for(lambda: page.js("document.visibilityState") == seen)

            wait_for(lambda: frames() > 5)
            show(6, "hidden")  # SW_MINIMIZE
            assert frames() == 0
            show(9, "visible")  # SW_RESTORE
            wait_for(lambda: frames() > 5)
            assert page.js("document.activeElement===q && q.value") == "kept"
            assert not app.errors, app.errors[:1]
            page.ws.close()
            app.close()
            print("PASS minimized pages and chrome stop drawing, focus and input return")
        finally:
            app.cleanup()


def autocomplete(exe, url):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root = Path(folder)
        history = root / "floe" / "history.json"
        history.parent.mkdir()
        # No remote engine is contacted. Use a saved search and an actual
        # HTTP visit so the same query exercises both paths.
        term = "fixture search"

        def entry(value):
            return {"value": value, "title": "", "last": 1, "visits": 1}

        history.write_text(
            json.dumps(
                {
                    "pages": [entry(f"https://example.test/{i}") for i in range(1499)],
                    "searches": [entry(term)]
                    + [entry(f"query {i}") for i in range(249)],
                }
            )
        )
        app = App(exe, root, url)
        try:
            app.attach()
            j = app.js
            app.check("active().title==='Local fixture' && !active().loading")
            sealed(history, term, url)
            j('send("closeAll")')
            app.check("state.tabs.length===1 && active().url==='about:blank'")
            j("focusStart()")
            app.check(
                "document.activeElement.matches('.start input') && floeCurve.resting"
            )
            j("""(() => {
                window.lookupTimes = [];
                let start;
                document.activeElement.addEventListener("input", () => {
                    start = performance.now();
                }, true);
                const observer = new MutationObserver(() => {
                    lookupTimes.push(performance.now() - start);
                    if (lookupTimes.length === 4) observer.disconnect();
                });
                // A row can take over another hit without being replaced.
                observer.observe($("results"), {childList:true, subtree:true});
            })()""")
            for n, letter in enumerate("fixt", 1):
                app.rpc("Input.insertText", text=letter)
                app.check(f"lookupTimes.length==={n}")
            print(
                "Input to list update in ms, 1500 URLs and 250 searches",
                j("lookupTimes"),
            )
            app.check("editor?.ariaExpanded==='true' && rows.length===3")
            assert j("rows[0][3]") == url
            assert j("rows[1][3]") == term
            app.check("getComputedStyle($('results')).opacity==='1'")
            app.snap("target/autocomplete-start")
            key(app, "ArrowDown", 40)
            key(app, "ArrowDown", 40)
            assert j("editor.getAttribute('aria-activedescendant')==='result-1'")
            key(app, "Tab", 9)
            assert j("editor.value") == term
            key(app, "Escape", 27)
            assert j(
                "$('menu').inert && document.activeElement.matches('.start input')"
            )
            j("document.activeElement.select()")
            app.rpc("Input.insertText", text="loc")
            app.check("rows[0]?.[0]==='Local fixture'")
            key(app, "ArrowDown", 40)
            key(app, "ArrowDown", 40)
            key(app, "ArrowUp", 38)
            key(app, "Enter", 13, "\r")
            app.check("active().title==='Local fixture' && !active().loading")
            assert j("active().url") == url
            print("PASS New Tab history, saved search, Tab, Escape, arrows and Enter")

            page = j("state.active")
            j('send({pin:state.active});send("new")')
            app.check("active().url==='about:blank' && floeCurve.resting")
            click(app, "#address")
            app.rpc("Input.insertText", text="fixt")
            app.check("rows[0]?.[2]==='Switch to tab' && editor===address")
            app.check("getComputedStyle($('results')).opacity==='1'")
            app.snap("target/autocomplete-sidebar")
            click(app, "#result-0")
            app.check(f"state.active==={page} && active().pinned && $('menu').inert")
            print("PASS sidebar click switched to the existing pinned tab")

            j('send("new")')
            app.check("active().url==='about:blank'")
            with search_palette(app):
                app.rpc("Input.insertText", text="fixt")
                app.check("rows[0]?.[2]==='Switch to tab' && index===0")
                app.check("getComputedStyle(document.body).opacity==='1'")
                app.snap("target/autocomplete-palette")
                key(app, "Tab", 9)
                assert j("address.value") == url
                key(app, "Enter", 13, "\r")
            app.check(f"state.active==={page}")
            print("PASS palette Tab and Enter switch tabs")

            click(app, "#address")
            j("address.select()")
            app.rpc("Input.insertText", text="fixt")
            app.check("rows.length===3")
            j('send({addWorkspace:["Test",null]})')
            app.check("state.spaces.length===2 && active().url==='about:blank' && $('menu').inert")
            assert j("!$('results').childElementCount")
            j("focusStart()")
            app.rpc("Input.insertText", text="fixt")
            app.check("editor?.ariaExpanded==='true' && rows.length===1")
            assert j("rows[0][1].go==='fixt'")
            assert not app.errors, app.errors[:1]
            print("PASS workspace switch hides previous URLs, searches and tabs")
            app.close()
        finally:
            app.cleanup()


def ui(exe, url):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None, setup=True)
        try:
            reach_setup(app)
            j = app.js
            app.snap("target/letter")
            j(
                "choose('appearance','light');choose('glass','0');choose('sidebar_mode','push')"
            )
            app.check("prefs.appearance==='light' && !prefs.glass && !glass")
            j("letterUI.turn(4)")
            app.check("letterUI.at===4 && !letterUI.turning")
            j('document.querySelector("#letter .next").click()')
            app.check(
                '!state.setup && scenic && document.activeElement.matches(".start input") && drawer.value===1'
            )
            time.sleep(0.8)
            verify_blank = j(
                'getComputedStyle($("scenery")).opacity==="1" && !!$("scenery").dataset.phase'
            )
            assert verify_blank
            assert j(
                "[...document.querySelectorAll('.pane,#edge,body,html')].every(n=>{const s=getComputedStyle(n);"
                "return s.borderTopWidth==='0px' && s.outlineStyle==='none'})"
            )
            assert j(
                "state.prefs.search==='google' && document.querySelector('.start input').placeholder.includes('Google')"
            )
            assert j('getComputedStyle($("mat-side")).backdropFilter==="none"')
            print(
                "PASS intro skip, setup, solid material, appearance, blank focus, no outline around the window"
            )
            j("send('settings')")
            settings_ready(app)
            drawn = {
                x: faces(app, x)
                for x in (
                    ".tab.active .label",
                    ".set h1",
                    ".set [data-row=font] .name",
                    ".set [data-face=plain]",
                )
            }
            assert all(
                len(v) == 1 and v[0].startswith("Segoe UI") for v in drawn.values()
            ), drawn
            assert j("prefs.font==='plain'")
            app.check("document.fonts.size>=6")
            for k, name in (
                ("work", "Work Sans"),
                ("book", "Literata"),
                ("pencil", "Klee One"),
            ):
                j(f"choose('font','{k}')")
                app.check(f"state.prefs.font==='{k}' && root.dataset.font==='{k}'")
                app.js("document.fonts.ready.then(()=>1)")
                got = faces(app, ".tab.active .label")
                assert len(got) == 1 and got[0].startswith(name), got
            j("choose('font','plain')")
            app.check("state.prefs.font==='plain'")
            print("PASS system typeface by default, three others on request:", drawn)
            assert j(
                "document.querySelectorAll('.set .inks .opt').length===6 && "
                "[...document.querySelectorAll('.set .inks .opt')].every(o=>!/[a-zō]/i.test(o.innerText) && !!o.ariaLabel)"
            )
            j("""document.querySelector(".set [data-k=glass][data-v='1']").click()""")
            app.check("state.prefs.glass && glass")
            j('send("closeActive")')
            # Closing settings can select a neighbour. Explicitly return to the start page.
            j("send({select:1})")
            app.check("active().id===1 && scenic")
            for i in (2, 3, 4):
                j(f"send({{pin:{i}}})")
            app.check("state.tabs.filter(t=>t.pinned).length===3 && floeCurve.resting")
            time.sleep(0.75)
            app.snap("target/blank")
            assert j('document.querySelector(".pinned .tab").offsetHeight===44')
            assert j(
                'document.elementFromPoint(...["x","y"].map(k=>$("toggle").getBoundingClientRect()[k]+12)).closest("button").id==="toggle"'
            )
            j(
                """window.fadeLog=[]; $("scenery").addEventListener("transitionend",e=>fadeLog.push(e.elapsedTime));
                 document.querySelector(".start input").value="""
                + json.dumps(url)
                + """;document.querySelector(".start form").requestSubmit()"""
            )
            app.check(
                "active().title==='Local fixture' && !scenic"
            )
            app.check("fadeLog.includes(.48)")
            j('$("toggle").click()')
            app.check("drawer.value===0 && main.x===8")
            app.rpc("Input.dispatchMouseEvent", type="mouseMoved", x=6, y=250)
            app.check(
                "drawer.value===1 && main.x===8 && !!document.querySelector('#samples canvas')"
            )
            time.sleep(0.3)
            app.snap("target/peek")
            app.rpc("Input.dispatchMouseEvent", type="mouseMoved", x=510, y=260)
            app.check("drawer.value===0 && !lastPeek")
            j("cycleSidebar()")
            app.check("drawer.value===1 && main.x===256")
            print(
                "PASS settings glass, 3 pinned tiles, 480 ms CSS fade, real edge hover and page reclaim"
            )
            with search_palette(app):
                time.sleep(0.4)
                app.snap("target/palette")
                assert j(
                    "innerWidth<=680 && innerHeight<=292 && getComputedStyle(address).fontSize==='16px'"
                )
                j("finish()")
            assert not app.errors, app.errors[:1]
            print("PASS compact focused search palette")
            time.sleep(0.35)
            j("cycleSidebar()")
            app.check("drawer.value>0.15 && drawer.value<0.85")
            assert j(
                "(()=>{const v=drawer.value;cycleSidebar();return Math.abs(v-drawer.value)<.001})()"
            )
            app.check("drawer.value===1 && room.value===1 && floeCurve.resting")
            app.rpc(
                "Emulation.setEmulatedMedia",
                features=[{"name": "prefers-reduced-motion", "value": "reduce"}],
            )
            app.check("reduced()")
            assert j("cycleSidebar();drawer.value===0 && room.value===0")
            app.rpc("Emulation.setEmulatedMedia", features=[])
            app.check("!reduced()")
            assert not app.errors, app.errors[:1]
            print("PASS continuous reversal, instant reduced motion layout")
            time.sleep(0.35)
            print("second close press to exit ms", app.close(twice=True))
        finally:
            if app.errors:
                print(str(app.errors)[:900])
            app.cleanup()


def craft(exe, url):
    """Rows, menus, skeletons, closing and swiping, with real input."""

    def wheel(app, x, y, dx, pause=0.012):
        app.rpc(
            "Input.dispatchMouseEvent", type="mouseWheel", x=x, y=y, deltaX=dx, deltaY=0
        )
        time.sleep(pause)

    def second_view(app):
        def link():
            with urllib.request.urlopen(f"http://127.0.0.1:{app.port}/json/list") as r:
                return next(
                    (
                        x["webSocketDebuggerUrl"]
                        for x in json.load(r)
                        if x["title"] == "floe"
                        and x["webSocketDebuggerUrl"] != app.link
                    ),
                    None,
                )

        return websocket.create_connection(
            wait_for(link), suppress_origin=True, timeout=10
        )

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        j = app.js
        try:
            app.attach()
            j("choose('appearance','dark')")
            j("send('settings')")
            settings_ready(app)
            columns = """(()=>{const l=[...settings.querySelectorAll('.line')].filter(n=>n.offsetHeight&&!n.closest('.shut'));
              const x=(f)=>[...new Set(l.map(n=>Math.round(f(n)*4)/4))];
              return [l.length,x(n=>n.children[0].getBoundingClientRect().x),x(n=>n.children[1].getBoundingClientRect().x),
                x(n=>n.children[2].getBoundingClientRect().right),x(n=>n.offsetHeight)]})()"""
            rows = j(columns)
            assert rows[0] == 15 and all(len(v) == 1 for v in rows[1:]), rows
            title = """(()=>{const h=settings.querySelector('h1').getBoundingClientRect(),p=settings.getBoundingClientRect();
              return h.top-p.top>=20 && document.elementFromPoint(h.x+20,h.y+h.height/2)===settings.querySelector('h1')})()"""
            assert j(title)
            click(app, ".set [data-row=clarity] .line")
            app.check("document.activeElement.matches('.set .clarity input')")
            key(app, "End", 35)
            app.check("state.prefs.clarity===100")
            key(app, "Home", 36)
            app.check("state.prefs.clarity===0")
            assert j("getComputedStyle($('mat-side')).backdropFilter.includes('3.9px')")
            print("PASS Look slider endpoints and live sidebar blur")
            click(app, ".set [data-row=theme] .line")
            ink = ".set [data-row=theme].open [data-v=bengara]"
            app.check("!!settings.querySelector('[data-row=theme].open')")
            assert j("settings.querySelectorAll('.row.open').length===1")
            j(
                "window.wipes=0;const was=document.startViewTransition.bind(document);document.startViewTransition=f=>{wipes++;return was(f)}"
            )
            click(app, ink)
            app.check(
                "wipes===1 && !wiping && state.prefs.theme===prefs.theme && prefs.theme==='bengara'"
            )
            j("settings.scrollTop=1e4")
            time.sleep(0.2)
            assert j(title), "the title is cut off after scrolling"
            click(app, '.set [data-box=""] .line')
            app.check("document.activeElement.matches('.set .open .boxform input')")
            assert j("settings.querySelectorAll('.row.open').length===1")
            app.rpc("Input.insertText", text="Work")
            click(app, '.set [data-box=""] [data-hue=moss]')
            key(app, "Enter", 13, "\r")
            app.check(
                "state.spaces.length===2 && state.spaces[1][1]==='Work' && state.spaces[1][2]==='moss'"
            )
            print(
                "PASS settings: 12 rows on three columns, title never cut, ink wipe, container made in its own row"
            )

            time.sleep(0.5)
            grown = j("""new Promise(r=>{const seen=[],t=space.getBoundingClientRect();space.click();(function f(){
              const m=/inset\\(([\\d.]+)px ([\\d.]+)px ([\\d.]+)px/.exec(document.querySelector('.panel').style.clipPath);
              if(m){const p=document.querySelector('.panel').getBoundingClientRect();seen.push(p.height-m[1]-m[3])}
              containers.p.value===1?r([t.height,seen]):requestAnimationFrame(f)})()})""")
            # It starts no more than a few pixels larger than its label, and only grows.
            assert grown[1][0] <= grown[0] + 24 and grown[1] == sorted(grown[1]), grown
            j("containers.write()")
            app.check(
                "containers.on && document.activeElement.closest('.fm') && floeCurve.resting"
            )
            assert j(
                "[...document.querySelectorAll('.fm *')].every(n=>n.getBoundingClientRect().right<=document.querySelector('.panel').getBoundingClientRect().right)"
            )
            key(app, "Escape", 27)
            app.check("containers.on && document.activeElement===space")
            key(app, "Escape", 27)
            app.check(
                "!containers.on && getComputedStyle(document.querySelector('.fm')).visibility==='hidden'"
            )
            print(
                "PASS menu grows out of its label",
                [round(x) for x in (grown[0], grown[1][0], grown[1][-1])],
                "and its row into the form",
            )

            slow = url.replace("fixture", "slow-icon")
            j("send({go:" + json.dumps(slow) + "})")
            app.check("active().loading && active().fresh")
            time.sleep(0.6)
            wait = "[document.querySelectorAll('.naming').length,document.querySelectorAll('.mark .sk').length,document.querySelectorAll('.pane .skel .sk').length]"
            assert j(wait) == [1, 1, 9], j(wait)
            app.snap("target/skeleton")
            app.check("active().title==='Local fixture' && !active().loading")
            app.check(
                "!document.querySelector('.sk:not(.line)') && !document.querySelector('.naming') && !!document.querySelector('.tab.active .mark img')"
            )
            print(
                "PASS skeletons for icon, name and page, all gone when the page is there"
            )

            for _ in range(3):
                j("send('new')")
            app.check("state.tabs.length===4 && floeCurve.resting")
            time.sleep(0.4)
            close = j("""new Promise(r=>{const id=state.tabs[1].id,under=cells.get(state.tabs[2].id).n,gone=cells.get(id).n,o=[];send({close:id});
              (function f(){if(goners.size)o.push([+getComputedStyle(gone).opacity,under.getBoundingClientRect().y]);
              state.tabs.length===3&&floeCurve.resting&&!goners.size?r([o,under.getBoundingClientRect().y]):requestAnimationFrame(f)})()})""")
            frames, end = close
            assert frames[0][1] - end > 36, close
            half = next(y for o, y in frames if o < 0.5)
            assert half - end > 30, ("the gap closed before the row had faded", close)
            print("PASS closing: the row fades, then the gap closes")

            j("send({go:'ftp://nowhere'})")
            app.check("noted.target===1")
            j(
                """(()=>{const i=document.querySelector('.start input');i.value='ftp://nowhere';i.form.requestSubmit()})()"""
            )
            app.check(
                "document.querySelector('.start form').getAnimations().some(a=>a.effect.getKeyframes().length===6)"
            )
            print("PASS an address that cannot be opened shakes its field")

            j("send({addWorkspace:['Side projects','rust']})")
            app.check("state.spaces.length===3")
            j("choose('tabs','top')")
            app.check(
                "tabsUp.value===1 && plates.length===3 && boxAt()===2 && swipe.value===2000"
            )
            assert j(
                "!document.getElementById('toggle') && document.querySelectorAll('#bar button').length===7"
            ), "sidebar toggle in the top bar"
            time.sleep(0.6)
            x, y = j(
                "(()=>{const r=lane.getBoundingClientRect();return [r.x+r.width/2,r.y+20]})()"
            )
            app.rpc("Input.dispatchMouseEvent", type="mouseMoved", x=x, y=y)
            # Past the last container: soft, less than a third of the way, and back.
            for _ in range(10):
                wheel(app, x, y, 30)
            peak = j("swipe.value")
            app.check("swipe.value===2000 && !held")
            assert 2010 < peak < 2300, peak
            assert j("state.current===state.spaces[2][0]")
            # Toward the middle one, one to one with the fingers.
            j("""window.dt=[];window.seen=[];(function f(l){requestAnimationFrame(()=>{const n=performance.now();dt.push(n-l);
              seen.push([swipe.value,strips.size]);if(dt.length<90)f(n)})})(performance.now())""")
            for _ in range(8):
                wheel(app, x, y, -36)
            mid = j("[held,swipe.value,strips.size]")
            app.snap("target/swipe")
            app.check(
                "state.current===state.spaces[1][0] && swipe.value===1000 && !held && !strips.size"
            )
            app.check("dt.length===90")
            assert mid[0] and 1500 < mid[1] < 1950 and mid[2] == 1, mid
            print(
                "PASS swipe follows the fingers",
                [round(v) for v in (peak, mid[1])],
                "and rubber-bands past the end",
            )
            print("swipe frame ms", summary(j("dt")))
            click(app, "#dock button:nth-of-type(1)")
            app.check("state.current===state.spaces[0][0] && swipe.value===0")
            app.check(
                "document.querySelector('#dock [aria-pressed=true]').textContent==='Personal'"
            )
            j("plates[0].n.focus()")
            key(app, "ArrowRight", 39)
            app.check(
                "state.current===state.spaces[1][0] && swipe.value===1000 && document.activeElement===plates[1].n"
            )
            # A quick flick is enough, whatever momentum follows it.
            for d in (18, 60, 90, 70, 45, 28, 17, 10, 6, 4, 2, 1):
                wheel(app, x, y, d)
            app.check(
                "state.current===state.spaces[2][0] && swipe.value===2000 && !held"
            )
            print(
                "PASS click, arrow keys and a flick with momentum move exactly one container"
            )

            click(app, "#dock [aria-pressed=true]")
            primary = app.ws
            app.ws = second_view(app)
            app.check(
                "document.body.classList.contains('popup') && containers.on && containers.p.value===1"
            )
            app.snap("target/top-menu")
            j("containers.write()")
            app.check("!!document.activeElement.closest('.fm') && floeCurve.resting")
            app.snap("target/top-form")
            assert j(
                "innerWidth===280 && document.querySelector('.panel').getBoundingClientRect().right<=innerWidth"
            )
            app.rpc("Input.insertText", text="Travel")
            key(app, "Enter", 13, "\r")
            app.ws.close()
            app.ws = primary
            app.check(
                "state.spaces.length===4 && state.spaces[3][1]==='Travel' && swipe.value===3000"
            )
            assert not app.errors, app.errors[:1]
            print("PASS the menu in the top bar makes a container too")
        finally:
            if app.errors:
                print(str(app.errors)[:900])
            app.cleanup()


def swipe(exe, url):
    """One stroke moves one container, in one direction, on one curve."""

    # Where the old and the new list are in every frame. `reel` tells how far the
    # move is, so slow frames on a busy machine cannot fail or pass this.
    TRACE = """window.trace=(go,until)=>new Promise(done=>{const s=$('scroll'),from=state.current,old=cells.get(state.active).n,
      ox=old.getBoundingClientRect().x,o=[],fades=new Set(),t0=performance.now();let end=0;go();(function f(){
        const fresh=state.current!==from&&cells.get(state.active).n,all=[...document.querySelectorAll('#tabs .tab')];
        if(fresh)for(const n of all)if(+getComputedStyle(n).opacity<1)fades.add(n.textContent);
        o.push([old.isConnected?old.getBoundingClientRect().x-ox:null,fresh?fresh.getBoundingClientRect().x-ox:null,s.scrollLeft,
          s.getAnimations().length,+/auto|scroll/.test(getComputedStyle(s).overflowX)]);
        if(fresh&&floeCurve.resting&&++end>3||performance.now()-t0>8000)done({frames:o,fades:[...fades],wide:s.clientWidth,ms:performance.now()-t0});
        else requestAnimationFrame(f)})()})"""

    def glides(seen, way):
        """Both lists only ever move against `way`, side by side."""
        wide, frames = seen["wide"], seen["frames"]
        before = [f for f in frames if f[1] is None]
        during = [f for f in frames if f[1] is not None]
        assert all(abs(f[0]) < 0.1 for f in before), ("moved too early", before)
        assert all(f[2] == f[3] == f[4] == 0 for f in frames), ("scrolled", frames)
        assert not seen["fades"], seen["fades"]
        new = [f[1] * way for f in during]
        assert all(a >= b - 0.05 for a, b in itertools.pairwise(new)), ("reversed", new)
        assert -0.05 <= min(new) and max(new) <= wide + 0.05, ("overshot", new)
        assert abs(new[-1]) < 0.05 and during[-1][0] is None, during[-1]
        both = [f for f in during if f[0] is not None]
        assert both, "the old list was gone at once"
        assert all(abs(f[1] - f[0] - way * wide) < 0.1 for f in both), both
        return len(both)

    def wheel(app, x, y, dx, pause=0.012):
        app.rpc(
            "Input.dispatchMouseEvent", type="mouseWheel", x=x, y=y, deltaX=dx, deltaY=0
        )
        time.sleep(pause)

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        j = app.js
        at = lambda i: f"state.current===state.spaces[{i}][0]"
        try:
            app.attach()
            for i, (name, ink) in enumerate((("Work", "moss"), ("Side", "rust"))):
                j(f"send({{addWorkspace:['{name}','{ink}']}})")
                app.check(f"state.spaces.length==={i + 2} && {at(i + 1)}")
                for n in range(2, 4):
                    j("send('new')")
                    app.check(f"state.tabs.length==={n}")
            # A pin makes the lists differ in height as well.
            j("send({pin:state.tabs[0].id})")
            app.check("state.tabs.some(t=>t.pinned) && floeCurve.resting && !goners.size")
            time.sleep(0.4)
            j(TRACE)
            j("window.dots=[...$('marks').children]")
            count = [
                glides(j(f"trace(()=>containerStep({step}))"), step)
                for step in (-1, -1, 1, 1)
            ]
            assert j(at(2) + " && !leftovers.size && !document.querySelector('.leftover')")
            assert j("dots.every((n,i)=>n===$('marks').children[i])"), "dots rebuilt"
            print("PASS side: both lists glide as one, both ways. Frames", count)

            # The position is the curve itself, whatever the frame rate.
            off = j("""new Promise(done=>{const o=[],W=$('scroll').clientWidth,from=reel.target;containerStep(-1);const t0=performance.now();
              let t=null;(function f(){const go=reel.target!==from;if(go&&t===null)t=reel.value;
              if(go)o.push([(reel.value-from)/(reel.target-from),(cells.get(state.active).n.getBoundingClientRect().x-tabList.getBoundingClientRect().x)/W]);
              go&&!reel.moving?done(o):requestAnimationFrame(f)})()})""")
            assert all(abs(x + (1 - p)) < 0.01 for p, x in off), off
            # And that curve is cubic-bezier(0.65, 0, 0.35, 1).
            for u in (0.1, 0.25, 0.4, 0.5, 0.7, 0.9):
                a, b, c = 3 * u * (1 - u) ** 2, 3 * u * u * (1 - u), u**3
                x, y = 0.65 * a + 0.35 * b + c, b + c
                assert abs(j(f"floeCurve.ease({x})") - y) < 1e-3, (x, y)

            # An echo of the same stroke does nothing. A stroke at the end does nothing.
            app.check(at(1) + " && floeCurve.resting")
            time.sleep(0.2)
            j("containerStep(-1);containerStep(-1);containerStep(-1)")
            app.check(at(0) + " && floeCurve.resting")
            time.sleep(0.2)
            j("containerStep(-1)")
            time.sleep(0.4)
            assert j(at(0) + " && !reel.moving")
            j("containerStep(1);containerStep(1)")
            app.check(at(1) + " && floeCurve.resting")
            time.sleep(0.3)
            assert j(at(1)), "an echo switched twice"
            # Changing your mind half way turns round where it is.
            turn = j("""new Promise(done=>{const o=[],home=reel.target;containerStep(1);let back=0;(function f(){
              const v=(reel.value-home)/$('scroll').clientWidth;o.push(v);
              if(!back&&v>.3){back=o.length;send({workspace:state.spaces[1][0]})}
              if(back&&state.current===state.spaces[1][0]&&!reel.moving)return done([o,document.querySelectorAll('.leftover').length]);
              requestAnimationFrame(f)})()})""")
            assert abs(turn[0][-1]) < 0.001 and max(turn[0]) <= 1.001 and min(turn[0]) > -0.001, turn
            assert turn[1] == 0 and j(at(1))
            # A tab that changes while the list is off to one side does not scroll it there.
            assert j("""new Promise(done=>{let most=0;containerStep(1);(function f(){if(reel.moving){listKey='';renderTabs()}
              most=Math.max(most,Math.abs($('scroll').scrollLeft));state.current===state.spaces[2][0]&&!reel.moving?done(most):requestAnimationFrame(f)})()})""") == 0
            print("PASS side: echoes, the ends, turning round and a change on the way")

            app.rpc(
                "Emulation.setEmulatedMedia",
                features=[{"name": "prefers-reduced-motion", "value": "reduce"}],
            )
            app.check("reduced()")
            time.sleep(0.2)
            j("containerStep(-1)")
            app.check(at(1))
            assert j("!reel.moving && !leftovers.size")
            app.rpc("Emulation.setEmulatedMedia", features=[])
            app.check("!reduced()")
            print("PASS side: reduced motion changes at once")

            j("choose('tabs','top')")
            app.check("tabsUp.value===1 && plates.length===3 && swipe.value===1000")
            time.sleep(0.4)
            path = """new Promise(done=>{const o=[];%s;(function f(){o.push(swipe.value);
              still(swipe)&&!held&&o.length>3?done(o):requestAnimationFrame(f)})()})"""
            seen = j(path % "containerStep(1)")
            assert seen == sorted(seen) and seen[-1] == 2000 and max(seen) <= 2000, seen
            app.check(at(2))
            time.sleep(0.2)
            seen = j(path % "containerStep(-1)")
            assert seen == sorted(seen, reverse=True) and seen[-1] == 1000, seen
            app.check(at(1))
            print("PASS top: a stroke is one step on the curve")

            # Trackpads that send momentum to the page. Speed keeps growing after the
            # switch, a busy browser hands over two events as one (300, 600), and the rest fades unevenly.
            x, y = j(
                "(()=>{const r=lane.getBoundingClientRect();return [r.x+r.width/2,r.y+20]})()"
            )
            app.rpc("Input.dispatchMouseEvent", type="mouseMoved", x=x, y=y)
            j("send({workspace:state.spaces[0][0]})")
            app.check(at(0) + " && still(swipe)")
            # The events are sent inside the page, with their real distances in time.
            stroke = """new Promise(done=>{const w=Math.max(240,lane.clientWidth),o=[],sent=%s;let i=0;
              const t=setInterval(()=>{if(i<sent.length){const d=sent[i++];
                if(d)lane.dispatchEvent(new WheelEvent('wheel',{deltaX:d*w/1000,bubbles:true,cancelable:true}));return}
                if(!wheel.on&&!wheel.spent&&!held&&still(swipe)){clearInterval(t);clearInterval(u);done(o)}},12);
              const u=setInterval(()=>o.push(swipe.value),4)})"""
            tail = [160, 190, 150, 170, 120, 90, 95, 60, 40, 44, 25, 15, 17, 9, 5, 6, 3, 2, 1]
            for sign, goal in ((1, 1), (-1, 0)):
                sent = [sign * d for d in [40, 100, 230, 300, 600, 520, 400, 260] + tail]
                seen = j(stroke % json.dumps(sent))
                app.check(at(goal) + f" && swipe.value==={goal * 1000}")
                low, high = min(seen), max(seen)
                assert low >= -1 and high <= 1001, ("bounced", low, high)
                time.sleep(0.2)
            # The rest of a stroke can arrive late, while the strip is still on its way.
            # It is no stroke of its own, and it does not turn the strip round.
            late = [18, 60, 90, 70, 45, 28] + [0] * 11 + [17, 10] + [0] * 11 + [6, 4, 0, 2, 1]
            # The pause may also come before the stroke has faded, which ends it early.
            for first in ([54, 180, 270, 210, 135], [54, 180, 270]):
                j("send({workspace:state.spaces[1][0]})")
                app.check(at(1) + " && still(swipe)")
                seen = j(stroke % json.dumps(first + [0] * 11 + late[4:]))
                assert seen == sorted(seen) and seen[-1] == 2000, ("turned round", seen)
                app.check(at(2))
            j("send({workspace:state.spaces[0][0]})")
            app.check(at(0) + " && still(swipe)")
            # Two strokes are still two.
            twice = [30, 90, 200, 320, 200] + tail + [2] * 6 + [30, 90, 200, 320, 200] + tail
            j(stroke % json.dumps(twice))
            app.check(at(2) + " && swipe.value===2000")
            assert not app.errors, app.errors[:1]
            print("PASS top: momentum never switches twice, two strokes do")
        finally:
            if app.errors:
                print(str(app.errors)[:900])
            app.cleanup()


def lifecycle(exe, url):
    """Exercise the Windows close event, distinct from a chrome button."""
    import ctypes
    from ctypes import wintypes

    user = ctypes.windll.user32
    for kind in ("window", "quit", "reduced"):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            app = App(
                exe,
                Path(folder),
                None if kind == "window" else url,
                setup=kind == "window",
            )
            try:
                app.attach()
                if kind == "window":
                    wait_for(
                        lambda app=app: app.js(
                            "letterUI.open && !film.playing"
                        ),
                        40,
                    )
                    app.js("letterUI.turn(4)")
                    app.check("letterUI.at===4 && !letterUI.turning")
                    app.js('document.querySelector("#letter .next").click()')
                    app.check("!state.setup && !film.on && scenic")
                    print("PASS uninterrupted film to interactive letter and new tab")
                else:
                    app.check("active().title==='Local fixture'")
                    time.sleep(1.5)
                    app.js('choose("appearance","dark")')
                    app.check("state.prefs.appearance==='dark' && isNight()")
                    verify(app)
                    app.js('choose("glass","0")')
                    app.check("!state.prefs.glass && !glass")
                    verify(app)
                if kind == "reduced":
                    app.rpc(
                        "Emulation.setEmulatedMedia",
                        features=[
                            {"name": "prefers-reduced-motion", "value": "reduce"}
                        ],
                    )
                    app.check("reduced()")
                    time.sleep(0.2)
                assert not app.errors, app.errors[:1]
                if kind == "window":
                    matches = []

                    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
                    def visitor(hwnd, _, app=app, matches=matches):
                        pid = wintypes.DWORD()
                        handle = wintypes.HWND(hwnd)
                        user.GetWindowThreadProcessId(handle, ctypes.byref(pid))
                        if pid.value == app.proc.pid and user.IsWindowVisible(handle):
                            title = ctypes.create_unicode_buffer(64)
                            user.GetWindowTextW(handle, title, len(title))
                            if title.value == "floe":
                                matches.append(handle)
                        return True

                    user.EnumWindows(visitor, 0)
                    assert len(matches) == 1, matches
                    assert user.PostMessageW(matches[0], 0x0010, 0, 0)  # WM_CLOSE
                else:
                    app.js('send("quit")')
                app.ws.shutdown()
                app.ws = None
                assert app.proc.wait(10) == 0
                app.reader.join(3)
                closing = next(
                    line for line in app.lines if "gust closing=true" in line
                )
                elapsed = int(closing.split("elapsed_us=")[1])
                assert (
                    130000 <= elapsed < 300000
                    if kind == "reduced"
                    else 380000 <= elapsed < 600000
                ), closing
                print("PASS", kind, closing)
            finally:
                app.cleanup()


def stores(exe, url):
    """One origin, two containers, persistent cookies and pinned pages."""
    base = url.removesuffix("/fixture")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root = Path(folder)
        accounts = {}
        for restart in (False, True):
            app = App(exe, root, None)
            try:
                app.attach()
                for name in ("school", "work"):
                    if not restart:
                        app.js(f"send({{addWorkspace:['{name}',null]}})")
                        app.check(
                            f"state.spaces.at(-1)[1]==='{name}' && state.current===state.spaces.at(-1)[0]"
                        )
                        accounts[name] = app.js("state.current")
                        app.js(f"send({{go:'{base}/login/{name}'}})")
                        app.check("active().title==='anonymous' && !active().loading")
                        app.js(f"send({{go:'{base}/account'}})")
                        app.check(
                            f"active().title==='user={name}' && !active().loading"
                        )
                        app.js("send({pin:state.active})")
                        app.check("active().pinned")
                        app.js("send('new')")
                        app.check("!active().pinned && state.tabs.length===2")
                        app.js("send('closeAll')")
                        app.check("state.tabs.length===1")
                    else:
                        app.js(f"send({{workspace:{accounts[name]}}})")
                        app.check(
                            f"state.current==={accounts[name]} && state.tabs.length===2 && "
                            "active().url==='about:blank' && state.tabs.some(t=>t.pinned && t.asleep)"
                        )
                        app.js("send({select:state.tabs.find(t=>t.pinned).id})")
                    app.check(
                        f"state.current==={accounts[name]} && active().pinned && !active().asleep && !active().loading"
                    )
                    # Fetch again so a cached title cannot pass the restart check.
                    app.js(f"send({{go:'{url}'}})")
                    app.check("active().title==='Local fixture' && !active().loading")
                    app.js(f"send({{go:'{base}/account'}})")
                    app.check(f"active().title==='user={name}' && !active().loading")
                app.close()
            except Exception:
                print(app.lines[-15:], app.errors[-1:])
                raise
            finally:
                app.cleanup()
        assert len(list((root / "floe" / "Containers").glob("floe-*"))) == 2
        print(
            "PASS two WebView2 folders, isolated same-origin cookies and pins after close-all and restart"
        )


class Target:
    """One page or popup, over its own debugging connection."""

    def __init__(self, port, path):
        def find():
            with (
                contextlib.suppress(OSError),
                urllib.request.urlopen(
                    f"http://127.0.0.1:{port}/json/list", timeout=2
                ) as f,
            ):
                return next(
                    (t for t in json.load(f) if t["url"].endswith(path)), None
                )

        found = wait_for(find)
        self.ws = websocket.create_connection(
            found["webSocketDebuggerUrl"], suppress_origin=True, timeout=20
        )
        self.seq = 0
        self.seen = []

    rpc = App.rpc
    js = App.js
    check = App.check

    @property
    def errors(self):
        return self.seen

    def click(self, x, y):
        """A real press. WebView2 opens windows only for those."""
        # A new window takes no input before its first frame.
        self.js(
            "new Promise(f=>requestAnimationFrame(()=>requestAnimationFrame(()=>setTimeout(f,50))))"
        )
        for kind in ("mousePressed", "mouseReleased"):
            self.rpc(
                "Input.dispatchMouseEvent",
                type=kind,
                x=x,
                y=y,
                button="left",
                clickCount=1,
            )


def port_of(profile):
    """WebView2 writes the port it chose into the user-data folder."""

    def read():
        with contextlib.suppress(OSError, IndexError):
            return int((profile / "EBWebView/DevToolsActivePort").read_text().split()[0])

    return wait_for(read, 30)


def windows_of(app):
    """Titles of the visible top-level windows of the browser."""
    import ctypes
    from ctypes import wintypes

    user32, found = ctypes.windll.user32, {}

    @ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
    def each(hwnd, _):
        pid = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        if pid.value == app.proc.pid and user32.IsWindowVisible(hwnd):
            text = ctypes.create_unicode_buffer(200)
            user32.GetWindowTextW(hwnd, text, 200)
            found[text.value] = hwnd
        return True

    user32.EnumWindows(each, 0)
    return found


def signed_in(site, port, user, count):
    """The site has its answer, from the right window, account and browser."""
    site.check(f"answers.length==={count} && popup.closed")
    got = site.js("answers.at(-1)")
    assert got["cookie"] == user and got["from"], got
    assert got["origin"] == f"http://localhost:{port}", got
    agent = got["agent"]
    assert agent == site.js("navigator.userAgent"), got
    assert "Chrome/" in agent and "WebView" not in agent, got


def popups(exe, url):
    """Sign-in windows: opener, message, close, container and ownership."""
    import ctypes

    base = url.removesuffix("/fixture")
    port = base.split(":")[-1]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root = Path(folder)
        app = App(exe, root, None, port=0)
        app.port = port_of(root / "floe" / "WebView2")

        def named():
            return next((h for t, h in windows_of(app).items() if "localhost" in t), None)

        def gone():
            wait_for(lambda: not named())

        try:
            app.attach()
            for name in ("Personal", "work"):
                if name == "work":
                    app.js("send({addWorkspace:['work',null]})")
                    app.check("state.spaces.at(-1)[1]==='work' && state.current===state.spaces.at(-1)[0]")
                # The account page already knows this container.
                app.js(f"send({{go:'http://localhost:{port}/login/{'work' if name == 'work' else 'school'}'}})")
                app.check("active().title==='anonymous' && !active().loading")
                app.js(f"send({{go:'{base}/site'}})")
                app.check("active().title==='Site' && !active().loading")
                where = app.port
                if name == "work":
                    where = port_of(next((root / "floe" / "Containers").glob("floe-*")))
                user = "user=work" if name == "work" else "user=school"
                site = Target(where, "/site")
                opener = app.js("state.active")
                time.sleep(0.2)
                assert site.js("uninvited") == "null" and not named(), site.js("uninvited")

                for count, y in ((1, 25), (2, 75)):
                    site.click(20, y)
                    popup = Target(where, "/idp")
                    wait_for(lambda: "http://localhost · Account" in windows_of(app))
                    inner = popup.js("[innerWidth,innerHeight,!!opener,name]")
                    assert inner[:3] == [500, 600, True], inner
                    popup.click(50, 50)
                    gone()
                    signed_in(site, port, user, count)
                # "popup" alone is a window as well.
                site.click(20, 225)
                popup = Target(where, "/idp")
                wait_for(named)
                popup.click(50, 50)
                gone()
                signed_in(site, port, user, 3)
                # Without either it is a tab, also when its address comes later.
                # It has its opener, and closing it leads back.
                before = app.js("state.tabs.length")
                for count, y in ((4, 125), (5, 275)):
                    site.click(20, y)
                    popup = Target(where, "/idp")
                    app.check(f"state.tabs.length==={before + 1} && state.active!=={opener} && active().title==='Account'")
                    assert not named() and popup.js("!!opener")
                    popup.click(50, 50)
                    signed_in(site, port, user, count)
                    app.check(f"state.tabs.length==={before} && state.active==={opener}")
                # A page without an address is seen too.
                site.click(20, 325)
                app.check(f"state.tabs.length==={before + 1} && active().title==='Receipt' && !active().loading")
                app.check("views.length===1 && views[0].kind==='web' && !active().fresh && !address.value && active().url==='about:blank#page'")
                assert not named()
                app.js(f"send({{close:state.active}});send({{select:{opener}}})")
                app.check(f"state.tabs.length==={before} && state.active==={opener}")
                # The page notices when the user closes the window.
                site.click(20, 25)
                Target(where, "/idp")
                ctypes.windll.user32.PostMessageW(wait_for(named), 0x10, 0, 0)
                gone()
                site.check("popup.closed && answers.length===5")
                # A plain link gets a tab.
                site.click(20, 175)
                app.check(f"state.tabs.length==={before + 1} && active().url.endsWith('/fixture-link') && !active().loading")
                app.js(f"send({{close:state.active}});send({{select:{opener}}})")
                app.check(f"state.tabs.length==={before} && state.active==={opener}")
                # A popup goes with its tab.
                site.click(20, 25)
                Target(where, "/idp")
                wait_for(named)
                app.js(f"send({{close:{opener}}})")
                gone()
                print(f"PASS popups in {name}: opener, message, close, tab, written page, link and ownership")
            # Erasing a container must not be stopped by its open popup.
            app.js(f"send({{go:'{base}/site'}})")
            app.check("active().title==='Site' && !active().loading")
            Target(where, "/site").click(20, 25)
            wait_for(named)
            app.js("send({deleteContainer:state.current})")
            gone()
            app.check("state.spaces.length===1")
            print("PASS a container closes its popups before it is erased")
            app.close()
        except Exception:
            print(app.lines[-15:], app.errors[-1:], windows_of(app))
            raise
        finally:
            app.cleanup()


def google(exe, _url):
    """Opt-in live search. Allow time for a person to handle consent or verification."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        try:
            app.attach()
            app.check("scenic && !!document.querySelector('.start input')")
            app.js("""(()=>{const field=document.querySelector('.start input');
              field.value='drift ice season';field.form.requestSubmit()})()""")
            app.check("active().url.startsWith('https:') && !active().loading")
            with urllib.request.urlopen(f"http://127.0.0.1:{app.port}/json/list") as r:
                link = next(
                    p["webSocketDebuggerUrl"] for p in json.load(r)
                    if p["type"] == "page" and p["url"].startswith("https:")
                )
            shell = app.ws
            app.ws = websocket.create_connection(link, suppress_origin=True, timeout=20)
            try:
                probe = """(()=>({
                  path:location.origin+location.pathname, ua:navigator.userAgent,
                  hints:navigator.userAgentData?.toJSON(),
                  field:document.querySelector('textarea[name=q]')?.value,
                  headings:[...document.querySelectorAll('#search h3')].filter(h=>h.offsetWidth).length,
                  controllers:document.querySelectorAll('[jscontroller]').length
                }))()"""
                last_path = None
                deadline = time.monotonic() + 150
                while time.monotonic() < deadline:
                    data = app.js(probe)
                    if data["path"] != last_path:
                        print(data, flush=True)
                        last_path = data["path"]
                    if (
                        last_path == "https://www.google.com/search"
                        and data.get("field") == "drift ice season"
                        and data["headings"] >= 2 and data["controllers"] > 0
                        and data.get("hints", {}).get("mobile") is False
                        and "Chrome/" in data["ua"]
                    ):
                        app.snap("target/google-results")
                        print("PASS modern desktop Google Search", data)
                        break
                    time.sleep(1)
                else:
                    raise TimeoutError(f"No verified desktop results: {data}")
            finally:
                app.ws.close()
                app.ws = shell
            app.close()
        finally:
            app.cleanup()


def window_shot(app, name):
    """The whole window with its native pages, which CDP leaves out."""
    import ctypes
    from ctypes import wintypes

    from PIL import Image

    user, gdi = ctypes.windll.user32, ctypes.windll.gdi32
    for lib, names in (
        (user, ("GetDC",)),
        (gdi, ("CreateCompatibleDC", "CreateCompatibleBitmap", "SelectObject")),
    ):
        for n in names:
            getattr(lib, n).restype = ctypes.c_void_p
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def visitor(hwnd, _):
        pid = wintypes.DWORD()
        user.GetWindowThreadProcessId(wintypes.HWND(hwnd), ctypes.byref(pid))
        title = ctypes.create_unicode_buffer(64)
        user.GetWindowTextW(wintypes.HWND(hwnd), title, 64)
        if pid.value == app.proc.pid and title.value == "floe":
            found.append(hwnd)
        return True

    user.EnumWindows(visitor, 0)
    hwnd = wintypes.HWND(found[0])
    box = wintypes.RECT()
    user.GetClientRect(hwnd, ctypes.byref(box))
    w, h = box.right, box.bottom
    screen = ctypes.c_void_p(user.GetDC(None))
    dc = ctypes.c_void_p(gdi.CreateCompatibleDC(screen))
    bitmap = ctypes.c_void_p(gdi.CreateCompatibleBitmap(screen, w, h))
    gdi.SelectObject(dc, bitmap)
    # Client area only, with the content the compositor draws.
    assert user.PrintWindow(hwnd, dc, 3)
    head = (ctypes.c_uint32 * 10)(40, w, 2**32 - h, 1 | 32 << 16)
    data = ctypes.create_string_buffer(w * h * 4)
    assert gdi.GetDIBits(dc, bitmap, 0, h, data, head, 0) == h
    for free, handle in ((gdi.DeleteObject, bitmap), (gdi.DeleteDC, dc)):
        free(handle)
    user.ReleaseDC(None, screen)
    image = Image.frombuffer("RGB", (w, h), data, "raw", "BGRX", 0, 1)
    if name:
        image.save(name + ".png")
    return image


# How opaque each border is on screen, read from the finished styles.
STROKES = """(()=>{
  const alpha=x=>{const c=x.match(/(?:rgba?|color)\\([^)]*\\)/)[0],m=c.match(/[\\d.]+/g).map(Number);return c.includes('/')||c.startsWith('rgba')?m.at(-1):1};
  const shadow=(s,pseudo)=>{const n=document.querySelector(s);if(!n)return;
    // Only the strokes: no blur, so one color after "0px" and a sharp edge.
    const parts=getComputedStyle(n,pseudo).boxShadow.split(/,(?![^(]*\\))/).map(x=>x.trim());
    const sharp=parts.filter(x=>/ 0px (?:0\\.\\d+|1)px(?: inset)?$/.test(x)||/ (?:1px|0px) (?:1px|0px) 0px 0px inset$/.test(x)||/ -1px 0px 0px 0px inset$/.test(x));
    return sharp.length?Math.min(...sharp.map(alpha)):undefined};
  const rim=document.querySelector('.ice .rim'),out={
    sidebar:shadow('#mat-side'),panel:shadow('.pane.sheet'),input:shadow('#field'),tab:shadow('.lit'),
    card:alpha(getComputedStyle(document.querySelector('.set .row:not(.open,:has(+ .open),:last-child)')||document.body).borderBottomColor),
    tray:shadow('.set .row.open','::before'),
    popover:rim?Math.min(...getComputedStyle(rim,'::before').backgroundImage.match(/(?:rgba?|color)\\([^)]*\\)/g).map(alpha)):undefined};
  return Object.fromEntries(Object.entries(out).filter(([,v])=>v!==undefined))})()"""


def borders(exe, url):
    """Strokes are clear at 0, opaque at 100, and only ever get more solid between."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        j = app.js
        try:
            app.attach()
            j("send('settings')")
            settings_ready(app)
            click(app, ".set [data-row=clarity] .line")
            app.check("!document.querySelector('.more').getAnimations().length")
            for tone in ("light", "dark"):
                j(f"choose('appearance','{tone}')")
                app.check(f"state.prefs.appearance==='{tone}'")
                last = None
                for value in (0, 25, 50, 75, 100):
                    # A drag previews first. Letting go must not change a thing.
                    j(
                        "(()=>{const s=settings.querySelector('.clarity input');"
                        f"s.value={value};s.oninput()}})()"
                    )
                    held = j(STROKES)
                    j("settings.querySelector('.clarity input').onchange()")
                    app.check(f"state.prefs.clarity==={value}")
                    time.sleep(0.35)
                    now = j(STROKES)
                    assert set(now) >= {
                        "sidebar",
                        "panel",
                        "card",
                        "tray",
                        "input",
                        "tab",
                    }, now
                    assert held == now, (tone, value, held, now)
                    flat = list(now.values())
                    if value == 0:
                        assert max(flat) < 0.9, now
                    if value == 100:
                        assert min(flat) == 1, now
                    if last:
                        assert all(b > a for a, b in zip(last, flat)), (last, flat)
                    last = flat
                    if value in (0, 50, 100):
                        time.sleep(0.45)
                        app.snap(f"target/borders-{tone}-{value}")
            assert j(
                "[...document.querySelectorAll('.set .row')].filter(r=>r.offsetHeight).length>5"
            )
            j("choose('clarity',0)")
            app.check("state.prefs.clarity===0")
            j("choose('glass','0')")
            app.check("!glass && !state.prefs.glass")
            paper = j(STROKES)
            assert paper["input"] == paper["card"] == paper["sidebar"] == 1, paper
            j("choose('glass','1')")
            app.check("glass && state.prefs.glass")
            print("PASS strokes: clear at 0, rising, opaque at 100 and on solid paper")
            times = j("""new Promise(done=>{const s=settings.querySelector('.clarity input'),a=[];let n=0,l=performance.now();
              (function f(){requestAnimationFrame(()=>{const t=performance.now();a.push(t-l);l=t;
              if(++n>240){s.onchange();return done(a.slice(1))}s.value=50+50*Math.sin(n/20);s.oninput();f()})})()})""")
            print("clarity drag frame ms", summary(times))
            # The start field, a popover and the palette use the same tokens.
            j("choose('clarity',100)")
            j("send('new')")
            app.check("active().url==='about:blank' && scenic")
            time.sleep(1.2)
            assert j(STROKES)["popover"] == 1
            app.snap("target/borders-start-100")
            assert not app.errors, app.errors[:1]
        finally:
            if app.errors:
                print(str(app.errors)[:900])
            app.cleanup()


def tiling(exe, url):
    """Split View inside the window: motion, focus, dividers, and every way out."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), url)
        j = app.js
        rest = "floeCurve.resting && views.every(v=>!v.leaving && !v.dropping)"
        ring = """views.map(v=>[v.id,/ 0px 0px 0px 2px/.test(getComputedStyle(v.n).boxShadow)])"""
        try:
            app.attach()
            app.check("active().title==='Local fixture' && !active().loading")
            j("choose('appearance','light')")
            j(
                "state.tabs.filter(t=>t.id!==state.active).forEach(t=>send({close:t.id}))"
            )
            app.check("state.tabs.length===1")
            j("send('new')")
            app.check("state.tabs.length===2")
            j("send({go:" + json.dumps(url.replace("fixture", "second")) + "})")
            app.check(
                "state.tabs.every(t=>t.title==='Local fixture' && !t.loading) && " + rest
            )
            time.sleep(1.2)
            # Every moving edge travels exactly one slot.
            seen = j("""new Promise(done=>{const t0=performance.now(),seen=[];
              send('split');(function f(){requestAnimationFrame(now=>{
                const s=views.flatMap(v=>v.e).find(s=>s.moving);
                if(s)seen.push([now,1-Math.abs(s.value-s.target)/1000]);
                if((seen.length&&!s)||performance.now()-t0>3000)return done(seen);f()})})()})""")
            assert len(seen) > 6 and seen[0][1] < 0.2, seen
            path = [p for _, p in seen]
            assert path == sorted(path) and path[-1] <= 1, path  # never overshoots

            # Turn each position back into a time on the curve. It must follow the clock.
            def when(p):
                lo, hi = 0.0, 1.0
                for _ in range(40):
                    t = (lo + hi) / 2
                    y = t * t * (3 - 2 * t)
                    lo, hi = (t, hi) if y < p else (lo, t)
                x = 3 * (1 - lo) ** 2 * lo * 0.65 + 3 * (1 - lo) * lo**2 * 0.35 + lo**3
                return 300 * x

            # The sampler may run just before the curve moves, and then it reads
            # what the frame before drew. Which of the two holds for a whole run.
            def spread(late):
                lag = [
                    seen[i - late][0] - when(seen[i][1])
                    for i in range(1, len(seen))
                    if 0.02 < seen[i][1] < 0.98
                ]
                return round(max(lag) - min(lag), 1)

            error = min(spread(0), spread(1))
            assert error < 10, (error, seen)
            assert j("floeCurve.CSS") == "cubic-bezier(.65,0,.35,1)"
            app.check("state.panes.length===2 && " + rest)
            boxes = j("JSON.parse(lastLayout)")
            left, right = sorted(boxes, key=lambda b: b["x"])
            assert left["x"] + left["width"] + 8 == right["x"], boxes
            assert abs(left["width"] - right["width"]) <= 1, boxes
            assert left["height"] == right["height"], boxes
            assert j("document.querySelectorAll('.tab.paned').length") == 2
            print("PASS two native pages side by side on the S-curve, off by ms", error)

            focused = j(ring)
            assert [id for id, on in focused if on] == [j("state.active")], focused
            other = j("state.panes.find(id=>id!==state.active)")
            j(f"send({{select:{other}}})")
            app.check(f"state.active==={other}")
            time.sleep(0.3)
            focused = j(ring)
            assert [id for id, on in focused if on] == [other], focused
            print("PASS one ring, on the page with the keyboard")
            window_shot(app, "target/tiling-two")

            x, y = j("[main.x+main.w/2,main.y+main.h/2]")

            def mouse(kind, x, **k):
                app.rpc("Input.dispatchMouseEvent", type=kind, x=x, y=y, **k)

            mouse("mouseMoved", x)
            mouse("mousePressed", x, button="left", clickCount=1)
            for i in range(1, 13):
                mouse("mouseMoved", x + i * 12, button="left", buttons=1)
            app.check("Math.abs(splitX.value-(500+144000/main.w))<2")
            live = sorted(j("JSON.parse(lastLayout)"), key=lambda b: b["x"])
            assert live[0]["width"] - left["width"] in range(142, 147), live
            mouse("mouseReleased", x + 144, button="left", clickCount=1)
            app.check("!gripping() && " + rest)
            window_shot(app, "target/tiling-resized")
            j("vertical.focus()")
            key(app, "ArrowLeft", 37)
            app.check("Number(vertical.ariaValueNow)===60 && Math.abs(splitX.value-600)<1 && " + rest)
            j("vertical.ondblclick()")
            app.check("splitX.value===500")
            print("PASS divider: drag 1:1, arrow keys, double-click to center")

            j("send('new')")
            app.check("state.tabs.length===3 && state.panes.length===1 && active().url==='about:blank'")
            third = j("state.active")
            j(f"send({{select:{other}}})")  # back to the split it left alone
            app.check("state.panes.length===2 && " + rest)
            tile = f"menuFor({{tab:{third}}}).find(x=>x.act.dropTab||x.act.unsplit)"
            click_tile = f"send({tile}.act)"
            assert j(f"{tile}.say") == "Open in Split View"
            j(click_tile)
            app.check("state.panes.length===3 && " + rest)
            assert j(f"{tile}.say") == "Take out of Split View"
            time.sleep(0.5)
            window_shot(app, "target/tiling-three")
            j(click_tile)
            app.check("state.panes.length===2 && state.tabs.length===3 && " + rest)
            j("$('split').click()")
            app.check("state.panes.length===1 && state.tabs.length===3 && " + rest)
            assert j(
                "vertical.hidden && !document.body.classList.contains('tiled') && $('split').ariaPressed==='false'"
            )
            print("PASS a tab joins and leaves, and one button ends Split View")

            app.rpc(
                "Emulation.setEmulatedMedia",
                features=[{"name": "prefers-reduced-motion", "value": "reduce"}],
            )
            app.check("reduced()")
            j("send('split')")
            app.check("state.panes.length===2")
            assert j("floeCurve.resting")
            app.rpc("Emulation.setEmulatedMedia", features=[])
            assert not app.errors, app.errors[:1]
            print("PASS reduced motion tiles at once")
        finally:
            if app.errors:
                print(str(app.errors)[:900])
            app.cleanup()


def arrange(exe, url):
    """Tabs change places, tabs of a split stay together, and nothing gets marked."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        j = app.js
        rest = "floeCurve.resting && !drag && !arranged && views.every(v=>!v.leaving && !v.dropping)"
        # Tabs as they are seen, from their boxes and not from the state.
        rows = """[...cells].map(([id,c])=>[id,c.n.getBoundingClientRect()])
          .sort((a,b)=>TOP()?a[1].x-b[1].x:a[1].y-b[1].y).map(a=>a[0])"""
        card = """(()=>{const c=document.querySelector('.card').getBoundingClientRect();
          return [...cells].filter(([,t])=>{const r=t.n.getBoundingClientRect();
            return r.x>=c.x+2&&r.right<=c.right-2&&r.y>=c.y+2&&r.bottom<=c.bottom-2}).map(a=>a[0])
            .sort((a,b)=>a-b)})()"""

        def mouse(kind, x, y, **k):
            app.rpc("Input.dispatchMouseEvent", type=kind, x=x, y=y, **k)

        def center(id):
            return j(f"(()=>{{const r=cells.get({id}).n.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]}})()")

        def lift(id, dx, dy):
            """Press a tab and carry it by dx, dy in small steps."""
            x, y = center(id)
            mouse("mouseMoved", x, y)
            mouse("mousePressed", x, y, button="left", clickCount=1)
            for i in range(1, 13):
                mouse("mouseMoved", x + dx * i / 12, y + dy * i / 12, button="left", buttons=1)
                time.sleep(0.012)
            return x + dx, y + dy

        def drop(at):
            mouse("mouseReleased", *at, button="left", clickCount=1)
            app.check(rest)

        try:
            app.attach()
            app.rpc("Emulation.setFocusEmulationEnabled", enabled=True)
            app.check("state.tabs.length===4 && " + rest)
            one, two, three, four = j(rows)

            # 1. a tab moves up, and the others glide out of its way
            j(f"""window.path=[];(function f(){{path.push(cells.get({two}).n.getBoundingClientRect().y);
              if(!window.enough)requestAnimationFrame(f)}})();0""")
            at = lift(four, 0, -76)
            app.check(f"String({rows})===String([{one},{four},{two},{three}])")
            app.check("floeCurve.resting")
            # The sampler may run just before the curve's final tick. Include
            # the next painted frame so we measure the full 38 px of travel.
            path = j("new Promise(done=>requestAnimationFrame(()=>{window.enough=true;done(path)}))")
            between = {round(y) for y in path if min(path) + 2 < y < max(path) - 2}
            assert max(path) - min(path) == 38 and len(between) > 3, (min(path), max(path), between)
            assert j("state.tabs.map(t=>t.id)") == [one, two, three, four], "moved before it was let go"
            app.snap("target/arrange-side")
            drop(at)
            app.check(f"String(state.tabs.map(t=>t.id))===String([{one},{four},{two},{three}])")
            assert j(rows) == [one, four, two, three]
            assert j("state.active") == one, "a drag is not a click"
            at = lift(four, 0, 76)
            key(app, "Escape", 27)
            app.check(rest)
            time.sleep(0.4)
            assert j(rows) == [one, four, two, three] == j("state.tabs.map(t=>t.id)")
            mouse("mouseReleased", *at, button="left", clickCount=1)
            print("PASS a tab is dragged to a new place, and Escape puts it back")

            # 2. the tabs of a split lie together, wherever they were
            for id in (two, three, four):
                j(f"send({{close:{id}}})")
            j("send({go:" + json.dumps(url) + "})")
            app.check("state.tabs.length===1 && active().title==='Local fixture' && !active().loading")
            j("send('new')")
            app.check("state.tabs.length===2")
            j("send('settings')")
            app.check("state.tabs.length===3")
            j("send('new')")
            app.check("state.tabs.length===4 && state.panes.length===1 && " + rest)
            page, blank, prefs, last = j("state.tabs.map(t=>t.id)")
            j(f"send({{select:{page}}});send({{dropTab:{last}}})")
            app.check("state.panes.length===2 && " + rest)
            assert j(rows) == [page, last, blank, prefs], j(rows)
            assert j(card) == [page, last], j(card)
            j(f"send({{dropTab:{prefs}}})")
            app.check("state.panes.length===3 && " + rest)
            assert j(rows) == [page, last, prefs, blank] and j(card) == sorted([page, last, prefs])
            assert j("cells.get(state.active).select.ariaDescription||cells.get(state.active).select.getAttribute('aria-description')") == "In Split View"
            time.sleep(0.4)
            window_shot(app, "target/arrange-split")

            # 3. closing one of three leaves two that fill the window
            j(f"cells.get({prefs}).close.click()")
            app.check("state.panes.length===2 && " + rest)
            seen = j("""views.map(v=>{const r=v.n.getBoundingClientRect();return [v.id,r.x,r.y,r.right,r.bottom]})""")
            assert [v[0] for v in seen] == [page, last], seen
            assert all(abs(v[2] - 20) < 1 and abs(v[4] - j("innerHeight") + 8) < 1 for v in seen), seen
            assert abs(seen[1][1] - seen[0][3] - 8) < 1 and abs(seen[1][3] - j("innerWidth") + 8) < 1, seen
            assert j("horizontal.hidden") and j(card) == [page, last]
            print("PASS split tabs share one card, and closing one closes its pane")

            # 4. within the card the panes change places, out of it a tab leaves
            at = lift(last, 0, -38)
            app.check(f"String({rows})===String([{last},{page},{blank}])")
            drop(at)
            app.check(f"String(state.panes)===String([{last},{page}]) && " + rest)
            assert j(f"views.find(v=>v.id==={last}).n.getBoundingClientRect().x<views.find(v=>v.id==={page}).n.getBoundingClientRect().x")
            at = lift(blank, 0, -30)
            app.check("floeCurve.resting")
            assert j(rows) in ([last, page, blank], [blank, last, page]), "a card is never cut in two"
            key(app, "Escape", 27)
            mouse("mouseReleased", *at, button="left", clickCount=1)
            app.check(rest)
            print("PASS panes change places with their tabs, and the card stays whole")

            # 5. nothing gets marked while a divider is dragged
            with urllib.request.urlopen(f"http://127.0.0.1:{app.port}/json/list") as r:
                link = next(p["webSocketDebuggerUrl"] for p in json.load(r) if p["url"] == url)
            shell, web = app.ws, websocket.create_connection(link, suppress_origin=True, timeout=20)

            def inside(expression):
                app.ws = web
                try:
                    return app.js(expression)
                finally:
                    app.ws = shell

            inside("document.documentElement.style.setProperty('user-select','auto');0")
            style = "[getComputedStyle(document.body).userSelect,document.documentElement.style.cssText]"
            before = inside(style)
            assert before[0] != "none", before
            x, y = j("(()=>{const r=vertical.getBoundingClientRect();return [r.x+4,r.y+r.height/2]})()")
            mouse("mouseMoved", x, y)
            mouse("mousePressed", x, y, button="left", clickCount=1)
            for i in range(1, 13):
                mouse("mouseMoved", x + 14 * i, y + 6 * i, button="left", buttons=1)
            app.check("holding && splitX.value>560")
            wait_for(lambda: inside(style)[0] == "none")
            inside("getSelection().removeAllRanges();0")
            stopped = inside("!document.body.dispatchEvent(new Event('selectstart',{bubbles:true,cancelable:true}))")
            assert stopped and j("String(getSelection())") == ""
            mouse("mouseReleased", x + 168, y + 72, button="left", clickCount=1)
            app.check("!holding && !gripping() && " + rest)
            wait_for(lambda: inside(style) == before)
            web.close()
            marked = j("[...document.querySelectorAll('body *')].filter(n=>!n.matches('input')&&getComputedStyle(n).userSelect!=='none').length")
            assert marked == 0, marked
            print("PASS no text is marked in the chrome or in a page while a divider moves")

            at = lift(page, 0, 76)
            app.check(f"String({rows})===String([{last},{blank},{page}])")
            drop(at)
            app.check("state.panes.length===1 && " + rest)
            assert j("+getComputedStyle(document.querySelector('.card')).opacity") == 0
            assert j(rows) == [last, blank, page] == j("state.tabs.map(t=>t.id)")
            print("PASS a tab pulled out of the card leaves the split")

            # 6. the same in the bar on top
            j("send({preferences:change('tabs','top')})")
            app.check("TOP() && tabsUp.value===1 && " + rest)
            j(f"send({{pin:{blank}}})")
            app.check(f"state.tabs.find(t=>t.id==={blank}).pinned && " + rest)
            j(f"send({{select:{last}}});send({{dropTab:{blank}}})")
            app.check("state.panes.length===2 && " + rest)
            assert j(rows) == [last, blank, page] and j(card) == sorted([last, blank]), "a pinned tab joins the card"
            j(f"send({{unsplit:{blank}}})")
            app.check("state.panes.length===1 && " + rest)
            assert j(rows) == [blank, last, page], "and goes back to the pins"
            wide = j(f"cells.get({page}).n.offsetWidth")
            at = lift(page, -wide - 2, 0)
            app.check(f"String({rows})===String([{blank},{page},{last}])")
            app.snap("target/arrange-top")
            drop(at)
            app.check(f"String(state.tabs.filter(t=>!t.pinned).map(t=>t.id))===String([{page},{last}])")
            print("PASS tabs on top are dragged and grouped the same way")
            assert not app.errors, app.errors[:1]
        finally:
            if app.errors:
                print(str(app.errors)[:900])
            app.cleanup()


# ---- splits, folders, arrival and passkeys ----
class Hand:
    """A mouse in one chrome view, with positions read from what is drawn."""

    def __init__(self, app):
        self.app = app
        self.at = (0, 0)

    def send(self, kind, x, y, **k):
        self.app.rpc("Input.dispatchMouseEvent", type=kind, x=x, y=y, **k)
        self.at = (x, y)

    def center(self, node):
        return self.app.js(
            f"(()=>{{const r=({node}).getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]}})()"
        )

    def press(self, node):
        x, y = self.center(node) if isinstance(node, str) else node
        self.send("mouseMoved", x, y)
        self.send("mousePressed", x, y, button="left", clickCount=1)
        return x, y

    def carry(self, x, y, steps=12):
        """Move to a point with the button down, in small steps."""
        a, b = self.at
        for i in range(1, steps + 1):
            self.send("mouseMoved", a + (x - a) * i / steps, b + (y - b) * i / steps, button="left", buttons=1)
            time.sleep(0.01)

    def drop(self):
        self.send("mouseReleased", *self.at, button="left", clickCount=1)

    def click(self, node, button="left"):
        x, y = self.center(node) if isinstance(node, str) else node
        self.send("mouseMoved", x, y)
        self.send("mousePressed", x, y, button=button, clickCount=1)
        self.send("mouseReleased", x, y, button=button, clickCount=1)


class Beside:
    """Another view of a running app: a page, or the view that floats over it."""

    def __init__(self, app, find):
        def link():
            with urllib.request.urlopen(f"http://127.0.0.1:{app.port}/json/list") as r:
                return next((p["webSocketDebuggerUrl"] for p in json.load(r) if p["type"] == "page" and find(p)), None)

        self.app, self.ws = app, websocket.create_connection(wait_for(link), suppress_origin=True, timeout=20)

    def __enter__(self):
        self.shell, self.app.ws = self.app.ws, self.ws
        return self.app

    def __exit__(self, *_):
        self.app.ws = self.shell

    def close(self):
        self.ws.close()


def floating(app):
    """The view that floats over the pages, kept from losing its focus to another window."""
    if not getattr(app, "over", None):
        app.js("send('warm')")
        app.over = Beside(app, lambda p: p["title"] == "floe" and p["webSocketDebuggerUrl"] != app.link)
        with app.over:
            app.rpc("Emulation.setFocusEmulationEnabled", enabled=True)
            app.check("typeof menus==='object'")
    return app.over


STILL = "floeCurve.resting && !drag && !tileDrag && !tiling && !arranged && views.every(v=>!v.leaving && !v.dropping)"


def pages(app, url, count):
    """Leave exactly `count` tabs, each with a loaded page of its own."""
    app.check("state.tabs.length>0 && !state.setup")
    app.js("state.tabs.slice(1).forEach(t=>send({close:t.id}))")
    app.check("state.tabs.length===1")
    for i in range(count):
        if i:
            app.js("send('new')")
            app.check(f"state.tabs.length==={i + 1} && active().url==='about:blank'")
        app.js("send({go:" + json.dumps(url.replace("fixture", f"page-{i + 1}")) + "})")
        app.check("active().title==='Local fixture' && !active().loading && !active().fresh")
    app.check(STILL)
    return app.js("state.tabs.map(t=>t.id)")


def address(exe, url):
    """Exercise chrome input and real tab pages without the public network."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        j = app.js
        try:
            app.attach()
            a, b = pages(app, url, 2)
            page = Target(app.port, "/page-1")
            try:
                def select(tab):
                    j(f"cells.get({tab}).select.click()")
                    app.check(f"state.active==={tab} && address.value===active().url")

                select(a)
                j("send({pin:state.active})")
                app.check("active().pinned")
                select(b)
                select(a)
                print("PASS regular and pinned tab addresses")
                j("send('split')")
                app.check("state.panes.length===2")
                select(b)
                app.check(STILL)
                page.click(45, 45)
                app.check(f"state.active==={a} && address.value===active().url")
                print("PASS split page focus")
                j("""window.calls=[]; window.edits=[];
                  const focus=HTMLElement.prototype.focus;
                  HTMLElement.prototype.focus=function(...args){
                    if(this.matches('#address,.start input')) calls.push(this.id||'start');
                    return focus.apply(this,args)
                  };
                  document.addEventListener('input',e=>edits.push(e.target.value));
                  send('new')""")
                app.check("active().url==='about:blank' && !address.value && document.activeElement.matches('.start input')")
                key(app, "f", 70, "f")
                assert j("edits") == ["f"], j("edits")
                print("New Tab focus calls", j("calls"))
                select(a)
                j("address.focus()")
                key(app, "l", 76, "l")
                assert j("address.value==='l' && edits.length===2")
                key(app, "l", 76, "l")
                assert j("address.value==='ll' && edits.length===3")
                print("PASS first character and intentional repeat", j("calls"))
                page.js("history.pushState({}, '', '/updated')")
                app.check("active().url.endsWith('/updated')")
                assert j("address.value==='ll'")
                j("address.blur()")
                app.check("address.value===active().url")
                j("send('address')")
                app.check("document.activeElement===address && address.selectionEnd===address.value.length")
                key(app, "g", 71, "g")
                assert j("address.value==='g'")
                j("""address.dispatchEvent(new KeyboardEvent('keydown',
                  {key:'Escape',isComposing:true,bubbles:true}))""")
                assert j("address.value==='g' && document.activeElement===address")
                select(b)
                select(a)
                assert j("address.value.endsWith('/updated')")
                page.js("history.replaceState({}, '', '/replaced#anchor')")
                app.check("address.value.endsWith('/replaced#anchor')")
                assert j("calls") == ["start", "address", "address"], j("calls")
                assert not app.errors, app.errors[:1]
                print("PASS same-document navigation, blur and draft reset")
            finally:
                page.ws.close()
            app.close()
        finally:
            app.cleanup()


def tiles(exe, url):
    """The three dots of a pane, its menu, and what happens to a split around it."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        j = app.js
        hand = Hand(app)
        look = """[state.shape,...JSON.parse(lastLayout).map(b=>[b.id,b.x,b.y,b.x+b.width,b.y+b.height])]"""

        def knob(id):
            return f"views.find(v=>v.id==={id}).knob"

        def menu(id):
            view = floating(app)
            hand.click(knob(id))
            with view:
                app.check(f"typeof menus==='object' && menus.on && menus.about.pane==={id} && menus.p.value===1")
            return view

        def pick(view, words):
            with view:
                x, y = hand.center(f"[...document.querySelectorAll('.pick .o')].find(n=>n.textContent.startsWith({json.dumps(words)}))")
                hand.click((x, y))

        try:
            app.attach()
            app.rpc("Emulation.setFocusEmulationEnabled", enabled=True)
            a, b, c, d = pages(app, url, 4)
            j("window.asked=0;{const f=openMenu;openMenu=(...a)=>{asked++;f(...a)}}")

            # 1. a new tab stands alone, and the group is still there
            j(f"send({{close:{d}}});send({{close:{c}}});send({{select:{a}}});send({{dropTab:{b}}})")
            app.check(f"String(state.panes)===String([{a},{b}]) && " + STILL)
            j("send('new')")
            app.check("state.tabs.length===3 && state.panes.length===1 && active().url==='about:blank' && " + STILL)
            assert j("state.splits") == [[a, b]]
            assert not j("document.body.classList.contains('tiled')") and j("JSON.parse(lastLayout)") == []
            assert j("[...document.querySelectorAll('.tab.paned')].length") == 2
            window_shot(app, "target/tiles-alone")
            blank = j("state.active")
            for id in (a, b):
                j(f"send({{select:{id}}})")
                app.check(f"state.active==={id} && String(state.panes)===String([{a},{b}]) && JSON.parse(lastLayout).length===2 && " + STILL)
                j(f"send({{select:{blank}}})")
                app.check(f"String(state.panes)===String([{blank}]) && " + STILL)
            print("PASS a new tab opens alone, and either tab of the split brings it back")

            # 2. the dots are quiet until the pointer is there
            j(f"send({{select:{a}}})")
            app.check("state.panes.length===2 && " + STILL)
            dot = f"+getComputedStyle({knob(a)}.firstChild).opacity"
            hand.send("mouseMoved", 5, 5)
            app.check(dot + "<.3")
            hand.send("mouseMoved", *hand.center(knob(a)))
            app.check(dot + ">.75")
            boxes = j("JSON.parse(lastLayout)")
            gap = j("[...document.querySelectorAll('.knob')].map(k=>k.getBoundingClientRect().bottom)")
            assert all(y <= boxes[0]["y"] + 3 for y in gap), (gap, boxes)
            assert boxes[0]["y"] == boxes[1]["y"] and boxes[0]["height"] == boxes[1]["height"], boxes
            print("PASS the dots lie above the page and appear under the pointer")

            # 3. dragged sideways they swap, downwards they stack
            w, h, x0, y0 = j("[main.w,main.h,main.x,main.y]")
            hand.press(knob(a))
            hand.carry(x0 + w * 0.72, y0 + 30)
            app.check(f"tiling && String(tiling.panes)===String([{b},{a}]) && tiling.shape==='left' && holding")
            app.check("floeCurve.resting")
            assert j("state.panes") == [a, b], "moved before it was let go"
            assert j(f"views.find(v=>v.id==={a}).veil.value") == 1
            assert j(f"+getComputedStyle(views.find(v=>v.id==={a}).aim.lastChild).opacity") == 1
            window_shot(app, "target/tiles-swap")
            hand.carry(x0 + w * 0.5, y0 + h * 0.85)
            app.check(f"!!tiling && String(tiling.panes)===String([{b},{a}]) && tiling.shape==='top'")
            app.check("floeCurve.resting")
            window_shot(app, "target/tiles-stack")
            hand.drop()
            app.check(f"state.shape==='top' && String(state.panes)===String([{b},{a}]) && !holding && " + STILL)
            app.check("!document.querySelector('.aim')")
            _, top, bottom = j(look)
            assert top[0] == b and top[1] == bottom[1] and top[3] == bottom[3] and top[4] + 8 + 12 == bottom[2], (top, bottom)
            assert not j("horizontal.hidden") and j("vertical.hidden")
            assert j("String(getSelection())") == ""
            window_shot(app, "target/tiles-stacked")
            print("PASS dragging the dots swaps two panes and stacks them, with a preview on the way")

            # 4. back to columns by the left edge, and Escape changes nothing
            hand.press(knob(a))
            hand.carry(x0 + w * 0.1, y0 + h * 0.6)
            app.check(f"!!tiling && String(tiling.panes)===String([{a},{b}]) && tiling.shape==='left'")
            key(app, "Escape", 27)
            app.check("state.shape==='top' && !tileDrag && " + STILL)
            hand.drop()
            app.check("!asked && state.shape==='top'")
            hand.press(knob(a))
            hand.carry(x0 + w * 0.1, y0 + h * 0.6)
            hand.drop()
            app.check(f"state.shape==='left' && String(state.panes)===String([{a},{b}]) && " + STILL)
            j(f"{knob(b)}.focus()")
            key(app, "ArrowLeft", 37)
            app.check(f"String(state.panes)===String([{b},{a}]) && state.shape==='left' && " + STILL)
            key(app, "ArrowDown", 40)
            app.check(f"String(state.panes)===String([{a},{b}]) && state.shape==='top' && " + STILL)
            key(app, "ArrowUp", 38)
            app.check(f"String(state.panes)===String([{b},{a}]) && state.shape==='top' && " + STILL)
            print("PASS Escape puts a pane back, and the arrow keys move it too")

            # 5. the menu
            view = menu(b)
            with view:
                words = j("[...document.querySelectorAll('.pick .o span')].map(n=>n.textContent)")
            assert words == ["Swap panes", "Switch to horizontal", "Unsplit", "Close pane"], words
            time.sleep(0.2)
            window_shot(app, "target/tiles-menu")
            pick(view, "Switch")
            app.check(f"state.shape==='left' && String(state.panes)===String([{b},{a}]) && " + STILL)
            pick(menu(a), "Swap")
            app.check(f"String(state.panes)===String([{a},{b}]) && " + STILL)
            pick(menu(b), "Unsplit")
            app.check(f"String(state.panes)===String([{b}]) && !state.splits.length && state.tabs.length===3 && " + STILL)
            print("PASS the menu swaps, turns and ends a split")

            # 6. three panes shrink to two, and two to one page
            j(f"send({{select:{a}}});send({{dropTab:{b}}});send({{dropTab:{blank}}})")
            app.check("state.panes.length===3 && " + STILL)
            window_shot(app, "target/tiles-three")
            hand.press(knob(a))
            hand.carry(x0 + w * 0.6, y0 + h * 0.5)
            hand.carry(x0 + w * 0.5, y0 + h * 0.95)
            app.check(f"tiling?.shape==='bottom' && tiling.panes[2]==={a}")
            app.check("floeCurve.resting")
            window_shot(app, "target/tiles-three-bottom")
            hand.drop()
            app.check("state.shape==='bottom' && " + STILL)
            assert j("[vertical.offsetHeight<main.h*.6,horizontal.offsetWidth===Math.round(main.w)]") == [True, True]
            pick(menu(blank), "Close pane")
            app.check("state.tabs.length===2 && state.panes.length===2 && " + STILL)
            assert sorted(j("state.panes")) == sorted([a, b])
            j(f"send({{close:{a}}})")
            app.check(f"String(state.panes)===String([{b}]) && !state.splits.length && " + STILL)
            only = j("JSON.parse(lastLayout)")
            assert len(only) == 1 and only[0]["width"] == round(j("innerWidth") - only[0]["x"] - 8), only
            assert only[0]["height"] == round(j("innerHeight") - 16), only
            assert not j("document.body.classList.contains('tiled')") and j("lift.value") == 0
            assert j("getComputedStyle(document.querySelector('.knob')).visibility") == "hidden"
            print("PASS closing one of three leaves a split of two, and one of two leaves a full page")
            assert not app.errors, app.errors[:1]
        finally:
            if app.errors:
                print(str(app.errors)[:900])
            app.cleanup()


def folders(exe, url):
    """Folders in the list: made, named, folded, filled by hand, pinned, and kept."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        # Folders by name, with what is in them, and what lies in none.
        shelves = "JSON.stringify(state.folders.map(f=>[f.name,f.pinned,f.open,state.tabs.filter(t=>t.folder===f.id).map(t=>t.id)]))"
        rows = """[...cells,...heads].filter(([,c])=>c.n.checkVisibility({visibilityProperty:true,opacityProperty:true}))
          .map(([id,c])=>[id,c.n.getBoundingClientRect()]).sort((a,b)=>TOP()?a[1].x-b[1].x:a[1].y-b[1].y||a[1].x-b[1].x).map(a=>a[0])"""

        def cell(id):
            return f"(cells.get({id})||heads.get({id})).n"

        def empty():
            """A point in the list below everything."""
            return app.js("(()=>{const r=$('scroll').getBoundingClientRect();return [r.x+90,r.bottom-60]})()")

        def ask(node):
            app.check(STILL)
            hand.click(node, "right")
            app.check("menus.on && menus.p.value===1")
            return app.js("[...document.querySelectorAll('.pick .o span')].map(n=>n.textContent)")

        def choose(node, words):
            said = ask(node)
            assert words in said, (words, said)
            hand.click(f"[...document.querySelectorAll('.pick .o')].find(n=>n.querySelector('span').textContent==={json.dumps(words)})")
            app.check("!menus.on")

        def name(words):
            app.check("!!naming && document.activeElement.matches('.rename')")
            assert app.js("String(document.activeElement.value.slice(document.activeElement.selectionStart,document.activeElement.selectionEnd))") == app.js("document.activeElement.value")
            if words:
                app.rpc("Input.insertText", text=words)
            key(app, "Enter", 13, "\r")
            app.check("!naming")

        def carry(id, to, dx=0, dy=0):
            hand.press(cell(id))
            x, y = hand.center(to) if isinstance(to, str) else to
            hand.carry(x + dx, y + dy)
            app.check("floeCurve.resting")

        def drop():
            hand.drop()
            app.check(STILL)

        try:
            app.attach()
            app.rpc("Emulation.setFocusEmulationEnabled", enabled=True)
            j, hand = app.js, Hand(app)
            a, b, c, d = pages(app, url, 4)

            # 1. from empty space
            assert ask(empty()) == ["New tab", "Create Folder", "Pin Folder"]
            time.sleep(0.3)
            window_shot(app, "target/folders-menu-list")
            key(app, "Escape", 27)
            app.check("!menus.on && menus.p.value===0")
            choose(empty(), "Create Folder")
            name("Reading")
            app.check(shelves + """==='[["Reading",false,true,[]]]' && """ + STILL)
            reading = j("state.folders[0].id")
            print("PASS right-click on empty space makes a folder, and it is named where it lies")

            # 2. from a tab, pinned
            said = ask(cell(a))
            assert said[1] == "Move to Saved" and said[3:6] == ["Create Folder", "Pin Folder", "Move to “Reading”"], said
            time.sleep(0.3)
            window_shot(app, "target/folders-menu-tab")
            key(app, "Escape", 27)
            app.check("!menus.on && menus.p.value===0")
            choose(cell(a), "Pin Folder")
            name("")
            app.check(shelves + f"""==='[["Reading",false,true,[]],["New Folder",true,true,[{a}]]]' && """ + STILL)
            kept = j("state.folders[1].id")
            assert j(f"state.tabs.find(t=>t.id==={a}).pinned")
            y = "(n=>n.getBoundingClientRect().y)"
            assert j(f"{y}({cell(kept)})<{y}({cell(a)}) && {y}({cell(a)})<{y}($('new')) && {y}($('new'))<{y}({cell(reading)})"), "the pinned part comes first"
            print("PASS right-click on a tab pins a folder around it, above the open tabs")

            # 3. on a folder
            assert ask(cell(kept)) == ["Rename Folder", "Unpin Folder", "Create Folder", "Delete Folder"]
            time.sleep(0.3)
            window_shot(app, "target/folders-menu-folder")
            key(app, "Escape", 27)
            app.check("!menus.on")
            choose(cell(kept), "Rename Folder")
            name("Work")
            app.check("state.folders[1].name==='Work'")
            choose(cell(kept), "Rename Folder")
            app.check("!!naming && document.activeElement.matches('.rename')")
            app.rpc("Input.insertText", text="Nothing")
            key(app, "Escape", 27)
            app.check("!naming")
            assert j("state.folders[1].name") == "Work"
            print("PASS a folder is renamed, and Escape keeps its name")

            # 4. carried in and out
            carry(b, f"heads.get({reading}).hint")
            app.check(f"arranged?.folder==={reading} && heads.get({reading}).n.classList.contains('aimed')")
            window_shot(app, "target/folders-drag")
            drop()
            app.check(f"state.tabs.find(t=>t.id==={b}).folder==={reading} && " + STILL)
            carry(c, cell(b), 14, 30)
            app.check(f"arranged?.folder==={reading}")
            drop()
            app.check(f"JSON.parse({shelves})[0][3].length===2 && " + STILL)
            assert j(f"cells.get({b}).n.getBoundingClientRect().x-heads.get({reading}).n.getBoundingClientRect().x") == 14
            carry(c, cell(d), -14, 24)
            app.check("arranged?.folder===null")
            drop()
            app.check(f"state.tabs.find(t=>t.id==={c}).folder===null && " + STILL)
            carry(d, cell(a), 14, 24)
            app.check(f"arranged?.folder==={kept}")
            drop()
            app.check(f"state.tabs.find(t=>t.id==={d}).pinned && state.tabs.find(t=>t.id==={d}).folder==={kept} && " + STILL)
            carry(d, cell(c), -14, 24)
            drop()
            app.check(f"!state.tabs.find(t=>t.id==={d}).pinned && state.tabs.find(t=>t.id==={d}).folder===null && " + STILL)
            assert j("String(getSelection())") == ""
            print("PASS tabs are carried into a folder, out of it, and into a pinned one, where they are pinned")
            app.check("[...cells.values()].every(c=>c.o.value===1)")  # none stays dim after a quick next drag
            window_shot(app, "target/folders-open")

            # 5. folded on the curve
            for open in (False, True):
                path = j(f"""new Promise(done=>{{const seen=[],h=heads.get({reading}),row=cells.get({b}).n,next=cells.get({c}).n,t0=performance.now();h.fold.click();
                  (function f(){{requestAnimationFrame(now=>{{seen.push([now,next.getBoundingClientRect().y,+getComputedStyle(row).opacity]);
                  floeCurve.resting&&now-t0>120?done(seen):f()}})}})()}})""")
                app.check(f"state.folders[0].open==={str(open).lower()} && " + STILL)
                ys, os = [p[1] for p in path], [p[2] for p in path]
                turn = (lambda v: v) if open else (lambda v: v[::-1])
                assert turn(ys) == sorted(ys) and round(max(ys) - min(ys)) == 38, ys
                assert turn(os) == sorted(os) and min(os) < 0.05 and max(os) == 1, os
                assert len({round(y, 1) for y in ys}) > 8, ys
                # Slow at both ends and quick between them, like every other move.
                mid = [abs(q - p) for p, q in zip(ys, ys[1:]) if 8 < q - min(ys) < 30]
                end = [abs(q - p) for p, q in zip(ys, ys[1:]) if q - min(ys) < 4 or q - min(ys) > 34]
                assert max(mid) > 2 * sum(end) / len(end), (mid, end)
            print("PASS a folder folds and opens on the S-curve, and what is below moves with it")

            # 6. into a closed one
            hand.click(f"heads.get({reading}).fold")
            app.check("!state.folders[0].open && " + STILL)
            assert b not in j(rows)
            carry(c, cell(reading))
            app.check(f"arranged?.folder==={reading}")
            window_shot(app, "target/folders-drag-closed")
            drop()
            app.check(f"state.tabs.find(t=>t.id==={c}).folder==={reading} && !state.folders[0].open && " + STILL)
            assert c not in j(rows)
            window_shot(app, "target/folders-closed")
            choose(cell(d), "Move to “Reading”")
            app.check(f"JSON.parse({shelves})[0][3].length===3 && " + STILL)
            print("PASS a closed folder takes tabs by hand and from the menu, and stays closed")

            # 7. a split goes in whole
            hand.click(f"heads.get({reading}).fold")
            app.check("state.folders[0].open && " + STILL)
            j(f"send({{select:{b}}});send({{dropTab:{c}}})")
            app.check("state.panes.length===2 && " + STILL)
            choose(cell(b), "Move to regular tabs")
            app.check(f"[{b},{c}].every(id=>state.tabs.find(t=>t.id===id).folder===null) && state.panes.length===2 && " + STILL)
            choose(cell(c), "Move to “Work”")
            app.check(f"[{b},{c}].every(id=>state.tabs.find(t=>t.id===id).folder==={kept}) && state.panes.length===2 && " + STILL)
            window_shot(app, "target/folders-split")
            choose(cell(c), "Take out of Split View")
            app.check("!state.splits.length && " + STILL)

            # 8. another container has its own
            j("send({addWorkspace:['Garden','moss']})")
            app.check("state.spaces.length===2 && state.spaces[1][0]===state.current && !state.folders.length && " + STILL)
            choose(empty(), "Pin Folder")
            name("Seeds")
            app.check("""state.folders.map(f=>f.name).join()==='Seeds'""")
            j("send({workspace:state.spaces[0][0]})")
            app.check("state.folders.map(f=>f.name).join()==='Reading,Work' && " + STILL)
            print("PASS each container has folders of its own, and a split moves as one")

            # 9. everything closed, and floe started again
            for id in (b, c, a):
                action = "remove" if j(f"cells.get({id}).tab.pinned") else "close"
                j(f"cells.get({id}).{action}.click()")
                app.check(f"!state.tabs.some(t=>t.id==={id}) && " + STILL)
            app.check("state.folders.length===2")
            j("send({select:state.tabs[0].id})")
            choose(cell(d), "Move to “Work”")
            app.check(f"JSON.parse({shelves})[1][3].length===1")
            j("send('new')")
            app.check("state.tabs.length===2 && " + STILL)
            j("send('closeAll')")
            app.check("state.folders.map(f=>f.name).join()==='Work' && " + STILL)
            hand.click(f"heads.get({kept}).fold")
            app.check("!state.folders[0].open && " + STILL)
            app.close()
            app = App(exe, Path(folder), None)
            app.attach()
            app.rpc("Emulation.setFocusEmulationEnabled", enabled=True)
            j, hand = app.js, Hand(app)
            app.check(STILL)
            home, garden = j("state.spaces.map(s=>s[0])")
            for one, want in ((home, [["Work", True, False]]), (garden, [["Seeds", True, True]])):
                j(f"send({{workspace:{one}}})")
                app.check(f"state.current==={one} && " + STILL)
                assert [f[:3] for f in json.loads(j(shelves))] == want, j(shelves)
            j(f"send({{workspace:{home}}})")
            app.check(f"state.current==={home} && " + STILL)
            assert j("state.tabs.filter(t=>t.folder===state.folders[0].id && t.pinned).length") == 1
            window_shot(app, "target/folders-restart")
            print("PASS pinned folders outlast their tabs and a restart, in their own container")

            # 10. unpinned and deleted, and the tabs stay
            work, tab = j("[state.folders[0].id,state.tabs.find(t=>t.folder!==null).id]")
            choose(cell(work), "Unpin Folder")
            app.check(f"!state.folders[0].pinned && !state.tabs.find(t=>t.id==={tab}).pinned && " + STILL)
            choose(cell(work), "Pin Folder")
            app.check(f"state.folders[0].pinned && state.tabs.find(t=>t.id==={tab}).pinned && " + STILL)
            hand.click(f"heads.get({work}).fold")
            app.check("state.folders[0].open && " + STILL)

            # 11. the bar on top has them too
            j("send({preferences:change('tabs','top')})")
            app.check("TOP() && tabsUp.value===1 && " + STILL)
            window_shot(app, "target/folders-top")
            assert j(f"heads.get({work}).n.getBoundingClientRect().right<=cells.get({tab}).n.getBoundingClientRect().x")
            wide = j("geometry.width")
            hand.click(f"heads.get({work}).fold")
            app.check(f"!state.folders[0].open && geometry.width<{wide} && " + STILL)
            view = floating(app)
            hand.click(cell(work), "right")
            with view:
                app.check(f"menus.on && menus.about.folder==={work} && menus.p.value===1")
                assert j("[...document.querySelectorAll('.pick .o span')].map(n=>n.textContent)")[0] == "Rename Folder"
                window_shot(app, "target/folders-top-menu")
                hand.click("[...document.querySelectorAll('.pick .o')].at(-1)")
            app.check(f"!state.folders.length && state.tabs.some(t=>t.id==={tab}) && " + STILL)
            print("PASS the top bar folds a folder too, and deleting one keeps its tabs")
            assert not app.errors, app.errors[:1]
        finally:
            if app.errors:
                print(str(app.errors)[:900])
            app.cleanup()


def arrival(exe, url):
    """A page takes over from its skeleton: no lines for a fast one, no flash, no jump."""
    from PIL import ImageChops, ImageStat

    # What the chrome draws of a page on its way, one entry per frame.
    watch = """(()=>{window.seen=[];window.over=false;(function f(){const v=views.find(v=>v.id===state.active),s=v?.skel,r=v?.n.getBoundingClientRect();
      window.seen.push([Math.round(performance.now()),!!s,!!s&&!s.classList.contains('bare'),r?[r.x,r.y,r.width,r.height].map(Math.round).join():'',
        s?[...s.querySelectorAll('.sk')].map(n=>+(+getComputedStyle(n).opacity).toFixed(3)):[],lastLayout]);
      if(!window.over)requestAnimationFrame(f)})();return 0})()"""

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        j = app.js

        def opens(path, wait, name=None):
            """Open a page in a new tab. Every frame of the window until it rests."""
            j("send('new')")
            app.check("active().url==='about:blank' && " + STILL)
            time.sleep(0.5)
            j(watch)
            j("send({go:" + json.dumps(url.replace("fixture", path)) + "})")
            frames, began = [], time.perf_counter()
            # A busy machine may not even have begun to load it by then.
            there = f"active().url.endsWith('/{path}') && !active().loading && !active().fresh && !document.querySelector('.skel') && " + STILL
            while (gone := time.perf_counter() - began) < wait or (gone < 20 and not j(there)):
                frames.append((gone, window_shot(app, None)))
            app.check(there)
            j("window.over=true")
            time.sleep(0.3)
            end = window_shot(app, name)
            x, y, w, h = [int(v) for v in j("[main.x,main.y,main.w,main.h]")]
            box = (x + 12, y + 12, x + w - 24, y + h - 12)
            tones = [ImageStat.Stat(f.crop(box).convert("L")).mean[0] for _, f in frames]
            away = [sum(ImageStat.Stat(ImageChops.difference(f.crop(box), end.crop(box))).mean) / 3 for _, f in frames]
            return j("window.seen"), frames, tones, away

        def calm(name, away):
            """Once a page starts to show it only ever comes closer to how it ends."""
            top = max(range(len(away)), key=lambda i: (away[i] > away[0] * 0.97, i))
            for p, q in zip(away[top:], away[top + 1 :]):
                assert q <= p + 1.5, (name, [round(v, 1) for v in away])

        try:
            app.attach()
            app.rpc("Emulation.setFocusEmulationEnabled", enabled=True)
            app.check("state.tabs.length>0 && !state.setup && " + STILL)
            j("choose('appearance','dark')")

            for i in range(4):
                seen, _, _, away = opens(f"flat-dark-{i}", 1.1)
                assert any(s[1] for s in seen), "nothing was held under the page"
                assert not any(s[2] for s in seen), "a fast page showed the lines of a skeleton"
                assert len({s[3] for s in seen if s[1]}) == 1, "the page moved while it opened"
                calm(f"fast {i}", away)
            print("PASS four fast pages: no skeleton lines, no jump, never further from the end")

            # No light frame on the way to a dark page, and no dark one on the way to a light one.
            for path, tone in (("flat-dark-t", "dark"), ("flat-scheme", "dark"), ("flat-light", "light"), ("flat-none", "light")):
                for look in ("dark", "light"):
                    j(f"choose('appearance','{look}')")
                    app.check(f"state.prefs.appearance==='{look}'")
                    seen, frames, tones, away = opens(f"{path}-{look}", 1.1)
                    calm(path, away)
                    # From the scenery straight to the page, past nothing lighter or darker.
                    low, high = sorted((tones[0], tones[-1]))
                    assert all(low - 5 < t < high + 5 for t in tones), (path, look, [round(t) for t in tones])
                    assert (tones[-1] < 40) == (tone == "dark"), (path, tones[-1])
                    assert len({round(t) for t in tones if low + 4 < t < high - 4}) >= 2, ("no fade", path, [round(t) for t in tones])
            print("PASS dark, light, bare and dark-scheme pages in both looks: no flash")

            j("choose('appearance','dark')")
            seen, frames, tones, away = opens("slow-page", 3.2, "target/arrival-end")
            up = [s for s in seen if s[1]]
            bones = [s for s in up if s[2]]
            assert bones and 200 <= bones[0][0] - up[0][0] <= 420, (up[0][0], bones[0][0] if bones else None)
            assert len({s[3] for s in up}) == 1 and len({s[5] for s in seen}) <= 2
            # Line by line: a later one is never ahead of an earlier one while they come.
            coming = [s[4] for s in bones if bones[0][0] + 20 < s[0] < bones[0][0] + 260]
            assert coming and all(a >= b - 0.02 for o in coming for a, b in zip(o, o[1:])), coming[:3]
            assert any(o[0] - o[-1] > 0.15 for o in coming), "the lines came all at once"
            calm("slow", away)
            # Between the skeleton and the page there are frames of both.
            still = next(i for i, (t, _) in enumerate(frames) if t > 1.4)
            mixed = [i for i, a in enumerate(away) if i > still and away[still] * 0.1 < a < away[still] * 0.9]
            assert len(mixed) >= 2, [round(a, 1) for a in away]
            shots = [next(f for t, f in frames if t > 1.2), frames[mixed[len(mixed) // 2]][1]]
            for n, image in zip(("skeleton", "between"), shots):
                image.save(f"target/arrival-{n}.png")
            print("PASS a slow page: lines after", bones[0][0] - up[0][0], "ms, one after the other, then a cross-fade of", len(mixed), "frames")

            # A second visit to an open tab waits for nothing.
            first, last = j("[state.tabs.at(-2).id,state.active]")
            j(watch)
            j(f"send({{select:{first}}})")
            app.check(f"state.active==={first} && " + STILL)
            j(f"send({{select:{last}}})")
            app.check(f"state.active==={last} && " + STILL)
            j("window.over=true")
            assert not any(s[1] for s in j("window.seen")), "a page that is there got a skeleton"
            print("PASS going back to an open tab shows it at once")

            app.rpc("Emulation.setEmulatedMedia", features=[{"name": "prefers-reduced-motion", "value": "reduce"}])
            app.check("reduced()")
            seen, _, _, _ = opens("flat-dark-calm", 1.0)
            assert not any(s[2] for s in seen)
            assert not app.errors, app.errors[:1]
            print("PASS the same with reduced motion")
        finally:
            if app.errors:
                print(str(app.errors)[:900])
            app.cleanup()


def passkeys_virtual(exe, url):
    """Repeatable WebView2 checks without opening Windows Security."""
    passkeys(exe, url, virtual_only=True)


def passkeys(exe, url, virtual_only=False):
    """WebAuthn in a page of floe: the engine's own, up to the Windows dialog."""
    import ctypes
    from ctypes import wintypes

    user = ctypes.windll.user32

    def windows():
        """Visible credential dialog handles. Never capture their contents."""
        found = set()

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def visitor(hwnd, _):
            if user.IsWindowVisible(wintypes.HWND(hwnd)):
                kind = ctypes.create_unicode_buffer(80)
                user.GetClassNameW(wintypes.HWND(hwnd), kind, 80)
                if "Credential" in kind.value:
                    found.add(hwnd)
            return True

        user.EnumWindows(visitor, 0)
        return found

    make = """(o=>navigator.credentials.create({signal:window.stop?.signal,publicKey:{challenge:new Uint8Array(32),rp:{name:'floe test',id:'localhost'},
      user:{id:new Uint8Array(8).fill(7),name:'test',displayName:'test'},pubKeyCredParams:[{type:'public-key',alg:-7},{type:'public-key',alg:-257}],
      authenticatorSelection:{residentKey:'required',userVerification:'required'},timeout:60000}}))()"""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        try:
            app.attach()
            app.check("state.tabs.length>0 && !state.setup")
            # An address in numbers can have no passkeys. A name can.
            site = url.replace("127.0.0.1", "localhost").replace("fixture", "flat-light")
            app.js("send({go:" + json.dumps(site) + "})")
            app.check("active().title==='Flat' && !active().loading")
            page = Beside(app, lambda p: p["url"] == site)
            with page:
                app.rpc("Emulation.setFocusEmulationEnabled", enabled=True)
                has = app.js("""(async()=>({secure:isSecureContext,kind:typeof PublicKeyCredential,
                  native:/\\[native code\\]/.test(Function.prototype.toString.call(navigator.credentials.create))&&/\\[native code\\]/.test(Function.prototype.toString.call(navigator.credentials.get)),
                  hello:await PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable(),
                  offered:await PublicKeyCredential.isConditionalMediationAvailable()}))()""")
                assert has["secure"] and has["kind"] == "function" and has["native"], has
                print("PASS a page has the engine's own WebAuthn. Windows Hello:", has["hello"], "in the address field:", has["offered"])

                app.rpc("WebAuthn.enable")
                app.rpc("WebAuthn.addVirtualAuthenticator", options={
                    "protocol": "ctap2", "transport": "internal", "hasResidentKey": True, "hasUserVerification": True,
                    "isUserVerified": True, "automaticPresenceSimulation": True})
                # Exercise the engine's RP checks before and after registration.
                # Only booleans and exception names leave the page.
                bad = make.replace("id:'localhost'", "id:'unrelated.invalid'")
                assert app.js(bad + ".then(()=>false,e=>e.name)") == "SecurityError"
                done = app.js("""(async()=>{const a=await %s;
                  const b=await navigator.credentials.get({publicKey:{challenge:new Uint8Array(32).fill(3),rpId:'localhost',userVerification:'required'}});
                  const origin=c=>JSON.parse(new TextDecoder().decode(c.response.clientDataJSON)).origin===location.origin;
                  return a.type==='public-key' && a.authenticatorAttachment==='platform' && a.id===b.id &&
                    b.response.signature.byteLength>60 && new Uint8Array(b.response.userHandle)[0]===7 &&
                    origin(a) && origin(b)})()""" % make)
                assert done is True
                assert app.js("""navigator.credentials.get({publicKey:{challenge:new Uint8Array(32),rpId:'unrelated.invalid'}})
                  .then(()=>false,e=>e.name)""") == "SecurityError"
                app.rpc("WebAuthn.disable")
                print("PASS virtual registration and sign-in, both origins match, unrelated RP IDs rejected")
            if virtual_only:
                page.close()
                return
            with page:
                # Only abort this request. Never interact with another app's prompt.
                before = windows()
                assert not before, "Windows Security is already open"
                app.rpc("Runtime.evaluate", userGesture=True, expression="window.stop=new AbortController();window.end=null;%s.then(()=>end='made',e=>end=e.name);0" % make)
                try:
                    fresh = wait_for(windows, 12)
                    time.sleep(0.8)
                    assert app.js("end") is None, app.js("end")
                finally:
                    app.js("stop.abort()")
                    app.check("end!==null")
                assert app.js("end") == "AbortError", app.js("end")
                wait_for(lambda: not (windows() & fresh))
                print("PASS the request reaches Windows and can be called back")
            page.close()
        finally:
            app.cleanup()


def shot(app):
    from PIL import Image

    data = app.rpc("Page.captureScreenshot")["data"]
    return Image.open(io.BytesIO(base64.b64decode(data))).convert("RGB")


def field_profile(app):
    """Brightness of every row inside the start field, away from its words.

    The picture behind is swapped for one flat color, so whatever changes from
    row to row is drawn by the field itself.
    """
    from PIL import ImageStat

    app.check("!document.querySelector('.start').getAnimations({subtree:true}).length")
    x, y, w, h = app.js(
        "(()=>{const r=document.querySelector('.start form').getBoundingClientRect();return [r.x,r.y,r.width,r.height]})()"
    )
    app.js(
        "$('scenery').style.cssText+=';background:#c9764f';for(const n of $('scenery').children)n.style.visibility='hidden';0"
    )
    time.sleep(0.4)
    image = shot(app)
    app.js(
        "$('scenery').style.background='';for(const n of $('scenery').children)n.style.visibility='';0"
    )
    box = (int(x + w * 0.6), int(y) + 4, int(x + w * 0.9), int(y + h) - 4)
    part = image.crop(box).convert("L")
    return [
        ImageStat.Stat(part.crop((0, i, part.width, i + 1))).mean[0]
        for i in range(part.height)
    ]


PHASES = [
    (6, "dawn"),
    (9.5, "morning"),
    (14, "afternoon"),
    (18, "golden"),
    (19.5, "dusk"),
    (23, "night"),
]


def scenery(exe, url):
    """The country behind a new tab: its light, its life, its end, and the field on it."""
    from PIL import ImageChops, ImageStat

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        j = app.js
        try:
            app.attach()
            app.look()
            app.check("scenic && !!$('scenery').dataset.phase")
            now = time.localtime()
            late = j("daylight.now.minute") - now.tm_hour * 60 - now.tm_min
            assert abs(late) <= 1 or abs(late) >= 1438, late
            print("PASS follows the local clock:", j("$('scenery').dataset.phase"))

            for tone in ("light", "dark"):
                j(f"choose('appearance','{tone}')")
                for value in (0, 50, 100):
                    j(f"choose('clarity',{value})")
                    app.check(f"state.prefs.clarity==={value}")
                    rows = field_profile(app)
                    spread = max(rows) - min(rows)
                    assert spread < 9, (tone, value, spread, [round(r) for r in rows])
            print("PASS search field is one even surface at 0, 50 and 100, light and dark")

            seen = {}
            for hour, phase in PHASES:
                j(f"daylight.preview({hour * 60})")
                app.check(f"$('scenery').dataset.phase==='{phase}'")
                for tone in ("light", "dark"):
                    j(f"choose('appearance','{tone}');sky.clock=14")
                    app.check(f"state.prefs.appearance==='{tone}'")
                    time.sleep(0.6)
                    image = shot(app)
                    if tone == "light":
                        seen[phase] = image
                    image.save(f"target/scenery-{tone}-{phase}.png")
            frames = list(seen.values())
            for a, b in zip(frames, frames[1:] + frames[:1]):
                assert sum(ImageStat.Stat(ImageChops.difference(a, b)).mean) > 12
            print("PASS six phases, each with its own light")

            # Everything moves by itself, and the field does not.
            words = "JSON.stringify(document.querySelector('.start form').getBoundingClientRect())"
            for hour in (14, 23):
                j(f"daylight.preview({hour * 60});sky.clock=8")
                time.sleep(0.6)
                still, a = j(words), shot(app)
                time.sleep(2.5)
                assert j(words) == still
                delta = ImageChops.difference(a, shot(app)).convert("L")
                for name, box in {
                    "sky": (420, 60, 860, 280),
                    "trees": (900, 0, 1220, 150),
                    "water": (300, 590, 1200, 740),
                }.items():
                    part = delta.crop(box).point(lambda v: 255 * (v > 3))
                    share = ImageStat.Stat(part).mean[0] / 255
                    assert share > 0.002, (hour, name, share)
            print("PASS clouds, trees and water move, the field stays still")

            app.rpc(
                "Emulation.setEmulatedMedia",
                features=[{"name": "prefers-reduced-motion", "value": "reduce"}],
            )
            app.check("reduced() && !$('scenery').classList.contains('living')")
            time.sleep(0.4)
            j("document.activeElement.blur()")
            a = shot(app)
            time.sleep(1)
            assert not ImageChops.difference(a, shot(app)).getbbox()
            app.rpc("Emulation.setEmulatedMedia", features=[])
            app.check("$('scenery').classList.contains('living')")
            print("PASS a still picture with reduced motion")

            # It stays painted for the next new tab, and is given back after a while.
            j(f"sky.keep=2000;send({{go:{json.dumps(url)}}})")
            app.check("active().title==='Local fixture' && !scenic")
            assert j("!!$('scenery').dataset.phase && document.querySelector('.sky-land').width>0")
            app.check(
                "!$('scenery').dataset.phase && !$('scenery').classList.contains('living') && "
                "[...$('scenery').querySelectorAll('canvas')].every(c=>!c.width&&!c.height)"
            )
            j(
                "window.frames_=0;const old=CanvasRenderingContext2D.prototype.clearRect;"
                "CanvasRenderingContext2D.prototype.clearRect=function(...a){frames_++;return old.apply(this,a)};0"
            )
            time.sleep(1)
            assert j("frames_") == 0
            j("send('new')")
            app.check("scenic && $('scenery').dataset.phase==='night'")
            # It moves while the layers are still being painted. Count one second.
            j("frames_=0")
            time.sleep(1)
            drawn = j("frames_")
            assert 15 < drawn < 45, drawn
            print("PASS nothing left on a web page, back on a new tab")
            assert not app.errors, app.errors[:1]
        finally:
            if app.errors:
                print(str(app.errors)[:900])
            app.cleanup()


# The size of the picture on every frame while something opens a new tab.
STEADY = """(async(act,moves)=>{
  const view=document.querySelector('.sky-view'),out=[],t0=performance.now();let k=0;act();
  await new Promise(done=>(function frame(){
    const t=performance.now()-t0;
    if(moves&&t>40&&t<900&&k++%3===0)dispatchEvent(new PointerEvent('pointermove',{clientX:200+t,clientY:150+t/3}));
    const r=view.getBoundingClientRect(),w=view.offsetWidth,s=getComputedStyle($('scenery'));
    if(scenic&&w)out.push([+(r.width/w).toFixed(3),+(r.height/view.offsetHeight).toFixed(3),w,view.offsetHeight,
      $('air').width,s.filter,s.scale,s.transitionProperty].join());
    t<1900?requestAnimationFrame(frame):done()})());
  return {frames:out.length,sizes:[...new Set(out)]}})"""


def places(exe, url):
    """One steady picture, four places, a picture of one's own, and the mark of a new tab."""
    from PIL import Image, ImageChops, ImageStat

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root = Path(folder)
        app = App(exe, root, url)
        j = app.js
        kept = root / "floe/background.image"
        def saved():
            sealed(root / "floe/preferences.json", '"scene"', '"tab_icon"')
            return j("state.prefs")
        mark = "document.querySelector('.tab.active .mark')"
        try:
            app.attach()
            app.look()
            app.check("active().title==='Local fixture' && !scenic")
            time.sleep(0.6)
            for label, before, moves in (
                ("from a page", "", 0),
                ("with the pointer moving", "", 1),
                ("from Settings", "send('settings')", 0),
                ("from Settings, pointer moving", "send('settings')", 1),
            ):
                if before:
                    j(before)
                    settings_ready(app)
                    time.sleep(0.6)
                seen = j(STEADY + f"(()=>send('new'),{moves})")
                assert seen["frames"] > 5 and len(seen["sizes"]) == 1, (label, seen)
                assert seen["sizes"][0].startswith("1,1,"), (label, seen)
                j("send('closeActive')")
                app.check("active().url!=='about:blank'")
                time.sleep(0.6)
                if before:
                    j("send('closeActive')")
                    app.check("!scenic")
                    time.sleep(0.6)
            # A window that changes its size only ever changes it once.
            j("send('new')")
            app.check("scenic && !!$('scenery').dataset.phase")
            assert len(j(STEADY + "(()=>dispatchEvent(new Event('resize')),0)")["sizes"]) == 1
            print("PASS a new tab keeps one scale on every frame:", seen["frames"], "frames,", seen["sizes"])

            # Chosen by hand, in Settings.
            assert j(mark + ".dataset.icon") == "blank blossom"
            j("daylight.preview(840);choose('appearance','light');0")
            faces_ = {}
            for place, icon in (("bamboo", "leaf"), ("alpine", "snow"), ("coast", "wave"), ("sakura", "blossom")):
                j("send('settings')")
                settings_ready(app)
                j("openRow(settings.querySelector('[data-row=scene]'),true)")
                app.check("[...document.querySelectorAll('.scenes canvas')].every(c=>c.classList.contains('there'))")
                click(app, f".scenes [data-v={place}]")
                app.check(f"state.prefs.scene==='{place}' && $('scenery').dataset.place==='{place}'")
                assert saved()["scene"] == place
                j("send('closeActive')")
                app.check("active().url==='about:blank' && floeCurve.resting")
                app.check(f"{mark}.dataset.icon==='blank {icon}' && !!{mark}.querySelector('svg.{icon}')")
                for hour, phase in ((6, "dawn"), (14, "afternoon"), (19.5, "dusk"), (23, "night")):
                    j(f"daylight.preview({hour * 60});sky.clock=14;0")
                    app.check(f"$('scenery').dataset.phase==='{phase}' && daylight.now.scene==='{place}'")
                    time.sleep(0.45)
                    faces_[place, phase] = shot(app)
                    faces_[place, phase].save(f"target/place-{place}-{phase}.png")
            names = list(faces_)
            apart = min(
                sum(ImageStat.Stat(ImageChops.difference(faces_[a], faces_[b])).mean)
                for i, a in enumerate(names)
                for b in names[:i]
                if a[0] == b[0] or a[1] == b[1]
            )
            assert apart > 12, apart
            print("PASS 4 places x 4 hours, none like another:", round(apart), "at least, and the mark follows")

            # What falls and what drifts goes on by itself.
            for place in ("sakura", "bamboo", "alpine", "coast"):
                j(f"choose('scene','{place}');daylight.preview(840);0")
                app.check(f"$('scenery').dataset.place==='{place}' && $('scenery').classList.contains('living')")
                time.sleep(1)
                a = shot(app)
                time.sleep(1.2)
                share = ImageStat.Stat(
                    ImageChops.difference(a, shot(app)).convert("L").point(lambda v: 255 * (v > 3))
                ).mean[0] / 255
                assert share > 0.004, (place, share)
            print("PASS every place moves")

            # The mark is a choice of its own.
            j("choose('scene','coast');0")
            for icon in ("leaf", "dot", "none", "auto"):
                j("send('settings')")
                settings_ready(app)
                j("openRow(settings.querySelector('[data-row=icon]'),true)")
                click(app, f".glyphs [data-v={icon}]")
                app.check(f"state.prefs.tab_icon==='{icon}'")
                assert saved()["tab_icon"] == icon
                # The slab rests under the choice, and no two choices look alike.
                app.check(f"""(()=>{{const g=document.querySelector('.glyphs'),b=getComputedStyle(g,'::before'),
                    m=new DOMMatrix(b.transform),t=g.querySelector('[data-v={icon}]');
                    return Math.abs(m.e-t.offsetLeft)<1&&Math.abs(m.f-t.offsetTop)<1&&Math.abs(parseFloat(b.width)-t.offsetWidth)<1}})()""")
                assert j("new Set([...document.querySelectorAll('.glyphs .mark')].map(m=>m.innerHTML)).size") == 7
                assert j("document.querySelector('[data-row=icon] .value svg')?.classList.contains('wave')??false") == (icon == "auto")
                j("send('closeActive')")
                want = "wave" if icon == "auto" else icon
                app.check(f"active().url==='about:blank' && {mark}.dataset.icon==='blank {want}'")
                if icon == "none":
                    app.check("floeCurve.resting")
                    x = j("[document.querySelector('.tab.active .label'),document.querySelector('.tab.active')].map(n=>n.getBoundingClientRect().x)")
                    assert j(f"getComputedStyle({mark}).display") == "none" and x[0] - x[1] < 14, x
                elif icon != "auto":
                    j("choose('scene','alpine');0")
                    app.check(f"$('scenery').dataset.place==='alpine' && {mark}.dataset.icon==='blank {icon}'")
                    j("choose('scene','coast');0")
                    app.check("$('scenery').dataset.place==='coast'")
            print("PASS leaf, dot, none and back to the place's own mark, through a change of place")

            # A picture of one's own, larger than any window and with a clear part.
            photo = root / "photo.png"
            big = Image.new("RGBA", (4000, 2500), (24, 120, 90, 255))
            big.paste((230, 90, 40, 255), (0, 0, 2000, 2500))
            big.save(photo)
            (root / "notes.png").write_bytes(b"not a picture at all")
            j("send('settings')")
            settings_ready(app)
            j("openRow(settings.querySelector('[data-row=scene]'),true)")
            app.check("!!document.querySelector('.places .add').offsetHeight && !document.querySelector('.scenes [data-v=custom]')")

            def upload(path):
                app.rpc("DOM.enable")
                node = app.rpc("Runtime.evaluate", expression="document.querySelector('.places input')")["result"]["objectId"]
                app.rpc("DOM.setFileInputFiles", files=[str(path)], objectId=node)

            upload(root / "notes.png")
            app.check("/can’t be opened/.test($('message').textContent)")
            assert not kept.exists() and saved()["scene"] == "coast"
            upload(photo)
            app.check("state.prefs.scene==='custom' && !!state.backdrop && $('scenery').dataset.place==='custom'")
            sealed(kept)
            assert j("own.get().then(({img})=>Math.max(img.width,img.height))") == 2560
            assert saved()["scene"] == "custom"
            wait_for(lambda: j("!$('message').textContent"), 1.5)  # what went wrong before is over
            app.check("document.querySelector('.scenes [data-v=custom] canvas')?.classList.contains('there')")
            time.sleep(0.5)
            shot(app).save("target/place-settings.png")
            j("send('closeActive')")
            app.check("active().url==='about:blank' && floeCurve.resting")
            assert j(mark + ".dataset.icon") == "blank none" and j(f"getComputedStyle({mark}).display") == "none"
            time.sleep(1)
            image = shot(app).convert("RGB")
            image.save("target/place-custom.png")
            assert abs(image.getpixel((500, 100))[0] - 230) < 6 and abs(image.getpixel((1000, 100))[1] - 120) < 6
            assert not j("$('scenery').classList.contains('living')")
            time.sleep(0.8)
            again = ImageChops.difference(image, shot(app).convert("RGB")).crop((300, 0, 1200, 300)).getbbox()
            assert not again, again
            j("choose('icon','snow');0")
            app.check(f"{mark}.dataset.icon==='blank snow'")
            print("PASS own picture: made smaller, saved, shown whole and still, no mark until one is chosen")

            app.close()
            app = App(exe, root, None, keep=True)
            j = app.js
            app.attach()
            app.check("scenic && $('scenery').dataset.place==='custom' && !!$('scenery').dataset.phase")
            app.check(f"{mark}.dataset.icon==='blank snow'")
            time.sleep(0.8)
            assert abs(shot(app).convert("RGB").getpixel((500, 100))[0] - 230) < 6
            j("choose('icon','auto');send('settings')")
            settings_ready(app)
            j("openRow(settings.querySelector('[data-row=scene]'),true)")
            click(app, ".places .erase")
            app.check("state.prefs.scene==='sakura' && !state.backdrop && $('scenery').dataset.place==='sakura'")
            assert not kept.exists()
            app.check("!document.querySelector('.scenes [data-v=custom]') && !!document.querySelector('.places .add').offsetHeight")
            j("send('closeActive')")
            app.check(f"{mark}.dataset.icon==='blank blossom'")
            print("PASS own picture survives a restart, and removing it brings back the first place")
            assert not app.errors, app.errors[:1]
        finally:
            if app.errors:
                print(str(app.errors)[:900])
            app.cleanup()


def widgets(exe, url):
    """Exercise real chrome IPC and pointer capture without a school account."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root = Path(folder)
        app = App(exe, root, None)
        j = app.js
        try:
            app.attach()
            app.check("scenic && floeCurve.resting && !!document.querySelector('.customize')")
            assert j("document.querySelector('.start form input').placeholder") == "Google or address"
            assert not j("document.querySelector('.home-widget') || /take me to/i.test(document.querySelector('.start').outerHTML)")
            click(app, ".customize")
            app.check("!!document.querySelector('.widget-picker.expanded')")
            # The card says what it does and shows nobody's coursework.
            card = j("document.querySelector('.widget-option').innerText")
            assert "Connect your school" in card, card
            for made_up in ("Field notes", "Composition", "Biology", "Studio Art", "pts", "In 3 hr"):
                assert made_up not in card, card
            assert j("document.querySelectorAll('.widget-picker :is(.canvas-row,time)').length") == 0
            # One solid thing to do, and a sign that can be told from the paper.
            paint = j("""(()=>{const s=q=>getComputedStyle(document.querySelector('.widget-option '+q));
                return [s('.widget-action').backgroundColor,s('.widget-sign').backgroundColor,s('.widget-sign').width,s('.widget-sign').height]})()""")
            assert not any("rgba" in p or p == "transparent" for p in paint[:2]) and paint[2:] == ["32px", "32px"], paint
            time.sleep(0.5)
            app.snap("target/widgets-picker")
            click(app, ".widget-option button")
            app.check("!!document.querySelector('.canvas-form')")
            j("""document.querySelector('.canvas-form input').value='http://example.invalid';
                 document.querySelector('.canvas-form input[type=password]').value='example-only';0""")
            click(app, ".canvas-connect")
            app.check("document.querySelector('.canvas-message').innerText.includes('HTTPS')")
            assert not j("document.querySelector('.canvas-form input[type=password]').value")
            assert not (root / "floe/canvas.json").exists()
            assert "example-only" not in str(app.lines)
            sealed(root / "floe/preferences.json", "example-only")
            print("PASS clean New Tab, picker, setup, HTTPS and token isolation")
            clear = """(()=>{const r=document.querySelector('.home-widget').getBoundingClientRect(),
                f=document.querySelector('.start form').getBoundingClientRect();
                return r.bottom<=f.top||r.top>=f.bottom||r.right<=f.left||r.left>=f.right})()"""
            assert j(clear)
            before = j("state.prefs.widgets.canvas")
            x, y = j("(()=>{const r=document.querySelector('.widget-grip').getBoundingClientRect();return [r.x+32,r.y+15]})()")
            for kind, dx, dy in [("mousePressed", 0, 0), ("mouseMoved", 170, 200),
                                 ("mouseMoved", 220, 440), ("mouseReleased", 220, 440)]:
                app.rpc("Input.dispatchMouseEvent", type=kind, x=x+dx, y=y+dy,
                        button="left", buttons=int(kind != "mouseReleased"), clickCount=1)
                assert j(clear)
            app.check(f"!holding && String(state.prefs.widgets.canvas)!==String({before})")
            assert not j("String(getSelection())")
            sealed(root / "floe/preferences.json", '"widgets"')
            saved = j("state.prefs")
            assert saved["widgets"]["canvas"] != before
            print("PASS drag, search exclusion, no text selection, saved layout", saved["widgets"])
            j("receiveCanvas({connected:true,items:[]})")
            assert "caught up" in j("document.querySelector('.widget-body').innerText")
            click(app, ".home-widget [title='Refresh Canvas']")
            app.check("!!document.querySelector('.canvas-form')")
            j("receiveCanvas({connected:true,items:[{title:'<b>Lab</b>',course:'Chemistry',points:10,due:Date.now()+3600000,url:" + json.dumps(url) + "}]})")
            assert j("document.querySelector('.widget-body .canvas-row b').textContent") == "<b>Lab</b>"
            click(app, ".widget-body .canvas-row")
            app.check("active().title==='Local fixture'")
            j("send('new')")
            app.check("!!document.querySelector('.home-widget') && floeCurve.resting")
            assert j(clear)
            click(app, ".customize")
            click(app, ".widget-option button")
            app.check("!state.prefs.widgets.canvas && !document.querySelector('.home-widget')")
            assert not app.errors, app.errors[:1]
            print("PASS empty, refresh, sample item navigation, reopen and remove")
        finally:
            app.cleanup()


def pins(exe, url):
    """Saved pins own no native page until selected. Closing releases the target."""
    media = url.replace("/fixture", "/media?pin")
    icon = url + "-icon"

    def targets():
        with urllib.request.urlopen(f"http://127.0.0.1:{app.port}/json/list") as r:
            return {t["id"]: t["url"] for t in json.load(r) if t["type"] == "page"}

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        try:
            app.attach()
            app.js("send('closeAll')")
            app.check("state.tabs.length===1")
            app.js(f"send({{go:{json.dumps(icon)}}})")
            app.check("!active().loading && siteIcons.has(active().icon)")
            app.js("send({pin:state.active});send('new')")
            app.check("state.tabs.length===2 && active().url==='about:blank'")
            app.js(f"send({{go:{json.dumps(media)}}})")
            app.check("state.sound?.playing && !active().loading")
            app.js("send({pin:state.active})")
            app.check("state.tabs.length===2 && state.tabs.every(t=>t.pinned)")
            pin = app.js("state.active")
            app.close()

            app = App(exe, Path(folder), None)
            app.attach()
            app.rpc("Emulation.setFocusEmulationEnabled", enabled=True)
            hand = Hand(app)
            cell = f"cells.get({pin})"
            asleep = (
                "state.tabs.length===3 && state.tabs.filter(t=>t.pinned && t.asleep && !t.loading).length===2 "
                "&& !active().pinned && active().url==='about:blank' && state.panes.length===1 "
                "&& !state.sound && $('player').hidden && !state.canRestore && "
                "document.querySelector('.pinned .mark img')?.naturalWidth>0 && " + STILL
            )
            app.check(asleep)
            assert not {media, icon}.intersection(targets().values())
            print("PASS active and background pins restored asleep, favicon visible, no fixture WebViews")
            seen = set()
            for action in ("closeActive", "side", "background", "top"):
                if action == "top":
                    app.js("choose('tabs','top')")
                    app.check("tabsUp.value===1 && " + STILL)
                hand.click(cell + ".select")
                app.check(
                    f"state.active==={pin} && active().pinned && !active().loading && !active().asleep "
                    "&& state.sound?.playing && state.sound.id===state.active && " + STILL
                )
                (target,) = [k for k, v in targets().items() if v == media]
                assert target not in seen
                seen.add(target)
                if action == "background":
                    app.js("send({select:state.tabs.find(t=>!t.pinned).id})")
                    app.check("!active().pinned && state.sound?.playing && " + STILL)
                start = time.monotonic()
                if action == "closeActive":
                    # The native Ctrl/Cmd+W mapping is tested in Rust. CDP key
                    # events bypass WebView2's AcceleratorKeyPressed handler.
                    app.js("send('closeActive')")
                else:
                    hand.send("mouseMoved", *hand.center(cell + ".select"))
                    app.check(f"getComputedStyle({cell}.close).pointerEvents==='auto'")
                    hand.click(cell + ".close")
                app.check("!state.sound && active().url==='about:blank'")
                wait_for(lambda: target not in targets())
                elapsed = time.monotonic() - start
                app.check(asleep)
                app.check("document.activeElement.matches('.start input') && !document.activeElement.value")
                assert not {media, icon}.intersection(targets().values())
                print(
                    f"PASS {action}: player stopped and WebView target removed in {elapsed:.2f}s, "
                    "both pins kept, New Tab active"
                )

            app.js("choose('tabs','side')")
            app.check("tabsUp.value===0 && drawer.value===1 && " + STILL)
            hand.click(cell + ".select", "right")
            app.check("menus.on && menus.p.value===1")
            hand.click("[...document.querySelectorAll('.pick .o')].find(n=>n.querySelector('span').textContent==='Unpin tab')")
            app.check(f"!menus.on && state.tabs.some(t=>t.id==={pin} && !t.pinned && t.asleep) && " + STILL)
            assert not {media, icon}.intersection(targets().values())
            assert not app.errors, app.errors[:1]
            app.close()
            sealed(Path(folder) / "floe" / "pins.json", media, icon)
            app = App(exe, Path(folder), None, keep=True)
            app.attach()
            app.check(f"JSON.stringify(state.tabs.filter(t=>t.pinned).map(t=>t.url))==={json.dumps(json.dumps([icon]))}")
            print("PASS right-click Unpin tab removes just that pin from disk without waking it")
        finally:
            app.cleanup()


def sound(exe, url):
    """Closed tabs go silent, and the mini player works on the tab that plays."""
    media = url.replace("/fixture", "/media")

    def pages(app):
        with urllib.request.urlopen(f"http://127.0.0.1:{app.port}/json/list") as f:
            return [t["url"] for t in json.load(f) if "/media" in t["url"]]

    def play(app, query=""):
        j = app.js
        j("send('new');send({go:" + json.dumps(media + query) + "})")
        app.check(
            f"active().url.endsWith({json.dumps('/media' + query)}) && !active().loading"
        )
        app.check("state.sound?.id===state.active && state.sound.playing")
        app.check("!$('player').hidden && floeCurve.resting")
        return j("state.active")

    shown = "(()=>{const r=$('player').getBoundingClientRect(),i=$('player').querySelector('.in');return [r.x,r.y,r.right,r.bottom,+getComputedStyle(i).opacity]})()"
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        j = app.js
        try:
            app.attach()
            app.rpc("Emulation.setFocusEmulationEnabled", enabled=True)
            # The starter tabs are real sites, and closing a tab would wake one.
            j("send('closeAll')")
            app.check(
                "state.tabs.length===1 && active().url==='about:blank' && floeCurve.resting"
            )
            assert j("$('player').hidden && $('player').inert")

            # 1. every way to close a tab
            for how, before, close in (
                ("in front", "", "click"),
                ("in the background", "send('new')", "click"),
                ("in a split", "send('split')", "click"),
                ("with all others", "", "send('closeAll')"),
            ):
                tab = play(app)
                j(before + ";0")
                time.sleep(0.4)
                start = time.monotonic()
                j(f"cells.get({tab}).close.click()" if close == "click" else close)
                app.check("!state.sound")
                app.check("$('player').hidden")
                hidden = time.monotonic() - start
                wait_for(lambda: not pages(app))
                print(
                    f"PASS closed {how}: player gone {hidden:.2f} s, page gone {time.monotonic() - start:.2f} s"
                )

            # 2. the chrome stops drawing in a covered window
            tab = play(app)
            j("send('split')")
            app.check("state.panes.length===2 && floeCurve.resting")
            j("window.raf=requestAnimationFrame;window.requestAnimationFrame=()=>1;0")
            start = time.monotonic()
            j(f"send({{close:{tab}}})")
            wait_for(lambda: not pages(app), 3)
            print(
                f"PASS closed without a frame from the chrome: page gone {time.monotonic() - start:.2f} s"
            )
            j("window.requestAnimationFrame=raf;0")
            app.close()
        finally:
            app.cleanup()

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        j = app.js
        try:
            app.attach()
            app.rpc("Emulation.setFocusEmulationEnabled", enabled=True)
            # The starter tabs are real sites, and closing a tab would wake one.
            j("send('closeAll')")
            app.check(
                "state.tabs.length===1 && active().url==='about:blank' && floeCurve.resting"
            )
            # 3. the bar and its buttons, from another tab
            tab = play(app)
            page = Target(app.port, "/media")
            x, y, right, bottom, opacity = j(shown)
            assert (
                x >= 8
                and right <= 248
                and bottom > j("innerHeight") - 80
                and opacity == 1
            ), (x, y, right, bottom)
            assert j("$('player').querySelector('.label').textContent") == "Tone"
            j("send('new')")
            app.check("active().url==='about:blank' && floeCurve.resting")
            time.sleep(0.5)
            window_shot(app, "target/player")
            click(app, "#player .toggle")
            app.check(
                "state.sound && !state.sound.playing && $('player').querySelector('.toggle').title==='Play'"
            )
            assert page.js("player.paused")
            time.sleep(3.5)  # longer than the engine and the bar wait for silence
            assert j("!$('player').hidden && !!state.sound"), "a paused player stays"
            click(app, "#player .toggle")
            app.check("state.sound.playing")
            page.check("!player.paused")
            click(app, "#player .next")
            page.check("skipped===1")
            app.check("$('player').querySelector('.label').textContent==='Second tone'")
            click(app, "#player .mute")
            app.check("state.sound.muted && $('player').classList.contains('muted')")
            assert page.js("!player.paused && !player.muted"), (
                "the page is muted by the engine"
            )
            click(app, "#player .mute")
            app.check("!state.sound.muted")
            print("PASS play, pause, next and mute from another tab")

            # 4. the icon leads back, also from another container
            click(app, "#player .jump")
            app.check(f"state.active==={tab}")
            home = j("state.current")
            j("send({addWorkspace:['work',null]})")
            app.check(f"state.current!=={home} && state.sound?.id==={tab}")
            click(app, "#player .jump")
            app.check(f"state.current==={home} && state.active==={tab}")
            print("PASS the icon opens the tab that plays")

            # 5. the page stops by itself, and the last tab to start is shown
            other = play(app, "?single")
            click(app, "#player .next")
            app.check("$('message').textContent.includes('no next track')")
            j(f"send({{close:{other}}})")
            app.check(f"state.sound?.id==={tab}")
            page.js("player.pause()")
            app.check("!state.sound && $('player').hidden")
            page.ws.close()
            print(
                "PASS the last tab to start is shown, and a page that stops hides the bar"
            )

            # 6. a player embedded from another site
            play(app, "?embed")
            click(app, "#player .toggle")
            app.check("state.sound && !state.sound.playing")
            time.sleep(3)
            click(app, "#player .toggle")
            app.check("state.sound.playing")
            print("PASS a player in a frame of another site")
            assert not app.errors, app.errors[:1]
        finally:
            app.cleanup()


def downloads(exe, url):
    """Real files through WebView2: names, progress, ends, the ring and the list."""
    import ctypes

    base = url.removesuffix("/fixture")
    spot = {n: (20, 20 + 40 * i) for i, n in enumerate(
        ("attached", "named", "blob", "data", "slow", "endless", "broken", "tab", "popup", "sly"))}

    def gate(way):
        urllib.request.urlopen(f"{base}/gate/{way}").read()

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root = Path(folder)
        # Its window is closed again, so no other folder may have this name.
        files = root / f"files-{root.name}"
        app = App(exe, root, None, port=0)
        app.port = port_of(root / "floe" / "WebView2")
        j = app.js

        def on_disk():
            return sorted(p.name for p in files.iterdir()) if files.exists() else []

        def visit():
            j(f"send({{go:'{base}/files'}})")
            app.check("active().title==='Files' && !active().loading")
            return Target(app.port, "/files")

        def newest(name, state):
            app.check(f"downloads.list[0]?.name==={json.dumps(name)} && downloads.list[0].state==='{state}'")
            return j("downloads.list[0]")

        def act(name):
            click(app, f"#files .dl:first-child [data-act={name}]")

        def explorer(title):
            """The Explorer window with this title, closed again."""
            user32, found = ctypes.windll.user32, []

            @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
            def each(hwnd, _):
                kind, text = ctypes.create_unicode_buffer(80), ctypes.create_unicode_buffer(300)
                user32.GetClassNameW(ctypes.c_void_p(hwnd), kind, 80)
                user32.GetWindowTextW(ctypes.c_void_p(hwnd), text, 300)
                if kind.value == "CabinetWClass" and title in text.value:
                    found.append(hwnd)
                return True

            def look():
                user32.EnumWindows(each, None)
                return found

            wait_for(look, 20)
            for hwnd in set(found):
                user32.PostMessageW(ctypes.c_void_p(hwnd), 0x10, None, None)

        try:
            app.attach()
            app.check("downloads.list?.length===0 && $('downloads').closest('#foot') && !$('downloads').matches('.busy,.fresh')")
            j("send('closeAll')")
            app.check("state.tabs.length===1")
            page = visit()
            gate("shut")

            # Every way a page can hand over a file.
            j("""window.pulses=0;{const go=Element.prototype.animate;
              Element.prototype.animate=function(k,o){if(o?.id==='pulse')pulses++;return go.call(this,k,o)}}0""")
            for name, file in [("attached", "report.pdf"), ("attached", "report (1).pdf"), ("named", "notes.txt"),
                               ("blob", "made.txt"), ("data", "table.csv"), ("sly", None)]:
                count = j("downloads.list.length")
                page.click(*spot[name])
                app.check(f"downloads.list.length==={count + 1} && downloads.list[0].state==='completed'")
                got = j("downloads.list[0]")
                assert file in (None, got["name"]), got
                assert (files / got["name"]).stat().st_size == got["received"] == got["total"], got
            sly = got["name"]
            assert "\\" not in sly and not sly.upper().startswith("CON."), sly
            assert len(on_disk()) == 6 and not (root / "CON.txt").exists(), on_disk()
            assert (files / "report.pdf").read_bytes() == (files / "report (1).pdf").read_bytes()
            assert (files / "made.txt").read_text() == "made in the page"
            assert (files / "table.csv").read_text().split() == ["a,b", "1,2"]
            assert "ZoneId=3" in (Path(str(files / "report.pdf") + ":Zone.Identifier")).read_text()
            app.check("pulses===6 && $('downloads').matches('.fresh:not(.busy)')")
            assert j("active().title") == "Files" and page.js("location.pathname") == "/files"
            print("PASS attachment, download attribute, blob, data, collision, safe name", on_disk())

            # Progress on the ring, then in the list.
            page.click(*spot["slow"])
            app.check("downloads.list[0].received===524288")
            assert newest("slow.bin", "in_progress")["total"] == 1048576
            app.check("$('downloads').matches('.busy:not(.blind)') && $('downloads').title==='Downloads, 1 in progress, 50%'")
            app.check("Math.abs(parseFloat(getComputedStyle(document.querySelector('.ring .arc')).strokeDasharray)-50)<.2")
            app.snap("downloads-ring")
            click(app, "#downloads")
            app.check("downloads.on && floeCurve.resting")
            seen = j("""(()=>{const r=document.querySelector('.dl'),b=r.querySelector('.bar'),q=n=>n.getBoundingClientRect(),
              s=q(document.querySelector('#files .slab')),a=q(sidebar),o=q($('downloads'));
              return {much:r.querySelector('.much').textContent,now:b.getAttribute('aria-valuenow'),
                acts:[...r.querySelectorAll('.acts button')].map(b=>b.title),focus:document.activeElement===document.querySelector('#files .panel'),
                inside:s.left>=a.left&&s.right<=a.right&&s.top>=a.top&&s.bottom<=o.top,
                tall:new Set([...document.querySelectorAll('.dl')].map(n=>n.offsetHeight)).size,
                rows:document.querySelectorAll('.dl').length,fresh:$('downloads').matches('.fresh')}})()""")
            assert seen == {"much": "0.5 of 1 MB", "now": "50", "acts": ["Cancel"], "focus": True,
                            "inside": True, "tall": 1, "rows": 7, "fresh": False}, seen
            app.snap("downloads-side")
            act("cancel")
            newest("slow.bin", "canceled")
            app.check("!$('downloads').matches('.busy') && document.querySelector('.dl .much').textContent==='Canceled'")
            wait_for(lambda: len(on_disk()) == 6)
            assert j("document.activeElement===document.querySelector('#files .panel')")
            print("PASS ring and row at 50%, cancel leaves no file")

            # The same row goes from running to finished while the list is open.
            j("document.querySelector('#files .panel').blur()")
            page.click(*spot["slow"])
            app.check("downloads.list[0].received===524288")
            j("downloads.on||send('downloads')")
            app.check("downloads.on && document.querySelectorAll('.dl').length===8 && floeCurve.resting")
            j("window.sameRow=document.querySelector('.dl');0")
            gate("open")
            newest("slow.bin", "completed")
            app.check("document.querySelector('.dl')===sameRow && sameRow.dataset.state==='completed'")
            assert j("[...sameRow.querySelectorAll('.acts button')].map(b=>b.title)") == ["Open", "Show in Explorer"]
            assert (files / "slow.bin").read_bytes() == b"a" * 524288 + b"b" * 524288
            key(app, "Escape", 27)
            app.check("!downloads.on && document.activeElement===$('downloads') && floeCurve.resting")
            gate("shut")
            page.click(*spot["endless"])
            app.check("downloads.list[0].received===524288 && downloads.list[0].total===null && $('downloads').matches('.blind.busy')")
            gate("open")
            assert newest("endless.bin", "completed")["total"] == 1048576
            page.click(*spot["broken"])
            # WebView2 tries it several times. It stays one row.
            newest("broken.bin", "failed")
            assert j("downloads.list.filter(d=>d.name.startsWith('broken')).length===1 && !$('downloads').matches('.busy')")
            wait_for(lambda: "broken.bin" not in on_disk())
            print("PASS completion in place, Escape, unknown length, broken connection")

            # The view that asked goes away. The file still arrives.
            gate("shut")
            j("send('new')")
            app.check("state.tabs.length===2 && active().url==='about:blank'")
            extra = j("state.active")
            page.ws.close()
            j(f"send({{close:state.tabs.find(t=>t.id!=={extra}).id}})")
            app.check("state.tabs.length===1")
            page = visit()
            page.click(*spot["slow"])
            app.check("downloads.list[0].name==='slow (1).bin' && downloads.list[0].received===524288")
            j("send('new')")
            app.check("state.tabs.length===2")
            j(f"send({{close:{extra}}})")
            app.check("state.tabs.length===1")
            page.ws.close()
            time.sleep(0.6)
            assert j("downloads.list[0].state") == "in_progress"
            gate("open")
            newest("slow (1).bin", "completed")
            assert (files / "slow (1).bin").stat().st_size == 1048576
            page = visit()
            tab = j("state.active")
            page.click(*spot["tab"])
            newest("tab.zip", "completed")
            app.check(f"state.tabs.length===1 && state.active==={tab}")
            before = windows_of(app)
            page.click(*spot["popup"])
            newest("floe-popup.zip", "completed")
            wait_for(lambda: windows_of(app) == before)
            print("PASS closed tab keeps its download, new tab and popup leave nothing behind")

            # What the system does with a file.
            click(app, "#downloads")
            app.check("downloads.on && floeCurve.resting")
            act("open")
            explorer("floe-popup")
            j("downloads.on||send('downloads')")
            app.check("downloads.on && floeCurve.resting")
            act("show")
            explorer(files.name)
            # Its window is gone before the file is selected, which is no error here.
            time.sleep(0.5)
            assert "could not be completed" not in j("document.body.innerText")
            (files / "floe-popup.zip").unlink()
            j("downloads.close()")
            app.check("!downloads.on && floeCurve.resting")
            j("downloads.on||send('downloads')")
            app.check("downloads.on && document.querySelector('.dl').dataset.state==='gone' && document.querySelector('.dl .much').textContent==='Moved or deleted'")
            assert not j("document.querySelector('.dl .acts button')")
            print("PASS open, show in Explorer, missing file")

            # Top tabs: the list lies over the page, in the floating view.
            j("downloads.close();send({preferences:change('tabs','top')})")
            app.check("TOP() && $('downloads').parentNode===topBar && floeCurve.resting")
            before = app.link
            click(app, "#downloads")

            def link():
                with urllib.request.urlopen(f"http://127.0.0.1:{app.port}/json/list") as r:
                    return next((x["webSocketDebuggerUrl"] for x in json.load(r)
                                 if x["title"] == "floe" and x["webSocketDebuggerUrl"] != before), None)

            over = Target.__new__(Target)
            over.ws = websocket.create_connection(wait_for(link), suppress_origin=True, timeout=20)
            over.seq, over.seen = 0, []
            # The target is listed before its script has run.
            over.check("typeof downloads==='object' && downloads.on && floeCurve.resting")
            assert over.js("document.querySelectorAll('.dl').length") == j("downloads.list.length")
            fits = over.js("(()=>{const r=document.querySelector('#files .slab').getBoundingClientRect();return r.left>=0&&r.right<=innerWidth&&r.top>=32&&r.bottom<=innerHeight})()")
            assert fits
            window_shot(app, "downloads-top")
            click(over, "#files header button")
            over.check("downloads.list.length===0 && !document.querySelector('.dl') && !document.querySelector('.files p').hidden")
            app.check("downloads.list.length===0")
            assert "report.pdf" in on_disk() and "slow.bin" in on_disk()
            key(over, "Escape", 27)
            over.check("document.visibilityState==='hidden' && !downloads.on")
            print("PASS top tabs, clear completed keeps the files")

            # History, and what a restart leaves of a running download.
            page.click(*spot["attached"])
            newest("report (2).pdf", "completed")
            gate("shut")
            page.click(*spot["slow"])
            app.check("downloads.list[0].received===524288")
            page.ws.close()
            app.close()
            assert "slow (2).bin" not in on_disk(), on_disk()
            (root / "floe/WebView2/EBWebView/DevToolsActivePort").unlink(missing_ok=True)
            app = App(exe, root, None, port=0)
            app.port = port_of(root / "floe" / "WebView2")
            j = app.js
            app.attach()
            app.check("downloads.list?.length===2")
            assert j("downloads.list.map(d=>[d.name,d.state])") == [["slow (2).bin", "failed"], ["report (2).pdf", "completed"]]
            assert not j("$('downloads').matches('.busy,.fresh')")
            assert not app.errors, app.errors[:1]
            print("PASS history after a restart, unfinished file removed")
            app.close()
        except Exception:
            print("\n".join(app.lines), app.errors[-1:], on_disk())
            with contextlib.suppress(Exception):
                print(app.js("JSON.stringify(downloads.list.slice(0,3))"), app.js("[state.tabs.length,downloads.on,document.hasFocus(),document.querySelector('.dl')?.dataset.state,downloads.n.style.visibility].join()"))
                app.snap("downloads-failed")
            raise
        finally:
            gate("open")
            app.cleanup()


def migration(exe, _url):
    """Use a live browser fixture. Never read a real profile or credential."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root = Path(folder)
        profile = root / "Google/Chrome/User Data/Profile 2"
        profile.mkdir(parents=True)
        (profile / "Preferences").write_text('{"profile":{"name":"Work"}}')
        (profile / "Bookmarks").write_text('{"roots":{"bar":{"children":[{"url":"https://setup.test/"}]}}}')
        app = App(exe, root, None, setup=True)
        try:
            reach_setup(app)
            app.js("letterUI.turn(4)")
            app.check("letterUI.at===4 && !letterUI.turning")
            app.check("document.querySelector('.setup-import select').value==='Chrome · Work'")
            click(app, ".setup-import button")
            app.check("document.querySelector('.setup-import output').textContent==='Imported 1 bookmark, 0 history entries.'")
            app.check("state.tabs.some(t=>t.pinned && t.url==='https://setup.test/')")
            assert not app.errors, app.errors
            print("PASS setup named profile and one-click import")
        finally:
            app.cleanup()

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root = Path(folder)
        app = App(exe, root, None)
        j = app.js
        try:
            app.attach()
            j("send('settings')")
            settings_ready(app)
            click(app, ".set [data-to=commands]")
            app.check("document.activeElement.matches('.command-search input')")
            app.check("!settings.querySelector('.toc i').getAnimations().length")
            app.snap("target/commands")
            for query, label in [
                ("Ctrl+K", "Search commands, tabs and history"),
                ("command palette", "Search commands, tabs and history"),
                ("commands", "Search commands, tabs and history"),
                ("pinned tabs", "Pin or unpin tab"),
                ("omnibox", "Edit address or search"),
                ("split screen", "Open or exit Split View"),
                ("zoom", "Zoom in"),
                ("downloads", "Open downloads"),
                ("nothing-here", ""),
            ]:
                app.rpc("Input.insertText", text=query)
                names = j("""[...document.querySelectorAll('.command-group .reference')]
                  .filter(n=>n.offsetHeight).map(n=>n.children[1].textContent)""")
                if label:
                    assert label in names, (query, names)
                else:
                    assert not names
                if query == "Ctrl+K":
                    assert names == [label]
                    assert j("""[...document.querySelectorAll('.command-group kbd')]
                        .filter(k=>k.offsetWidth).map(k=>k.textContent)""") == ["Ctrl", "K"]
                key(app, "Escape", 27)
            print("PASS command names, aliases, platform keycaps, empty results and Escape")
            click(app, ".set [data-to=import]")
            app.check("document.querySelector('.migration select').disabled")
            assert j("document.querySelectorAll('.migration [data-file]:enabled').length") == 2
            profile = root / "Google/Chrome/User Data/Default"
            profile.mkdir(parents=True)
            edge = root / "Microsoft/Edge/User Data/Profile 2"
            edge.mkdir(parents=True)
            (edge / "Bookmarks").write_text('{"roots": {}}')
            (profile / "Bookmarks").write_text(json.dumps({"roots": {"other": {
                "children": [{"name": "Example", "url": "https://example.org"},
                             {"url": "https://example.org/"}, {"url": "file:///local"}]
            }}}))
            with contextlib.closing(sqlite3.connect(profile / "History")) as db:
                db.executescript("""
                    PRAGMA journal_mode=WAL;
                    CREATE TABLE urls(url, title, last_visit_time);
                    INSERT INTO urls VALUES ('https://history.test/', 'Snowfall', 1);
                """)
                click(app, ".migration .scan")
                app.check("document.querySelector('.migration select').value==='Chrome · Default'")
                j("""{const s=document.querySelector('.migration select');
                      s.selectedIndex=1; s.dispatchEvent(new Event('change'))}""")
                assert j("document.querySelector('.migration select').value") == "Edge · Profile 2"
                assert j("document.querySelector('.migration [name=history]').disabled")
                click(app, ".migration [name=bookmarks]")
                assert j("document.querySelector('.migration .commit').disabled")
                j("""{const s=document.querySelector('.migration select');
                      s.selectedIndex=0; s.dispatchEvent(new Event('change'))}""")
                app.check("!settings.getAnimations({subtree:true}).some(a=>a.playState==='running' && a.effect.getTiming().iterations!==Infinity)")
                app.snap("target/browser-import")
                click(app, ".migration [name=history]")
                click(app, ".migration .commit")
                app.check("document.querySelector('.migration .notice').textContent==='Imported 1 bookmark, 0 history entries.'")
                app.check("state.folders.some(f=>f.pinned && !f.open && f.name==='Imported bookmarks')")
                assert j("state.tabs.filter(t=>t.pinned && t.asleep && t.url==='https://example.org/').length") == 1
                click(app, ".migration [name=history]")
                click(app, ".migration .commit")
                app.check("document.querySelector('.migration .notice').textContent==='Imported 0 bookmarks, 1 history entry.'")
                click(app, ".migration .commit")
                app.check("document.querySelector('.migration .notice').textContent==='Imported 0 bookmarks, 0 history entries.'")
                assert db.execute("SELECT count(*) FROM urls").fetchone() == (1,)
            print("PASS profile discovery, live WAL, data selection, sleeping pins and repeat counts")
            click(app, ".set [data-to=look]")
            settings_ready(app)
            over = floating(app)
            j("send('palette')")
            with over:
                app.check("mode==='commands'")
                app.rpc("Input.insertText", text="snowfall")
                app.check("rows.some(r=>r[2]==='History' && r[1].go==='https://history.test/')")
                assert j("rows[index][1].go==='snowfall'")
                j("finish()")
            time.sleep(0.4)
            j("send({addWorkspace:['Work',null]})")
            app.check("state.spaces.find(s=>s[0]===state.current)[1]==='Work'")
            assert not j("state.tabs.some(t=>t.pinned)")
            j("send('palette')")
            with over:
                app.check("mode==='commands' && state.spaces.length===2")
                app.rpc("Input.insertText", text="snowfall")
                time.sleep(0.4)
                assert not j("rows.some(r=>r[2]==='History')")
            over.close()
            assert not app.errors, app.errors
            print("PASS history appears in the original container only and keeps the selected action")
        finally:
            app.cleanup()


def shield(exe, url):
    """A refusing loopback proxy distinguishes native blocks from failed loads."""
    connections = []

    class Sink(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            connections.append(self.path)
            self.send_error(502)

        def do_CONNECT(self):
            connections.append(self.path)
            self.send_error(502)

        def log_message(self, *args):
            pass

    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Sink) as sink, \
            tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        threading.Thread(target=sink.serve_forever, daemon=True).start()
        root = Path(folder)
        proxy = f"127.0.0.1:{sink.server_port}"
        url = url.removesuffix("/fixture") + "/first-shield"
        app = App(exe, root, url, proxy=proxy)
        try:
            app.attach()
            app.check("active().title==='Local fixture' && !active().loading && !active().fresh")
            assert not connections, ("Unexpected startup tunnels", connections)
            app.check("state.shield.count===1 && !root.inert && !root.hasAttribute('data-early')")
            print("PASS first document's tracking pixel blocked before any external tunnel")
            page = Beside(app, lambda p: p["url"] == url)
            statuses = {}
            with page:
                app.responses = statuses
                app.rpc("Network.enable")
                app.js("""document.body.insertAdjacentHTML("beforeend",
                    '<ins class="adsbygoogle">ad</ins><div class="banner">content</div>')""")
                app.check("getComputedStyle(document.querySelector('ins')).display==='none'")
                assert app.js("document.querySelector('.banner').offsetHeight>0")
                app.js("""document.body.insertAdjacentHTML("beforeend",
                    '<img src="https://pixel.doubleclick.net/p"><iframe src="https://ad.doubleclick.net/frame"></iframe>')""")
            app.check("state.shield.count===3 && document.querySelector('#shield span').textContent==='3'")
            # A document navigation can speculatively preconnect before the
            # native callback. Require the local 403 for the frame itself.
            assert "pixel.doubleclick.net:443" not in connections, connections
            with page:
                wait_for(lambda: app.js("document.readyState==='complete'") and
                         all(key in statuses for key in ("https://ad.doubleclick.net/frame", "https://pixel.doubleclick.net/p")))
                assert statuses.get("https://ad.doubleclick.net/frame") == 403, statuses
                assert statuses.get("https://pixel.doubleclick.net/p") == 403, statuses
            print("PASS pixel and frame stopped locally, live count, narrow cosmetics")
            click(app, "#shield")
            app.check("state.shield.paused")
            with page:
                app.check("document.querySelector('ins').offsetHeight>0")
                app.js("new Image().src='https://pixel.doubleclick.net/resume'")
            wait_for(lambda: "pixel.doubleclick.net:443" in connections)
            assert app.js("state.shield.count") == 3
            page.close()
            app.close()
            app = App(exe, root, None, keep=True, proxy=proxy)
            app.attach()
            app.check("state.shield.paused && state.shield.count===0 && !active().fresh")
            click(app, "#shield")
            app.check("!state.shield.paused")
            print("PASS pause releases requests, pause persists, tally resets, shield resumes")
            app.js("send('settings')")
            settings_ready(app)
            click(app, ".set [data-to=security]")
            for paused in ("true", "false"):
                click(app, ".site-shield .line")
                app.check(f"state.shield.paused==={paused}")
            for enabled in ("false", "true"):
                click(app, ".protection .line")
                app.check(f"state.shield.enabled==={enabled}")
                sealed(root / "floe/shield.json", '"enabled"')
            assert not app.errors, app.errors
            print("PASS global switch saves both states")
        finally:
            app.cleanup()
            sink.shutdown()


def security(exe, url):
    """Settings, "How we secure your data": steps, pauses, layout and pictures."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None)
        j = app.js
        picked = "[...document.querySelectorAll('.hop[role=tab]')].findIndex(n=>n.ariaSelected==='true')"

        def move(x, y):
            app.rpc("Input.dispatchMouseEvent", type="mouseMoved", x=x, y=y)

        def fits():
            # Nothing leaves its place, and no two labels of the route meet.
            return j("""(()=>{const box=n=>n.getBoundingClientRect(),r=box(document.querySelector('.route')),
              all=[...document.querySelectorAll('.route :is(.tag,.zone,.node,.pace)'),...document.querySelectorAll('.route .seen')].filter(n=>getComputedStyle(n).opacity!=='0'&&n.offsetWidth);
              const out=all.filter(n=>box(n).left<r.left-1||box(n).right>r.right+1||box(n).bottom>r.bottom+1).map(n=>n.className+n.textContent);
              const hit=[];all.forEach((a,i)=>all.slice(i+1).forEach(b=>{const p=box(a),q=box(b);
                if(p.left<q.right-1&&q.left<p.right-1&&p.top<q.bottom-1&&q.top<p.bottom-1)hit.push([a.textContent,b.textContent])}));
              return {out,hit,wide:settings.scrollWidth>settings.clientWidth}})()""")

        clean = {"out": [], "hit": [], "wide": False}
        try:
            app.attach()
            j("send('settings')")
            settings_ready(app)
            move(5, 5)
            assert j("security.running") == 0, "runs while it is not shown"
            click(app, ".set [data-to=security]")
            assert j("settings.querySelector('[data-section=security] h2').textContent") == "How we secure your data"
            move(5, 5)
            app.check("security.running>0")
            assert j("security.auto") and j(picked) == 0
            wait_for(lambda: j(picked) == 1, 12)
            print("PASS hidden until opened, then goes on by itself")
            x, y = j("(()=>{const r=document.querySelector('.told').getBoundingClientRect();return [r.x+40,r.y+40]})()")
            move(x, y)
            app.check("security.running===0")
            move(5, 5)
            app.check("security.running>0")
            print("PASS waits under the pointer")
            tall = "document.querySelector('.journey').offsetHeight"
            heights = set()
            for i in (2, 3, 0, 1):
                click(app, f"#hop-{i}")
                app.check(f"{picked}==={i} && !security.auto")
                assert j("[...document.querySelectorAll('.told>div')].filter(n=>getComputedStyle(n).visibility==='visible'&&!n.inert).length") == 1
                time.sleep(0.4)
                assert fits() == clean, fits()
                heights.add(j(tall))
            assert len(heights) == 1, heights
            key(app, "ArrowRight", 39)
            app.check(f"{picked}===2 && document.activeElement.id==='hop-2'")
            key(app, "Home", 36)
            app.check(f"{picked}===0")
            key(app, "ArrowLeft", 37)
            app.check(f"{picked}===3")
            print("PASS four steps by click and keyboard, nothing overlaps or moves the page")
            click(app, ".pace")
            app.check("security.auto")
            click(app, ".pace")
            app.check("!security.auto && security.running===0")
            click(app, ".set [data-to=look]")
            settings_ready(app)
            click(app, ".set [data-to=security]")
            print("PASS pause, play and return")
            for tone in ("light", "dark"):
                j(f"choose('appearance','{tone}')")
                app.check(f"state.prefs.appearance==='{tone}' && !wiping")
                time.sleep(1.2)
                for i in range(4):
                    j(f"security.show({i},true)")
                    time.sleep(0.4)
                    app.snap(f"target/security-{tone}-{i + 1}")
                j("security.show(2)")
                for n in range(3):
                    time.sleep(0.7)
                    app.snap(f"target/security-{tone}-moving-{n + 1}")
                j("settings.scrollTop=1e4")
                time.sleep(0.2)
                app.snap(f"target/security-{tone}-limits")
                j("settings.scrollTop=0")
            # Text on the sheet, in every ink and tone, on glass and on paper.
            for glass, tone in (("1", "dark"), ("0", "light")):
                j(f"choose('appearance','{tone}')")
                app.check(f"state.prefs.appearance==='{tone}' && !wiping")
                j(f"choose('glass','{glass}')")
                for ink in j("Object.keys(THEMES)"):
                    j(f"choose('theme','{ink}')")
                    app.check(f"state.prefs.theme==='{ink}' && !wiping")
                    time.sleep(0.1)
                    app.snap(f"target/security-{'glass' if glass == '1' else 'paper'}-{ink}")
            for width in (1000, 620, 420):
                app.rpc("Emulation.setDeviceMetricsOverride", width=width, height=800, deviceScaleFactor=1, mobile=False)
                time.sleep(0.6)
                for i in range(4):
                    j(f"security.show({i},true)")
                    time.sleep(0.35)
                    # The smallest window leaves no room beside a docked sidebar: the route scrolls.
                    assert fits() == clean, (width, i, fits())
                j("security.show(2,true)")
                assert j("""(()=>{const b=[...settings.querySelectorAll('.toc button:not([hidden])')].map(n=>n.getBoundingClientRect());
                  return b.every((r,i)=>!i||r.left>=b[i-1].right-1||r.top>=b[i-1].bottom-1)})()"""), (width, 'section names overlap')
                app.snap(f"target/security-{width}")
            app.rpc("Emulation.clearDeviceMetricsOverride")
            print("PASS inks, materials and widths")
            app.rpc("Emulation.setEmulatedMedia", features=[{"name": "prefers-reduced-motion", "value": "reduce"}])
            app.check("!security.auto && document.querySelector('.pace').hidden")
            click(app, "#hop-2")
            app.check(f"{picked}===2")
            time.sleep(0.2)
            assert j("security.running===0 && !document.querySelector('.journey').getAnimations({subtree:true}).length")
            print("PASS reduced motion: steps change, nothing moves")
            assert not app.errors, app.errors
        finally:
            app.cleanup()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", default="target/release/floe.exe")
    parser.add_argument("--loops", type=int, default=5)
    parser.add_argument("--cycles", type=int, default=3)
    parser.add_argument("--stress", action="store_true")
    parser.add_argument("--rounds", type=int, default=10)
    parser.add_argument("--soak", type=int, default=130)
    parser.add_argument("--minimized", action="store_true")
    parser.add_argument("--autocomplete", action="store_true")
    parser.add_argument("--ui", action="store_true")
    parser.add_argument("--migration", action="store_true")
    parser.add_argument("--address", action="store_true")
    parser.add_argument("--lifecycle", action="store_true")
    parser.add_argument("--setup", action="store_true")
    parser.add_argument("--handoff", action="store_true")
    parser.add_argument("--calm", action="store_true")
    parser.add_argument("--icons", action="store_true")
    parser.add_argument("--craft", action="store_true")
    parser.add_argument("--stores", action="store_true")
    parser.add_argument("--google", action="store_true")
    parser.add_argument("--borders", action="store_true")
    parser.add_argument("--tiling", action="store_true")
    parser.add_argument("--arrange", action="store_true")
    parser.add_argument("--scenery", action="store_true")
    parser.add_argument("--places", action="store_true")
    parser.add_argument("--popups", action="store_true")
    parser.add_argument("--widgets", action="store_true")
    parser.add_argument("--tiles", action="store_true")
    parser.add_argument("--folders", action="store_true")
    parser.add_argument("--arrival", action="store_true")
    parser.add_argument("--passkeys", action="store_true")
    parser.add_argument("--passkeys-virtual", action="store_true")
    parser.add_argument("--swipe", action="store_true")
    parser.add_argument("--pins", action="store_true")
    parser.add_argument("--sound", action="store_true")
    parser.add_argument("--downloads", action="store_true")
    parser.add_argument("--shield", action="store_true")
    parser.add_argument("--security", action="store_true")
    args = parser.parse_args()
    exe = Path(args.exe).resolve()
    print("bytes", exe.stat().st_size)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_port}/fixture"
    chosen = [
        f
        for f in (minimized, autocomplete, ui, migration, address, lifecycle, setup, calm, handoff, icons, craft, stores, google, borders, tiling, arrange, scenery, places, popups, widgets, tiles, folders, arrival, passkeys, passkeys_virtual, swipe, pins, sound, downloads, shield, security)
        if getattr(args, f.__name__)
    ]
    if chosen:
        for f in chosen:
            f(exe, url)
        server.shutdown()
        return
    starts, closes, ready = [], [], []
    for i in range(args.cycles):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            app = App(exe, Path(folder), url)
            try:
                starts.append(app.attach())
                if not i:
                    bench(app, url, args)
                else:
                    time.sleep(1.4)
                closes.append(app.close())
                log = app.lines
                assert app.ready_ms is not None, log[-8:]
                ready.append(app.ready_ms)
                gusts = [line for line in log if "gust closing=" in line]
                print("cycle", i + 1, starts[-1], closes[-1], gusts)
                if args.stress:
                    assert (
                        len(gusts) == 2
                        and "closing=false" in gusts[0]
                        and "closing=true" in gusts[1]
                    ), log[-6:]
                    assert all(int(g.split("frames=")[1].split()[0]) > 0 for g in gusts)
            finally:
                app.cleanup()
    print("fresh process to native chrome ready ms", summary(ready))
    print("fresh process to CDP chrome ready ms", summary(starts))
    print("close to exit ms", summary(closes))
    server.shutdown()


if __name__ == "__main__":
    main()
