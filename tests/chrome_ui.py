"""The trusted chrome in real engines, without the app and without a profile.

After cargo build or cargo check, and once
uv run --with playwright playwright install webkit, run
uv run --with playwright python tests/chrome_ui.py [name ...]
"""
import base64
import json
import os
import random
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).parent.parent
REFERENCE = (ROOT / "tests/fixtures/drag_reference.js").read_text(encoding="utf8")
# The places of panes, as src/layout.rs sends them.
SPOTS = [[], [[0, 0, 2, 2]], [[0, 0, 1, 2], [1, 0, 2, 2]], [[0, 0, 1, 2], [1, 0, 2, 1], [1, 1, 2, 2]],
         [[0, 0, 1, 1], [1, 0, 2, 1], [1, 1, 2, 2], [0, 1, 1, 2]]]
TILES = {"left": {"slots": SPOTS, "order": [0, 1, 2, 3], "pair": "left"}}
PREFS = {
    "version": 1, "onboarded": True, "heard_from": None, "theme": "gunjo", "scene": "sakura",
    "tab_icon": "auto", "appearance": "light", "tab_position": "side", "glass": False,
    "clarity": 50, "sidebar_mode": "push", "font": "plain", "search": "google", "widgets": {},
}


def document():
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    files = [f for f in target.glob("debug/build/**/out/chrome.html")]
    html = max(files, key=lambda f: f.stat().st_mtime).read_text(encoding="utf8")
    return html.replace("__FLOE_NONCE__", "Zm9vYmFy").replace("__FLOE_CHANNEL__", "chrome")


def tab(id, folder=None, pinned=False, url=None):
    return {"id": id, "title": f"Tab {id}", "url": url or f"https://site{id}.test/", "pinned": pinned,
            "folder": folder, "icon": None, "loading": False, "fresh": False, "asleep": False}


def folder(id, pinned=False, open=True):
    return {"id": id, "name": f"Folder {id}", "pinned": pinned, "open": open}


def state(tabs=None, folders=(), splits=(), **more):
    tabs = tabs or [tab(1, url="about:blank")]
    active = more.pop("active", tabs[0]["id"])
    prefs = PREFS | more.pop("prefs", {})
    panes = next((s for s in splits if active in s), [active])
    return {
        "shield": {"host": None, "target": active, "enabled": True, "paused": False, "exempt": False,
                   "count": 0, "updating": False},
        "sound": None, "canRestore": False, "current": 1, "active": active, "panes": panes,
        "shape": "left", "splits": list(splits), "folders": list(folders), "setup": False,
        "prefs": prefs, "chosen": True, "backdrop": None, "material": False, "containers": True,
        "menu": None, "near": [], "mac": False, "maximized": False,
        "spaces": [[1, "Personal", "blue", len(tabs)], [2, "Work", "green", 1]], "tabs": tabs,
    } | more


class Chrome:
    def __init__(self, browser, html, first=None, width=1100, height=800):
        self.page = browser.new_page(viewport={"width": width, "height": height})
        self.page.set_default_timeout(5000)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        self.page.evaluate("""window.calls=[];window.ipc={postMessage:s=>calls.push(JSON.parse(s.slice(7)))};
            window.TILES=""" + json.dumps(TILES))
        self.page.set_content(html)
        self.js = self.page.evaluate
        self.render(first or state())

    def render(self, state):
        self.js("s => window.render(s)", state)
        self.until("floeCurve.resting")

    def until(self, check, seconds=5):
        # Playwright would compile this in the page, which its policy forbids.
        for _ in range(seconds * 50):
            if self.js(check):
                return
            self.page.wait_for_timeout(20)
        raise AssertionError("never came true: " + check)

    def close(self):
        assert not self.errors, self.errors
        self.page.close()


def notice_stays_long_enough_to_read(browser, html):
    """What was lost with a damaged file is said once, also over the setup."""
    words = ("Your last tabs and settings were damaged. floe kept a copy of both and "
             "brought back the pins it could read.")
    seen = "(()=>{const s=getComputedStyle(message);return s.visibility==='visible' && +s.opacity>.9})()"
    app = Chrome(browser, html, state(setup=True))
    app.js("words => window.notice(words, 6000)", words)
    app.until(seen)
    app.page.wait_for_timeout(3800)
    assert app.js(seen), "gone before it can be read"
    box = app.js("""(()=>{message.style.pointerEvents='auto';const r=message.getBoundingClientRect(),
      top=document.elementFromPoint(r.x+r.width/2,r.y+r.height/2);message.style.pointerEvents='';
      return {top:top?.id,x:r.x,right:r.right,h:r.height,wide:innerWidth}})()""")
    assert box["top"] == "message", f"covered by {box}"
    assert box["x"] >= 8 and box["right"] <= box["wide"] - 8 and box["h"] < 60, box
    app.until(f"!{seen}")
    # A short one keeps its time.
    app.js("window.notice('Saved')")
    app.until(seen)
    app.page.wait_for_timeout(3700)
    assert not app.js(seen)
    app.close()


def browsing_data_of_personal_can_be_cleared(browser, html):
    app = Chrome(browser, html, state([tab(1, url="floe:settings")]))
    row = app.page.locator("[data-row=clear]")
    line = row.locator(".line")
    assert "Clear browsing data" in line.inner_text() and "Personal" in line.inner_text()
    clears = "calls.filter(c => c.clearData !== undefined).map(c => c.clearData)"
    line.click()
    row.locator("p").wait_for(state="visible")
    app.until("document.querySelector('[data-row=clear] p').innerText !== ''")
    question = row.locator("p").inner_text()
    for part in ("“Personal”", "history", "cookies", "signs you out", "Saved passwords"):
        assert part in question, (part, question)
    app.until("document.activeElement.matches('[data-row=clear] .cancel')")
    assert app.js(clears) == [], "asks first"
    row.locator(".cancel").click()
    app.until("!document.querySelector('[data-row=clear]').classList.contains('open')")
    assert app.js(clears) == []
    assert app.js("document.activeElement.matches('[data-row=clear] .line')")
    line.click()
    row.locator(".save").click()
    assert app.js(clears) == [1]
    # It is always the container that is open now, and the row names it.
    app.until("!document.querySelector('[data-row=clear]').classList.contains('open')")
    line.click()
    app.render(state([tab(1, url="floe:settings")], current=2, spaces=[[1, "Personal", "blue", 1], [2, "<b>Work</b>", "green", 1]]))
    assert app.js("!document.querySelector('[data-row=clear].open')"), "still asks about the other one"
    assert "<b>Work</b>" in line.inner_text()
    line.click()
    assert "“<b>Work</b>”" in row.locator("p").text_content()
    row.locator(".save").click()
    assert app.js(clears) == [1, 2]
    app.close()


def crowd(rng, count, top=False):
    """A list with everything in it: tiles, pinned and shut folders, splits."""
    folders = [folder(9001, True), folder(9002, True, False), folder(9003), folder(9004, open=False), folder(9005)]
    # The host sends them in the order they were made. The list shows pinned ones first.
    rng.shuffle(folders)
    tabs, empty = [], rng.choice(folders)["id"]
    for id in range(1, count + 1):
        at = rng.random()
        if at < 0.12:
            tabs.append(tab(id, pinned=True))
        elif at < 0.7:
            home = rng.choice([f for f in folders if f["id"] != empty])
            tabs.append(tab(id, home["id"], home["pinned"]))
        else:
            tabs.append(tab(id))
    # Tabs of a split lie side by side, and share a folder or lie in none.
    splits, spare = [], [t for t in tabs if t["folder"] is None]
    for size in (2, 3, 4, 2):
        if len(spare) < size:
            break
        own = [spare.pop(rng.randrange(len(spare))) for _ in range(size)]
        splits.append([t["id"] for t in own])
    inside = [t["id"] for t in tabs if t["folder"] == folders[0]["id"]]
    if len(inside) > 3:
        splits.append(inside[1:3])
    return state(tabs, folders, splits, prefs={"tab_position": "top" if top else "side"})


def a_dragged_tab_lands_where_it_always_did(browser, html):
    for round in range(12):
        rng = random.Random(round)
        top = round % 3 == 2
        lots = crowd(rng, rng.choice([4, 9, 17, 40]), top)
        app = Chrome(browser, html, lots)
        app.js(REFERENCE)
        if round == 4:
            # Half way through opening a folder, places are still in motion.
            app.js("foldOf(state, state.folders[0]); folds.get(state.folders[0].id).set(.4)")
        split = {id for s in lots["splits"] for id in s}
        ids = [t["id"] for t in lots["tabs"]]
        some = {*rng.sample(ids, min(6, len(ids))), *rng.sample(sorted(split), min(4, len(split)))}
        points = [[id, rng.uniform(-60, 900 if top else 260), rng.uniform(-60, 80 if top else 1900), rng.uniform(-40, 60)]
                  for id in some for _ in range(40)]
        wrong = app.js("""points => points.flatMap(([id, x, y, left]) => {
            const plain = v => JSON.stringify(v && [v.tabs, v.id, v.split, v.folder]),
              want = reference.placeNear(id, x, y, left), got = placeNear(id, x, y, left);
            if (plain(want) !== plain(got)) return [[id, x, y, left, plain(want), plain(got)]];
            // The list is drawn from this, so it has to be the same as well.
            const flat = g => JSON.stringify([[...g], g.cards, g.pinCount, g.width, g.height, g.newY, g.rule]);
            const how = want || null;
            return flat(reference.tabGeometry(state, room4tabs, how)) === flat(tabGeometry(state, room4tabs, how))
              ? [] : [[id, x, y, left, 'geometry']];
        })""", points)
        assert not wrong, (round, len(wrong), wrong[0])
        app.close()


def of_two_places_in_one_spot_the_first_is_taken(browser, html):
    """The end of an open folder and the start of what follows it, in the top bar.
    Added up in another order, these numbers differ in the last digit."""
    folders = [folder(9005), folder(9001, True), folder(9002, True, False), folder(9004, open=False), folder(9003)]
    tabs = [tab(1, 9002, True), tab(2, 9003), tab(3, 9001, True), tab(4, 9003)]
    app = Chrome(browser, html, state(tabs, folders, prefs={"tab_position": "top"}))
    app.js(REFERENCE)
    for x in (721.1586201712443, 734.1355006385597, 741.0895046741691):
        assert app.js("x => [reference, { placeNear }].map(r => r.placeNear(4, x, 40, 0).folder)", x) == [9003, 9003], x
    app.close()


def saved_rows_drag_close_remove_and_undo(browser, html):
    folders = [folder(9001, True)]
    tabs = [tab(1, 9001, True), tab(2, pinned=True) | {"saved": True}, tab(3), tab(4)]
    app = Chrome(browser, html, state(tabs, folders, active=4))
    page = app.page
    assert app.js("geometry.get(2).w === geometry.get(3).w && !cells.get(2).grid")
    assert app.js("geometry.get(2).y < geometry.rule.y && geometry.rule.y < geometry.get(3).y")
    for i in (1, 2, 3):
        page.locator(f"[data-tab='{i}']").hover()
        assert app.js(f"cells.get({i}).n.querySelectorAll('.act:not([hidden])').length") == (1 if i == 3 else 2)
    assert app.js("commandRows('Move to Saved').some(([,a])=>a.shelve?.[1]==='saved')")
    assert app.js("commandRows('Folder 9001').some(([,a])=>a.shelve?.[1].folder===9001)")
    page.locator("[data-tab='3']").focus()
    page.keyboard.press("Shift+F10")
    app.until("menus.on && floeCurve.resting")
    page.keyboard.press("m")
    page.keyboard.press("Enter")
    app.until("calls.some(c=>c.shelve?.[1]==='saved') && !menus.on && floeCurve.resting")

    def move(i, destination, y):
        app.js("calls.length=0")
        row = page.locator(f"[data-tab='{i}']").bounding_box()
        x = row["x"] + 45
        page.mouse.move(x, row["y"] + 18)
        page.mouse.down()
        page.mouse.move(x, row["y"] + 26)
        app.until("!!drag?.moved")
        target = app.js("tabList.getBoundingClientRect().top + " + y)
        page.mouse.move(x, target, steps=8)
        page.mouse.up()
        command = app.js("calls.find(c=>c.arrange)?.arrange")
        assert command and command[1:] == [i, [], destination], (destination, command)
        moved = next(t for t in tabs if t["id"] == i)
        moved.update(saved=destination == "saved", pinned=destination != "regular",
                     folder=destination.get("folder") if isinstance(destination, dict) else None)
        tabs.sort(key=lambda t: command[0].index(t["id"]))
        app.render(state(tabs, folders, active=4))
        assert app.js("!arranged")

    # The indented trailing edge of the last folder still accepts a drop.
    assert app.js("placeNear(3, 125, geometry.get(1).y + 42, 14).folder") == 9001
    move(3, "saved", "geometry.savedY + 10")
    move(3, {"folder": 9001}, "geometry.get(9001).y + 16")
    move(3, "regular", "geometry.height - 10")
    move(2, "regular", "geometry.height - 10")
    assert app.js("!geometry.rule")
    move(2, "saved", "geometry.savedY + 10")
    page.locator("[data-tab='2']").hover()
    page.locator(".saved .act.close").click()
    assert app.js("calls.some(c=>c.close===2)")
    next(t for t in tabs if t["id"] == 2)["asleep"] = True
    app.render(state(tabs, folders, active=4))
    assert app.js("cells.get(2).n.classList.contains('unloaded')")
    page.locator(".saved .act.remove").click()
    assert app.js("calls.some(c=>c.removeSaved===2)")
    app.render(state([t for t in tabs if t["id"] != 2], folders, active=4, removed=2))
    page.locator("#message button").click()
    assert app.js("calls.some(c=>c.undoRemoval===2)")
    app.close()


def dragging_keeps_up_with_the_pointer(browser, html):
    """Every step has to fit into a frame, however long the list is."""
    late = []
    for count, limit in ((200, 8), (1000, 16)):
        tabs = [tab(i, 9001) for i in range(1, count + 1)] + [tab(i) for i in range(count + 1, count + 9)]
        app = Chrome(browser, html, state(tabs, [folder(9001)]))
        app.js("$('scroll').scrollTop = 0")
        first = app.page.locator(f"[data-tab='{3}']").bounding_box()
        x, y = first["x"] + 40, first["y"] + 18
        app.page.mouse.move(x, y)
        app.page.mouse.down()
        app.page.mouse.move(x, y + 9)
        assert app.js("drag.moved")
        spent = app.js("""([x, y]) => new Promise(done => {
          // A step is all that happens for one pointer event and the frame after it.
          const spent = []; let n = 0;
          const step = () => {
            const at = performance.now();
            tabList.onpointermove({ pointerId: drag.pointer, clientX: x, clientY: y + 60 + 380 * Math.abs(Math.sin(n / 4)), timeStamp: at });
            drawNow();
            spent.push(performance.now() - at);
            if (++n < 40) requestAnimationFrame(step);
            else done(spent.sort((a, b) => a - b));
          };
          step();
        })""", [x, y])
        middle, slow = spent[len(spent) // 2], spent[int(len(spent) * 0.9)]
        print(f"  {count} tabs: {middle:.1f} ms in the middle, {slow:.1f} ms at the slow end")
        assert app.js("arranged && arranged.tabs.length") == count + 8
        # The tab in the hand is under the pointer, not behind it.
        assert app.js("carry.y.value - (drag.trail.at(-1).y - drag.grabY)") == 0
        app.page.mouse.up()
        assert app.js("calls.some(c => c.arrange)")
        if middle >= limit:
            late.append(f"{count} tabs: {middle:.1f} ms")
        app.close()
    assert not late, late


def every_row_of_a_long_menu_can_be_read(browser, html):
    """Rows come in one after another, but all of them are there once it is open."""
    folders = [folder(9000 + i) for i in range(24)]
    app = Chrome(browser, html, state([tab(i) for i in range(1, 6)], folders))
    seen = "[...menus.n.querySelectorAll('.o')].map(n => +getComputedStyle(n).opacity)"
    for y, why in ((60, "down"), (780, "up")):
        app.js("y => menus.open({ tab: 2 }, { x: 40, y, w: 24, h: 24 }, { x: 8, y: 8, w: 240, h: 784 })", y)
        app.js("menus.p.set(.62)")
        coming = app.js(seen)
        first, last = (coming[-1], coming[0]) if why == "up" else (coming[0], coming[-1])
        assert first > last, (why, "they still come one after another", first, last)
        app.until("floeCurve.resting")
        app.js("menus.p.set(1)")
        rows = app.js(seen)
        assert len(rows) > 24 and min(rows) == 1, (why, rows)
        app.js("menus.close()")
        app.until("floeCurve.resting")
    # A short one opens as it always did.
    app.js("menus.open('list', { x: 40, y: 60, w: 24, h: 24 }, { x: 8, y: 8, w: 240, h: 784 })")
    app.js("menus.p.set(.6)")
    rows = app.js(seen)
    assert 1 < len(rows) <= 8
    for i, o in enumerate(rows):
        assert abs(o - min(1, max(0, 0.6 * 2.4 - 0.9 - i * 0.07))) < 0.01, (i, rows)
    app.js("menus.close()")
    app.close()


LIGHT = {"minute": 600, "scene": "sakura", "phase": "morning", "orb": {"x": 0.6, "y": 0.2, "moon": False},
         "sky": ["#5b8fd0", "#7aa6da", "#8fb7e4", "#c9dcf0", "#f3e6e2"], "haze": "#e8eef6", "deep": "#25324a", "water": "#7fa5c9",
         "sun": "#fff2d0", "disc": ["#ffffff", "#fff2d0", "#ffe0a0"], "glow": "#ffe9c0",
         "cloud": ["#ffffff", "#e9eef7", "#c9d5e8"], "bark": "#4a3a3a",
         "bloom": ["#ffd9e6", "#ffc4d8", "#f7a8c4", "#e88fb0", "#ffe9f0"], "shade": "#31405e", "lands": ["day", "day"],
         "blend": 0, "glowing": 0.5, "clouds": 0.8, "shading": 0.1, "daylight": 1, "stars": 0, "fireflies": 0,
         "petals": 1, "birds": 0}


def with_a_view(browser, html, first):
    """Answers for the scenery what the host answers, and counts what is painted."""
    app = Chrome(browser, html, state([tab(1), tab(2)]))
    pictures = {f"sakura/{n}": base64.b64encode((ROOT / f"assets/sky/sakura/{n}.webp").read_bytes()).decode()
                for n in ("day", "left", "right")}
    app.js("""([light, pictures]) => {
      window.painted = []; window.frame = 0;
      (function f() { frame++; requestAnimationFrame(f) })();
      const big = Object.getOwnPropertyDescriptor(HTMLCanvasElement.prototype, 'width');
      Object.defineProperty(HTMLCanvasElement.prototype, 'width', { ...big, set(v) {
        if (v && this.closest?.('.sky-view')) painted.push([this.className, frame]);
        big.set.call(this, v) } });
      ipc.postMessage = s => { const c = JSON.parse(s.slice(7)); calls.push(c);
        if (c.daylight) setTimeout(() => receiveDaylight({ ...light, minute: c.daylight[0], scene: c.daylight[1] }));
        if (c.sky) setTimeout(() => receiveSky(c.sky, pictures[c.sky])) } }""", [LIGHT, pictures])
    app.render(first)
    return app


BAKED = "document.querySelector('.sky-view').classList.contains('baked')"
PAGE, NEW = state([tab(1), tab(2)]), state([tab(1), tab(3, url="about:blank")], active=3)


def the_view_is_still_there_for_the_next_new_tab(browser, html):
    app = with_a_view(browser, html, NEW)
    app.until(BAKED)
    layers = app.js("painted.length")
    assert layers >= 7, app.js("painted")
    asked = app.js("calls.filter(c => c.sky).length")
    # Away for longer than it takes to fade, and back.
    app.render(PAGE)
    app.page.wait_for_timeout(700)
    app.render(NEW)
    app.page.wait_for_timeout(300)
    assert app.js(BAKED)
    assert app.js("painted.length") == layers, "painted all over again"
    assert app.js("calls.filter(c => c.sky).length") == asked
    # It is given back after a while in which nobody opens one.
    app.js("sky.keep = 60")
    app.render(PAGE)
    app.until("[...$('scenery').querySelectorAll('canvas')].every(c => !c.width && !c.height)")
    assert not app.js("$('scenery').dataset.phase")
    app.render(NEW)
    app.until(BAKED)
    app.close()


def the_view_is_painted_between_frames(browser, html):
    """All of it at once would hold up the tab that is just coming in."""
    app = with_a_view(browser, html, NEW)
    app.until(BAKED)
    frames = app.js("painted.map(p => p[1])")
    most = max(frames.count(f) for f in frames)
    assert most <= 2, app.js("painted")
    app.close()


def the_view_is_painted_once_after_a_resize(browser, html):
    app = with_a_view(browser, html, NEW)
    app.until(BAKED)
    app.page.wait_for_timeout(100)
    app.js("painted.length = 0")
    for i in range(12):
        app.page.set_viewport_size({"width": 1100 - 30 * i, "height": 800 - 12 * i})
        app.page.wait_for_timeout(16)
        # It covers the window all the way.
        box = app.js("(r => [r.x, r.y, r.right - innerWidth, r.bottom - innerHeight])(document.querySelector('.sky-view').getBoundingClientRect())")
        assert box[0] <= 0.5 and box[1] <= 0.5 and box[2] >= -0.5 and box[3] >= -0.5, box
    assert app.js("painted.length") == 0, app.js("painted")
    app.until(BAKED + " && painted.some(p => p[0] === 'sky-fog')")
    app.page.wait_for_timeout(300)
    names = app.js("painted.map(p => p[0])")
    assert names.count("sky-land") == 1, names
    assert app.js("(a => [a.width, a.height])($('air'))") == app.js("[$('scenery').offsetWidth, $('scenery').offsetHeight]")
    app.close()


def folding_only_moves_what_can_be_seen(browser, html):
    """The cost of a frame may not grow with a list that is mostly out of sight."""
    count = 600
    tabs = [tab(i, 9001) for i in range(1, count + 1)] + [tab(i) for i in range(count + 1, count + 9)]
    app = Chrome(browser, html, state(tabs, [folder(9001)]))
    app.js("""window.touched = new Set(); window.most = window.between = 0;
      const was = window.requestAnimationFrame; new MutationObserver(all => { for (const m of all) if (m.target.matches('.tab')) touched.add(m.target) })
        .observe(tabList, { subtree: true, attributes: true, attributeFilter: ['style'] });
      (function f() { most = Math.max(most, touched.size); touched.clear();
        const v = folds.get(9001)?.value; if (v > 0 && v < 1) between++; was(f) })()""")
    where = "[...cells].map(([id, c]) => [id, c.n.style.transform, c.n.style.visibility, c.n.style.opacity, c.n.style.clipPath])"
    for down in (0, 5000):
        app.js("y => { $('scroll').scrollTop = y }", down)
        app.page.wait_for_timeout(80)
        for step in ("shut", "open"):
            app.js("most = between = 0")
            # A click folds it at once, and then the host says so too.
            app.js("heads.get(9001).fold.onclick()")
            app.js("s => window.render(s)", state(tabs, [folder(9001, open=step == "open")]))
            app.until("between")
            app.until("floeCurve.resting")
            assert app.js("most") <= 150, (step, down, app.js("most"))
            app.until("!stale.size")
            # Where everything ends up is what drawing all of it gives.
            got = app.js(where)
            app.js("sight.high = 0; tabDirty = true; drawNow(); sight.high = $('scroll').clientHeight")
            assert got == app.js(where), (step, down)
    # What scrolling brings into view in the middle of it is where it belongs.
    app.js("$('scroll').scrollTop = 0")
    app.render(state(tabs, [folder(9001, open=False)]))
    app.until("!stale.size")
    app.js("s => window.render(s)", state(tabs, [folder(9001)]))
    app.page.wait_for_timeout(120)
    off = app.js("""new Promise(done => { $('scroll').scrollTop = 3000; requestAnimationFrame(() => requestAnimationFrame(() => {
      const box = $('scroll').getBoundingClientRect(), home = tabList.getBoundingClientRect();
      done([...cells].filter(([id, c]) => { const g = geometry.get(id), y = home.y + g.y;
        return y > box.y && y < box.bottom && Math.abs(c.n.getBoundingClientRect().y - y) > 1 }).map(([id]) => id)) })) })""")
    assert not off, off
    app.close()


def a_page_says_how_it_follows_the_window(browser, html):
    """The host moves pages together with the window. It has to end up where the
    chrome puts them a moment later."""
    ids = [1, 2, 3, 4]
    for shape, many in (("left", 1), ("left", 2), ("left", 3), ("left", 4)):
        tabs = [tab(i) for i in ids]
        own = ids[:many]
        app = Chrome(browser, html, state(tabs, splits=[own] if many > 1 else [], shape=shape))
        app.js("splitX.set(320); splitY.set(610)")
        last = "calls.filter(c => c.layout?.length).at(-1).layout"
        def rest():
            app.js("window.placed()")
            app.page.wait_for_timeout(60)
            app.js("window.placed()")
            app.page.wait_for_timeout(30)
            return app.js(last)
        before = rest()
        assert len(before) == many
        for size in ((860, 640), (1300, 900)):
            app.page.set_viewport_size({"width": size[0], "height": size[1]})
            after = {p["id"]: p for p in rest()}
            for p in before:
                w, h, l, t, r, b = p["span"]
                assert [w, h] == [1100, 800]
                dx, dy = size[0] - w, size[1] - h
                want = after[p["id"]]
                got = [p["x"] + l * dx, p["y"] + t * dy, p["x"] + p["width"] + r * dx, p["y"] + p["height"] + b * dy]
                real = [want["x"], want["y"], want["x"] + want["width"], want["y"] + want["height"]]
                assert all(abs(a - c) <= 1.5 for a, c in zip(got, real)), (many, size, got, real)
            assert [after[i]["span"][:2] for i in after] == [list(size)] * many
        app.close()


def settings_come_in_without_measuring_or_fonts(browser, html):
    app = Chrome(browser, html, state([tab(1), tab(2, url="floe:settings")]))
    asks = "calls.filter(c => c.font).map(c => c.font)"
    app.js("""window.read = []; for (const [k, on] of [['scrollHeight', Element], ['clientHeight', Element], ['scrollWidth', Element],
        ['offsetTop', HTMLElement], ['offsetHeight', HTMLElement]]) {
      const was = Object.getOwnPropertyDescriptor(on.prototype, k);
      Object.defineProperty(on.prototype, k, { ...was, get() { if (settings.contains(this)) read.push(k); return was.get.call(this) } }) }""")
    first_section = "general" if app.js('navigator.platform.includes("Mac")') else "look"
    current = "settings.querySelector('.toc [aria-current=true]').dataset.to"
    for _ in range(2):
        app.js("read.length = 0")
        app.js("s => window.render(s)", state([tab(1), tab(2, url="floe:settings")], active=2))
        assert app.js("settings.isConnected") and app.js("read") == [], app.js("read")
        app.until("floeCurve.resting")
        assert app.js(asks) == []
        assert app.js(current) == first_section, app.js(current)
        # It starts at the top again, wherever it was left.
        app.js("settings.scrollTop = 1e5")
        app.until(f"{current} !== '{first_section}'")
        app.render(state([tab(1), tab(2, url="floe:settings")]))
        app.until("!settings.isConnected")
    app.render(state([tab(1), tab(2, url="floe:settings")], active=2))
    # The keyboard gets there as well as the pointer.
    app.js("settings.querySelector('[data-row=font] .line').focus()")
    assert app.js(asks) == ["work", "book", "pencil"]
    app.page.locator("[data-row=font] .line").hover()
    assert len(app.js(asks)) == 3
    app.close()


def folding_leaves_the_words_of_a_row_alone(browser, html):
    tabs = [tab(i, 9001) for i in range(1, 60)] + [tab(60), tab(61)]
    app = Chrome(browser, html, state(tabs, [folder(9001)], active=60))
    app.js("""window.told = 0; new MutationObserver(all => { told += all.filter(m => m.target.closest('.tab')).length })
      .observe(tabList, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ['title', 'aria-current', 'aria-label', 'aria-busy', 'class'] })""")
    app.render(state(tabs, [folder(9001, open=False)], active=60))
    assert app.js("told") == 0
    # And what is new is still said.
    tabs[0] = tabs[0] | {"title": "Another name"}
    app.render(state(tabs, [folder(9001) | {"name": "Else"}], active=61))
    assert app.js("cells.get(1).label.textContent") == "Another name"
    assert app.js("cells.get(2).select.getAttribute('aria-description')") == "In folder Else"
    assert app.js("[60, 61].map(id => cells.get(id).select.getAttribute('aria-current'))") == ["false", "true"]
    app.close()


def mac(passkey="none", url="https://github.com/sessions/two-factor/webauthn", access="unsupported", **more):
    return state([tab(1, url=url) | {"passkey": passkey}, tab(2)], mac=True, passkeys=access, **more)


OFFER = "document.getElementById('passkey')"
SEEN = f"(n => !!n && !n.hidden && !n.inert && +getComputedStyle(n).opacity > .99)({OFFER})"
BOX = "(n => (r => [r.x, r.y, r.right, r.bottom])(n.getBoundingClientRect()))"
STILL = f"({OFFER}?.getAnimations() ?? []).length === 0"


def a_passkey_page_offers_safari(browser, html):
    """The chip in the field becomes the offer, on one shape and one curve."""
    for top, width in ((True, 1220), (True, 760), (False, 1100)):
        prefs = {"tab_position": "top" if top else "side"}
        app = Chrome(browser, html, mac(prefs=prefs), width=width)
        assert app.js("!passkeys.hidden") and app.js(OFFER) is None
        # Pressing the chip only asks the host.
        app.page.locator("#passkeys").click()
        assert app.js("calls.at(-1)") == "passkeys"
        chip = app.js(BOX + "(passkeys)")
        app.js("s => { window.render(s); window.morph = passkey.getAnimations()[0]; morph.pause(); morph.currentTime = 0 }", mac("offered", prefs=prefs))
        first = app.js("""(() => { const r = passkey.getBoundingClientRect(),
          cut = getComputedStyle(passkey).clipPath.match(/inset\\(([^)]*?)(?: round|\\))/)[1].split(' ').map(parseFloat),
          [t, right = t, b = t, l = right] = cut; return [r.x + l, r.y + t, r.right - right, r.bottom - b] })()""")
        assert all(abs(a - b) <= 1 for a, b in zip(first, chip)), (top, "starts as the chip", first, chip)
        assert app.js("[morph.effect.getTiming().easing, morph.effect.getTiming().duration]") == ["cubic-bezier(0.65, 0, 0.35, 1)", 300]
        app.js("morph.play()")
        app.until(SEEN + " && " + STILL)
        field, offer = app.js(BOX + "(field)"), app.js(BOX + "(passkey)")
        assert offer[0] >= field[0] - .5 and offer[2] <= field[2] + .5, (field, offer)
        assert not top or offer[0] - field[0] >= 110, "the site's name is covered"
        button = app.page.locator("#passkey .safari")
        assert button.inner_text() == "Sign in with Safari"
        inside = app.js(BOX + "(document.querySelector('#passkey .safari'))")
        assert inside[0] >= offer[0] and inside[2] <= offer[2] and inside[3] <= offer[3], (offer, inside)
        words = app.js("document.querySelector('#passkey p').textContent")
        assert "can’t use passkeys on a Mac yet" in words and "finish in Safari" in words, words
        assert app.js("[...document.querySelectorAll('#passkey :is(b, span)')].every(n => n.scrollWidth <= n.clientWidth + 1 || getComputedStyle(n).display === 'inline')")
        # No address is ever sent. The host reads its own.
        button.click()
        assert app.js("calls.at(-1)") == {"safari": 1}
        app.render(mac("sent", prefs=prefs))
        words = app.js("document.querySelector('#passkey p').textContent")
        assert "finishes in Safari and stays there" in words and "won’t carry back to floe" in words, words
        app.page.locator("#passkey .later").click()
        assert app.js("calls.at(-1)") == {"dismissPasskeys": 1}
        app.render(mac("dismissed", prefs=prefs))
        app.until("passkey.hidden && !passkeys.hidden && !passkeys.inert && +getComputedStyle(passkeys).opacity > .99")
        app.close()


def every_word_of_an_offer_fits(browser, html):
    # 420 is the smallest window of the app.
    for top, width in ((True, 1220), (True, 1061), (True, 1060), (True, 881), (True, 880), (True, 741), (True, 740), (True, 600), (True, 599), (True, 420), (False, 1100)):
        prefs = {"tab_position": "top" if top else "side"}
        app = Chrome(browser, html, mac(prefs=prefs), width=width)
        for kind, access in (("offered", "unsupported"), ("offered", "denied"), ("offered", "authorized"),
                             ("sent", "unsupported"), ("sentHome", "unsupported"), ("failed", "unsupported")):
            app.render(mac(prefs=prefs))
            app.render(mac(kind, access=access, prefs=prefs))
            app.until(SEEN + " && " + STILL)
            wrong = app.js("""(() => { const box = n => n.getBoundingClientRect(), all = box(passkey), p = passkey.querySelector('p'),
              cut = p.scrollWidth > p.clientWidth + 1 || p.scrollHeight > p.clientHeight + 1,
              out = [...passkey.children].filter(n => box(n).x < all.x - 1 || box(n).right > all.right + 1
                || box(n).y < all.y - 1 || box(n).bottom > all.bottom + 1).length;
              return cut || out ? [p.textContent, p.scrollWidth, p.clientWidth, p.scrollHeight, p.clientHeight, out] : null })()""")
            assert wrong is None, (top, width, kind, access, wrong)
            # What can be seen, not what is in the document.
            seen, box = app.js("passkey.querySelector('p').innerText"), app.js(BOX + "(passkey.querySelector('p'))")
            assert box[2] - box[0] > 80 and box[3] - box[1] > 12, (top, width, kind, box)
            assert {"offered": "asskeys", "failed": "Safari didn’t open", "sent": "in Safari and stays there",
                    "sentHome": "in Safari and stays there"}[kind] in seen, (top, width, kind, seen)
        app.close()


def an_offer_can_change_its_mind_halfway(browser, html):
    app = Chrome(browser, html, mac())
    app.js("s => window.render(s)", mac("offered"))
    app.js("(a => { a.pause(); a.currentTime = 150 })(passkey.getAnimations()[0])")
    before = app.js("[getComputedStyle(passkey).clipPath, +getComputedStyle(passkey).opacity]")
    app.js("s => { window.render(s); const a = passkey.getAnimations()[0]; a.pause(); a.currentTime = 0 }", mac("dismissed"))
    after = app.js("[getComputedStyle(passkey).clipPath, +getComputedStyle(passkey).opacity]")
    assert before == after, (before, after)
    app.js("passkey.getAnimations()[0].play()")
    app.until("passkey.hidden")
    app.close()


def an_offer_belongs_to_its_tab(browser, html):
    app = Chrome(browser, html, mac("offered"))
    app.until(SEEN)
    app.render(mac("offered", active=2))
    assert app.js("passkey.hidden && passkeys.hidden")
    app.render(mac("offered"))
    assert app.js(SEEN) and app.js(STILL), "it was here before and does not move again"
    # A page that asks where no chip was shown still has one to grow from.
    away = "https://example.org/account"
    app.render(mac(url=away))
    assert app.js("passkeys.hidden")
    app.render(mac("offered", url=away))
    app.until(SEEN)
    assert app.js("!passkeys.hidden")
    app.render(mac("offered", setup=True))
    assert app.js("passkeys.hidden && passkey.inert")
    app.close()


def a_hidden_sidebar_comes_out_for_an_offer(browser, html):
    prefs = {"sidebar_mode": "overlay"}
    app = Chrome(browser, html, mac(prefs=prefs))
    assert app.js("getComputedStyle(document.querySelector('aside')).visibility") == "hidden"
    app.render(mac("offered", prefs=prefs))
    app.until(SEEN + " && getComputedStyle(document.querySelector('aside')).visibility === 'visible'")
    app.render(mac("dismissed", prefs=prefs))
    app.until("getComputedStyle(document.querySelector('aside')).visibility === 'hidden'")
    app.close()


def the_keyboard_follows_the_offer(browser, html):
    app = Chrome(browser, html, mac())
    app.page.keyboard.press("Tab")
    app.js("passkeys.focus()")
    app.render(mac("offered"))
    assert app.js("document.activeElement.className") == "safari"
    app.page.keyboard.press("Escape")
    assert app.js("calls.at(-1)") == {"dismissPasskeys": 1}
    app.render(mac("dismissed"))
    assert app.js("document.activeElement.id") == "passkeys"
    # A page that asks by itself leaves the keyboard where it is.
    app.js("address.focus()")
    app.render(mac("offered"))
    assert app.js("document.activeElement.id") == "address"
    app.close()


def without_motion_the_offer_only_fades(browser, html):
    app = Chrome(browser, html, mac())
    app.page.emulate_media(reduced_motion="reduce")
    app.js("s => window.render(s)", mac("offered"))
    assert app.js("passkey.getAnimations()[0].effect.getKeyframes().every(k => !k.clipPath || k.clipPath === 'none')")
    app.until(SEEN)
    app.close()


def begin_setup(app):
    app.until("film.playing || !!letterUI.node")
    app.js("film.cut()")
    app.until("letterUI.node && letterUI.open", 15)


def windows_never_hears_of_safari(browser, html):
    app = Chrome(browser, html, state([tab(1, url="https://github.com/sessions/two-factor/webauthn")]))
    assert app.js("passkeys.hidden") and app.js(OFFER) is None
    assert app.js("commandRows('passkey').length") == 0
    app.js("s => window.render(s)", state(setup=True))
    begin_setup(app)
    assert app.js("[...letterUI.node.querySelectorAll('.pg')].map(p => p.dataset.page)") == ["place", "ink", "tabs", "clarity", "go"]
    assert "Safari" not in app.js("letterUI.node.textContent")
    app.close()


def the_setup_of_a_mac_explains_passkeys(browser, html):
    names = "[...letterUI.node.querySelectorAll('.pg')].map(p => p.dataset.page)"
    app = Chrome(browser, html, mac(setup=True))
    begin_setup(app)
    assert app.js(names) == ["place", "ink", "tabs", "clarity", "passkeys", "go"]
    for _ in range(3):  # without glass there is no question about it
        app.js("letterUI.turn(letterUI.at + 1)")
        app.until("!letterUI.turning")
    page = "letterUI.node.querySelector('[data-page=passkeys]')"
    assert app.js("letterUI.at") == 4 and app.js(f"getComputedStyle({page}).visibility") == "visible"
    words = app.js(f"{page}.querySelector('p').textContent")
    for part in ("Sign in with Safari", "Passwords", "password manager", "2FA"):
        assert part in words, words
    assert words.count(". ") == 1, "two sentences at most"
    # The text stays on the card, above the buttons.
    low = app.js(f"{page}.querySelector('p').getBoundingClientRect().bottom"), app.js("letterUI.node.querySelector('.foot').getBoundingClientRect().top")
    assert low[0] <= low[1], low
    # Enter goes on, although there is nothing to pick.
    app.page.keyboard.press("Enter")
    app.until("!letterUI.turning && letterUI.at === 5")
    app.close()
    # A build with Apple's entitlement has nothing to explain.
    app = Chrome(browser, html, mac(setup=True, access="authorized"))
    begin_setup(app)
    assert "passkeys" not in app.js(names)
    app.close()


TESTS = [saved_rows_drag_close_remove_and_undo, a_passkey_page_offers_safari, every_word_of_an_offer_fits, an_offer_can_change_its_mind_halfway, an_offer_belongs_to_its_tab,
         a_hidden_sidebar_comes_out_for_an_offer, the_keyboard_follows_the_offer, without_motion_the_offer_only_fades,
         windows_never_hears_of_safari, the_setup_of_a_mac_explains_passkeys, notice_stays_long_enough_to_read, browsing_data_of_personal_can_be_cleared,
         a_dragged_tab_lands_where_it_always_did, of_two_places_in_one_spot_the_first_is_taken,
         dragging_keeps_up_with_the_pointer, every_row_of_a_long_menu_can_be_read,
         the_view_is_still_there_for_the_next_new_tab, the_view_is_painted_between_frames,
         the_view_is_painted_once_after_a_resize, folding_only_moves_what_can_be_seen,
         a_page_says_how_it_follows_the_window, settings_come_in_without_measuring_or_fonts,
         folding_leaves_the_words_of_a_row_alone]


def run(name):
    failed = 0
    html = document()
    with sync_playwright() as engines:
        options = {"channel": "msedge"} if name == "chromium" and sys.platform == "win32" else {}
        browser = getattr(engines, name).launch(**options)
        for test in TESTS:
            if len(sys.argv) > 1 and not any(a in test.__name__ for a in sys.argv[1:]):
                continue
            try:
                test(browser, html)
                print("PASS", name, test.__name__)
            except Exception as error:
                failed += 1
                print("FAIL", name, test.__name__, "\n ", f"{type(error).__name__}: {error}"[:900])
        browser.close()
    return failed


if __name__ == "__main__":
    with ThreadPoolExecutor() as pool:
        sys.exit(min(1, sum(pool.map(run, ["chromium", "webkit"]))))
