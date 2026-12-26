"""Windows release host benchmark. Run with uv run --with websocket-client --with psutil."""

import argparse
import base64
import contextlib
import http.server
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

ICON = Path(__file__).parent.parent / "assets/sites/youtube.png"


class Fixture(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/icon.png":
            self.send_response(200)
            self.send_header("Content-Type", "image/png")
            self.end_headers()
            self.wfile.write(ICON.read_bytes())
            return
        if self.path == "/favicon.ico":
            self.send_error(404)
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


class App:
    def __init__(self, exe, root, url, setup=False):
        self.root = root
        settings = root / "floe"
        settings.mkdir(exist_ok=True)
        (settings / "preferences.json").write_text(
            json.dumps({"onboarded": not setup, "sidebar_mode": "push", "glass": True})
        )
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        env = dict(
            os.environ,
            LOCALAPPDATA=str(root),
            WEBVIEW2_USER_DATA_FOLDER=str(root / "wv"),
            WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={self.port}",
            FLOE_DIAGNOSTICS="1",
        )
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
        wait_for(lambda: self.js(condition))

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
        10,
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
        "Object.keys(LUCIDE).length===17 && !$('scenery').style.backgroundImage"
    )
    print("PASS sidebar 24 dimensions, 17 icons and scenery cleared", actual)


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


def reach_setup(app):
    """Skip the film and wait for the opening poem."""
    app.attach()
    app.check("film.playing || !!letterUI.node")
    app.check("film.on")
    app.js("film.cut()")
    app.check("!!letterUI.node && !letterUI.node.inert")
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


def click(app, selector):
    x, y = app.js(
        f"(()=>{{const r=document.querySelector({json.dumps(selector)}).getBoundingClientRect();"
        "return [r.x+r.width/2,r.y+r.height/2]})()"
    )
    for kind in ("mousePressed", "mouseReleased"):
        app.rpc(
            "Input.dispatchMouseEvent",
            type=kind,
            x=x,
            y=y,
            button="left",
            clickCount=1,
        )


def setup(exe, url):
    """The poem, the wind between the pages, every choice, and the last page."""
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
            reach_setup(app)
            j = app.js
            shown = "[...document.querySelectorAll('#letter .lines p:not([aria-hidden])')].map(p=>p.textContent)"
            seen = [j(shown)]
            most = 1
            for _ in range(4):
                before = seen[-1][0]
                app.check(f"{shown}[0]!=={json.dumps(before)}")
                most = max(
                    most, j("document.querySelectorAll('#letter .lines p').length")
                )
                seen.append(j(shown))
            assert all(len(x) == 1 for x in seen) and len({x[0] for x in seen}) == 5
            assert most == 2, most
            assert j("!document.querySelector('#letter .begin').inert")
            print(
                "PASS poem, one line at a time with a cross-fade:", [x[0] for x in seen]
            )

            turn(app, lambda: click(app, "#letter .begin .btn"), 1)
            named = (
                "[...document.querySelectorAll('.inks .opt')].every(o=>!/[a-zō]/i.test(o.innerText)"
                " && o.querySelector('.sw').offsetWidth>0 && /, /.test(o.ariaLabel))"
            )
            assert j(
                "document.querySelectorAll('#letter .inks .opt').length===6 && " + named
            )
            for choice, value, test in [
                ("theme", "asagi", "prefs.theme==='asagi'"),
                ("appearance", "light", "prefs.appearance==='light' && !isNight()"),
            ]:
                click(app, f"#letter [data-k={choice}][data-v={value}]")
                app.check(test)
            turn(app, lambda: key(app, "Enter", 13, "\r"), 2)
            app.check("document.fonts.size>=7")
            faces = j(
                "[...document.querySelectorAll('#letter .hand')].map(n=>getComputedStyle(n).fontFamily.split(',')[0])"
            )
            assert len(set(faces)) == 3, faces
            for value, face in [("pencil", "Klee One"), ("book", "Literata")]:
                click(app, f"#letter [data-k=font][data-v={value}]")
                app.check(
                    f"prefs.font==={json.dumps(value)} && getComputedStyle($('address')).fontFamily.includes({json.dumps(face)})"
                    f" && [...document.fonts].some(f=>f.family.includes({json.dumps(face)}) && f.status==='loaded')"
                )
            turn(app, lambda: click(app, "#letter .next"), 3)
            click(app, "#letter [data-k=glass][data-v='0']")
            app.check("!prefs.glass && !glass")
            turn(app, lambda: click(app, "#letter .next"), 4)
            for value, test in [
                ("top", "TOP()"),
                ("overlay", "!TOP() && prefs.sidebar_mode!=='push'"),
                ("push", "!TOP() && prefs.sidebar_mode==='push'"),
            ]:
                click(app, f"#letter [data-k=layout][data-v={value}]")
                app.check(test)
            turn(app, lambda: click(app, "#letter .back"), 3)
            turn(app, lambda: click(app, "#letter .next"), 4)
            turn(app, lambda: click(app, "#letter .next"), 5)
            click(app, "#letter [data-k=heard][data-v=x]")
            app.check("prefs.heard_from==='x'")
            turn(app, lambda: click(app, "#letter .next"), 6)
            assert j("document.activeElement.matches('#letter .blank input')")
            assert j(
                "document.querySelector('#letter .go label').innerText.startsWith('take me to')"
            )
            print(
                "PASS three fonts, ink, light, glass, tabs, Back; wind on all 8 turns"
            )
            print("page turn ms", summary(turns))

            width = "document.querySelector('.blank').offsetWidth"
            empty = j(width)
            app.rpc("Input.insertText", text="how cold is the drift ice")
            assert empty < 480 and j(width) > empty + 100, (empty, j(width))
            j("document.querySelector('.blank input').select()")
            app.rpc("Input.insertText", text="ftp://nowhere")
            key(app, "Enter", 13, "\r")
            app.check("!!document.querySelector('#go-hint.bad') && state.setup")
            j("document.querySelector('.blank input').select()")
            app.rpc("Input.insertText", text=url)
            key(app, "Enter", 13, "\r")
            app.check(
                "!state.setup && active().title==='Local fixture' && !letterUI.node"
            )
            assert j("state.prefs.font==='book' && state.prefs.search==='google'")
            print("PASS take me to: wrong address stays, right address opens")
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
                time.sleep(0.6)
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
            j("letterUI.turn(6)")
            app.check("letterUI.at===6 && !leaves.blowing")
            j('document.querySelector("#letter .next").click()')
            app.check(
                '!state.setup && scenic && document.activeElement.matches(".start input") && drawer.value===1'
            )
            time.sleep(0.8)
            verify_blank = j(
                'getComputedStyle($("scenery")).opacity==="1" && !!$("scenery").style.backgroundImage'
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
            app.check("active().url==='floe:settings'")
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
                "active().title==='Local fixture' && !scenic && !$('scenery').style.backgroundImage"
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
                            "!!letterUI.node && !letterUI.node.inert && !film.playing"
                        ),
                        40,
                    )
                    app.js("letterUI.turn(6)")
                    app.check("letterUI.at===6 && !leaves.blowing")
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
    parser.add_argument("--icons", action="store_true")
    args = parser.parse_args()
    exe = Path(args.exe).resolve()
    print("bytes", exe.stat().st_size)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_port}/fixture"
    chosen = [f for f in (ui, lifecycle, setup, icons) if getattr(args, f.__name__)]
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
