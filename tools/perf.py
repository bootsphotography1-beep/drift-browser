"""Windows release host benchmark. Run with uv run --with websocket-client --with psutil --with pillow."""

import argparse
import base64
import contextlib
import http.server
import io
import json
import os
import socket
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



class Fixture(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if fixture_files.serve(self):
            return
        if self.path in ("/site", "/idp"):
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write((PAGES / f"{self.path[1:]}.html").read_bytes())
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


class App:
    def __init__(self, exe, root, url, setup=False, port=None):
        self.root = root
        settings = root / "floe"
        settings.mkdir(exist_ok=True)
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
            WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={self.port}",
            FLOE_DIAGNOSTICS="1",
            # Never the real folder.
            FLOE_DOWNLOADS=str(root / f"files-{root.name}"),
        )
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
                line = raw.decode(errors="replace").strip()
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

    def rpc(self, method, **params):
        self.seq += 1
        self.ws.send(json.dumps({"id": self.seq, "method": method, "params": params}))
        while True:
            response = json.loads(self.ws.recv())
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
        "Object.keys(LUCIDE).length===26 && !$('scenery').dataset.phase"
    )
    print("PASS sidebar 24 dimensions, 26 icons and scenery cleared", actual)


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
    app.check("film.playing || !!letterUI.node")
    app.check("film.on")
    app.js(watch)
    app.js("film.cut()")
    app.check("letterUI.open && letterUI.at===0")
    app.check('!!document.querySelector("#film .land:not(.draft)")')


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
# taken for one. A page behind a moving mask is brushed in, so it is left out.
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


def setup(exe, url):
    """The first page, the wind between the pages, three choices, and the last page."""
    turns = []

    def turn(app, act, to):
        """Act like a person, then time every frame until the page has settled."""
        app.js(
            "window.turning=new Promise(done=>{const a=[];let last=performance.now(),n=0,blew=false;"
            "(function f(){requestAnimationFrame(t=>{const now=performance.now();a.push(now-last);last=now;"
            "blew||=leaves.blowing;if((blew&&!leaves.blowing)||++n>400)done([blew,a]);else f()})})()});0"
        )
        act()
        blew, frames = app.js("turning")
        assert blew, f"no wind on the way to page {to}"
        app.check(f"letterUI.at==={to}")
        assert app.js(
            "[...document.querySelectorAll('#letter .pg')].filter(p=>getComputedStyle(p).visibility==='visible').length===1"
        )
        print(
            "  to page",
            to,
            "slowest frames ms",
            [round(x) for x in sorted(frames[1:])[-3:]],
        )
        turns.extend(frames[1:])

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None, setup=True)
        try:
            reach_setup(app, WORDS)
            j = app.js
            assert not j("document.querySelector('.poem,.lines,.begin')")
            assert j("document.querySelector('#say-ink').innerText").startswith("I write in ")
            drawn = faces(app, "#say-ink")
            assert drawn and all(x.startswith("Junicode") for x in drawn), drawn
            assert j("film.paper") <= 0.07, j("film.paper")
            assert j("document.activeElement.matches('#letter .inks [role=radio]')")
            time.sleep(0.9)
            print("PASS setup starts with the ink, with no poem before it")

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
                assert j("document.querySelector('#say-ink').textContent") == f"I write in {kanji}."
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
            assert j(petals) == [1, 0, 0, 0, 0], j(petals)
            assert not j("document.querySelector('#letter .steps i')")
            turn(app, lambda: key(app, "Enter", 13, "\r"), 1)
            assert j(petals) == [1, 1, 1, 0, 0], j(petals)
            swap(app, "tabs", "choose('tabs','top')", ["at the side", "along the top"])
            swap(app, "tabs", "choose('tabs','side')", ["at the side", "along the top"])
            print("PASS words change in place, with nothing moving up or down")
            for value, test in [("top", "TOP()"), ("side", "!TOP()")]:
                click(app, f"#letter [data-k=tabs][data-v={value}]")
                app.check(test)
            turn(app, lambda: click(app, "#letter .back"), 0)
            turn(app, lambda: click(app, "#letter .next"), 1)
            turn(app, lambda: click(app, "#letter .next"), 2)
            assert j(petals) == [1, 1, 1, 1, 0], j(petals)
            app.check("document.activeElement.matches('#letter .clarity input')")
            key(app, "ArrowRight", 39)
            app.check(
                "state.prefs.clarity===51 && settings.querySelector('.clarity input').value==='51'"
            )
            # The landscape has a ground of its own, so the surface of the window,
            # which turns dark as the glass gets frosted, never shows at an edge.
            for value in (0, 100, 51):
                j(f"choose('clarity',{value})")
                app.check(f"state.prefs.clarity==={value}")
                assert j(
                    "(()=>{const f=document.querySelector('#film'),r=f.getBoundingClientRect(),s=getComputedStyle(f);"
                    "return r.x<=0&&r.y<=0&&r.right>=innerWidth&&r.bottom>=innerHeight&&s.backgroundImage.startsWith('linear-gradient')&&!/rgba|transparent/.test(s.backgroundImage)})()"
                ), value
            turn(app, lambda: click(app, "#letter .next"), 3)
            assert j(petals) == [1, 1, 1, 1, 1], j(petals)
            assert j(
                "[...new Set([...document.querySelectorAll('#letter [data-k]')].map(n=>n.dataset.k))].join()==='theme,tabs'"
            )
            assert j("document.activeElement.matches('#letter .go input')")
            assert not j("/take me to/i.test(document.body.innerText)")
            print(
                "PASS ink, tabs and glass clarity, five petals, Back; wind on all 5 turns"
            )
            print("page turn ms", summary(turns))

            app.rpc("Input.insertText", text="ftp://nowhere")
            key(app, "Enter", 13, "\r")
            app.check("!!document.querySelector('#go-hint.bad') && state.setup")
            time.sleep(0.5)
            words = j("window.wordsDone=true,words")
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


def handoff(exe, url):
    """Measure the first blank tab, including the whole 820 ms field morph."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        app = App(exe, Path(folder), None, setup=True)
        try:
            reach_setup(app)
            for page in (1, 2, 3):
                click(app, "#letter .next")
                app.check(f"letterUI.at==={page} && !leaves.blowing")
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
            j("letterUI.turn(3)")
            app.check("letterUI.at===3 && !leaves.blowing")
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
                "active().title==='Local fixture' && !scenic && !$('scenery').dataset.phase"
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
            j('send("palette")')

            def palette():
                with urllib.request.urlopen(
                    f"http://127.0.0.1:{app.port}/json/list"
                ) as response:
                    return next(
                        (
                            x["webSocketDebuggerUrl"]
                            for x in json.load(response)
                            if x["title"] == "floe"
                            and x["webSocketDebuggerUrl"] != app.link
                        ),
                        None,
                    )

            link = wait_for(palette)
            primary = app.ws
            app.ws = websocket.create_connection(link, suppress_origin=True, timeout=5)
            app.check(
                "typeof mode!=='undefined' && mode==='commands' && address===document.activeElement"
            )
            time.sleep(0.4)
            app.snap("target/palette")
            assert j(
                "innerWidth<=680 && innerHeight<=292 && getComputedStyle(address).fontSize==='16px'"
            )
            j("finish()")
            app.ws.shutdown()
            app.ws = primary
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
            assert rows[0] == 12 and all(len(v) == 1 for v in rows[1:]), rows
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
                    app.js("letterUI.turn(3)")
                    app.check("letterUI.at===3 && !leaves.blowing")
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
                    else:
                        app.js(f"send({{workspace:{accounts[name]}}})")
                    app.check(
                        f"state.current==={accounts[name]} && state.tabs.length===1 && active().pinned && !active().asleep"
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
                # Without a size it is a tab, and closing it leads back.
                before = app.js("state.tabs.length")
                site.click(20, 125)
                popup = Target(where, "/idp")
                app.check(f"state.tabs.length==={before + 1} && state.active!=={opener} && active().title==='Account'")
                assert not named()
                popup.click(50, 50)
                signed_in(site, port, user, 3)
                app.check(f"state.tabs.length==={before} && state.active==={opener}")
                # The page notices when the user closes the window.
                site.click(20, 25)
                Target(where, "/idp")
                ctypes.windll.user32.PostMessageW(wait_for(named), 0x10, 0, 0)
                gone()
                site.check("popup.closed && answers.length===3")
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
                print(f"PASS popups in {name}: opener, message, close, tab, link and ownership")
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
            app.check("state.tabs.length===3 && active().url==='about:blank'")
            third = j("state.tabs.find(t=>!state.panes.includes(t.id)).id")
            click_tile = f"cells.get({third}).tile.click()"
            assert j(f"cells.get({third}).tile.title") == "Open in Split View"
            j(click_tile)
            app.check("state.panes.length===3 && " + rest)
            assert j(f"cells.get({third}).tile.title") == "Take out of Split View"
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
            app.check("state.tabs.length===4 && " + rest)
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
            assert all(abs(v[2] - 8) < 1 and abs(v[4] - j("innerHeight") + 8) < 1 for v in seen), seen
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

            j(f"send({{go:{json.dumps(url)}}})")
            app.check("active().title==='Local fixture' && !scenic")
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
            time.sleep(1)
            drawn = j("frames_")
            assert 15 < drawn < 45, drawn
            print("PASS nothing left on a web page, back on a new tab")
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
            assert j("document.querySelectorAll('.widget-picker .canvas-row').length") == 2
            click(app, ".widget-option button")
            app.check("!!document.querySelector('.canvas-form')")
            j("""document.querySelector('.canvas-form input').value='http://example.invalid';
                 document.querySelector('.canvas-form input[type=password]').value='example-only';0""")
            click(app, ".canvas-connect")
            app.check("document.querySelector('.canvas-message').innerText.includes('HTTPS')")
            assert not j("document.querySelector('.canvas-form input[type=password]').value")
            assert not (root / "floe/canvas.json").exists()
            assert "example-only" not in str(app.lines) + (root / "floe/preferences.json").read_text()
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
            saved = json.loads((root / "floe/preferences.json").read_text())
            assert saved["widgets"]["canvas"] == j("state.prefs.widgets.canvas")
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


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", default="target/release/floe.exe")
    parser.add_argument("--loops", type=int, default=5)
    parser.add_argument("--cycles", type=int, default=3)
    parser.add_argument("--stress", action="store_true")
    parser.add_argument("--rounds", type=int, default=10)
    parser.add_argument("--soak", type=int, default=130)
    parser.add_argument("--ui", action="store_true")
    parser.add_argument("--lifecycle", action="store_true")
    parser.add_argument("--setup", action="store_true")
    parser.add_argument("--handoff", action="store_true")
    parser.add_argument("--icons", action="store_true")
    parser.add_argument("--craft", action="store_true")
    parser.add_argument("--stores", action="store_true")
    parser.add_argument("--google", action="store_true")
    parser.add_argument("--borders", action="store_true")
    parser.add_argument("--tiling", action="store_true")
    parser.add_argument("--arrange", action="store_true")
    parser.add_argument("--scenery", action="store_true")
    parser.add_argument("--popups", action="store_true")
    parser.add_argument("--widgets", action="store_true")
    parser.add_argument("--downloads", action="store_true")
    args = parser.parse_args()
    exe = Path(args.exe).resolve()
    print("bytes", exe.stat().st_size)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_port}/fixture"
    chosen = [
        f
        for f in (ui, lifecycle, setup, handoff, icons, craft, stores, google, borders, tiling, arrange, scenery, popups, widgets, downloads)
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
