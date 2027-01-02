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
    def __init__(self, browser, html, first=None, width=1100, height=800, apple=False):
        self.page = browser.new_page(viewport={"width": width, "height": height})
        self.page.set_default_timeout(5000)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        self.page.evaluate("""window.calls=[];window.ipc={postMessage:s=>calls.push(JSON.parse(s.slice(7)))};
            window.TILES=""" + json.dumps(TILES))
        if apple:  # what only a Mac has in its Settings
            self.page.evaluate("Object.defineProperty(navigator, 'platform', {get: () => 'MacIntel'}); 0")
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
        assert app.js(f"cells.get({i}).n.querySelectorAll('.act').length") == 1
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
    app.js("calls.length=0")
    page.locator("[data-tab='2']").dispatch_event("auxclick", {"button": 1})
    assert app.js("calls.some(c=>c.close===2) && !calls.some(c=>c.removePin)")
    next(t for t in tabs if t["id"] == 2)["asleep"] = True
    app.render(state(tabs, folders, active=4))
    assert app.js("cells.get(2).n.classList.contains('unloaded')")
    assert not app.js("document.querySelectorAll('.act.remove').length")
    # Besides the ×, the menu and the command palette remove it.
    for rows in ("menuFor({tab: 2}).map(r => [r.say, r.act])", "(commandIndex = null, state.active = 2, commandRows('Remove from Saved'))"):
        assert app.js(rows + ".some(([say, act]) => say === 'Remove from Saved' && act.removePin === 2)"), rows
    app.js("commandIndex = null, state.active = 4")
    page.locator(".saved .act.close").click()
    assert app.js("calls.some(c=>c.removePin===2)")
    app.render(state([t for t in tabs if t["id"] != 2], folders, active=4, removed=2))
    page.locator("#message button").click()
    assert app.js("calls.some(c=>c.undoRemoval===2)")
    app.close()

    # The × takes every kind of pin off the list, and closes any other tab.
    tabs = [tab(1, pinned=True), tab(2, pinned=True) | {"saved": True}, tab(3, folder=9001, pinned=True), tab(4)]
    for i, place in ((1, "pinned tabs"), (2, "Saved"), (3, "pinned folder"), (4, None)):
        app = Chrome(browser, html, state(tabs, folders, active=4))
        page = app.page
        page.locator(f"[data-tab='{i}']").hover()
        app.js("calls.length=0")
        close = page.locator(f".tab:has([data-tab='{i}']) .act.close")
        assert close.get_attribute("aria-label") == (f"Close tab and remove from {place}" if place else "Close Tab 4")
        close.click()
        assert app.js("calls.filter(c=>c.close||c.removePin)") == [{"removePin" if place else "close": i}]
        if place:
            app.render(state([t for t in tabs if t["id"] != i], folders, active=4, removed=i))
            assert app.js("$('message').firstChild.textContent").endswith("Removed from " + place)
        app.close()


def deleting_a_folder_keeps_its_rows_and_offers_undo(browser, html):
    tabs = [tab(1, 9001, True), tab(2, 9001, True), tab(3, pinned=True) | {"saved": True}, tab(4)]
    app = Chrome(browser, html, state(tabs, [folder(9001, True)], active=4))
    top = app.js("geometry.get(9001).y")
    items = app.js("menuFor({folder: 9001}).filter(i => i.act.deleteFolder).map(i => [i.act.deleteFolder, i.note])")
    assert items == [[9001, "Its tabs stay pinned"]], items
    kept = [t | ({"folder": None, "saved": True} if t["folder"] else {}) for t in tabs]
    app.render(state(kept, active=4, deletedFolder=9001))
    places = app.js("[1, 2, 3].map(i => geometry.get(i).y)")
    assert places == sorted(places) and abs(places[0] - top) < 38, (top, places)
    assert app.js("message.firstChild.data") == "Folder deleted"
    app.page.locator("#message button").click()
    assert app.js("calls.some(c => c.undoFolder === 9001)")
    app.render(state(tabs, [folder(9001, True)], active=4))
    app.until("!message.textContent")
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


def widgets_are_only_there_with_their_feature(browser, html):
    """Without it nothing mentions them, and a layout from before is kept."""
    kept = {"canvas": [120, 300]}
    app = Chrome(browser, html, state(prefs={"widgets": kept}))
    on = app.js("WIDGETS")
    parts = "document.querySelectorAll('.customize,.widget-picker,.home-widget').length"
    assert app.js(parts) == (3 if on else 0)
    assert app.js("document.querySelector('.start').children.length") == (4 if on else 1)
    assert app.js("calls.some(c => c.canvas)") == on
    # The field follows the search engine either way.
    app.js("choose('search', 'bing')")
    assert app.js("document.querySelector('.start form input').placeholder") == "Bing or address"
    assert app.js("calls.filter(c => c.choose).at(-1).choose[0].widgets") == kept
    app.render(state([tab(1), tab(2, url="floe:settings")], active=2, prefs={"widgets": kept}))
    app.until("settings.isConnected")
    app.js("settings.querySelector('[data-to=commands]').click()")
    assert app.js("settings.querySelectorAll('.command-group .row').length > 40")
    assert app.js("/widget|canvas/i.test(settings.textContent)") == on
    assert app.js("[...settings.querySelectorAll('.command-group')].every(g => g.querySelector('.row'))")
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


def the_key_is_quiet_and_only_asks_the_host(browser, html):
    """floe draws the offer natively. In here there is a key that asks for it, and no second prompt."""
    for top in (True, False):
        prefs = {"tab_position": "top" if top else "side"}
        app = Chrome(browser, html, mac(prefs=prefs), width=1220 if top else 1100)
        asked = "calls.filter(c => c.passkeys !== undefined).map(c => c.passkeys)"
        look = "(n => (s => [s.color, s.height, s.borderRadius])(getComputedStyle(n)))"
        assert app.js("!passkeys.hidden && passkeys.textContent.trim() === '' && passkeys.getAttribute('aria-label') === 'Passkey help'")
        assert app.js(look + "($('passkeys'))") == app.js(look + "($('find'))"), ("the key looks like its neighbor", app.js(look + "($('passkeys'))"), app.js(look + "($('find'))"))
        app.page.locator("#passkeys").click()
        assert app.js(asked) == [False]
        spot = app.js("passkeySpot()")
        app.js("passkeys.focus()")
        app.page.keyboard.press("Enter")
        assert app.js(asked) == [False, True]
        # The offer is there: the key makes room and moves nothing.
        place = app.js("$('find').getBoundingClientRect().x")
        for kind in ("offered", "failed", "sent", "sentHome"):
            app.render(mac(kind, prefs=prefs))
            app.until("getComputedStyle(passkeys).visibility === 'hidden'")
            assert app.js("$('find').getBoundingClientRect().x") == place and app.js("passkeySpot()") == spot
            assert "Safari" not in app.js("document.body.innerText"), "a second prompt"
        app.render(mac("dismissed", prefs=prefs))
        app.until("getComputedStyle(passkeys).visibility === 'visible' && +getComputedStyle(passkeys).opacity > .99")
        app.close()


def the_key_belongs_to_its_tab(browser, html):
    app = Chrome(browser, html, mac("dismissed", url="https://example.org/account"))
    assert app.js("!passkeys.hidden"), "a page that asked keeps the way back"
    app.render(mac("dismissed", active=2))
    assert app.js("passkeys.hidden")
    app.render(mac(url="https://example.org/account"))
    assert app.js("passkeys.hidden")
    # Without a key the offer hangs from the address field.
    assert app.js("passkeySpot().join() === (r => [r.x, r.y, r.width, r.height])(field.getBoundingClientRect()).join()")
    assert app.js("commandRows('passkey').map(row => row[1])") == [{"passkeys": True}]
    app.render(mac("offered", setup=True))
    assert app.js("passkeys.hidden")
    app.close()


BROWSERS = [{"label": "<b>One</b>", "bookmarks": True, "history": True, "bookmark_count": 1, "history_count": 2300},
            {"label": "Locked", "bookmarks": False, "history": False, "bookmark_count": 0, "history_count": 0}]
WHERE = "(s => { const r = tour.node.querySelector(s).getBoundingClientRect(); return [r.x, r.y, r.width, r.height].map(Math.round) })"
FRESH = [[1, "Personal", "indigo", 1]]


def first_start():
    return state(setup=True, spaces=FRESH, prefs={"onboarded": False})


def begin_tour(browser, html, first=None, quick=True, **size):
    app = Chrome(browser, html, **size)
    if quick:
        app.js("floeCurve.rate = 20")
    if browser.browser_type.name == "webkit":
        # It paints in software here. One test looks at the painting itself.
        app.js("strokeArt.make = () => null; 0")
    app.js("s => window.render(s)", first or first_start())
    app.until("tour.resting")
    return app


def turn(app, to):
    app.js("i => tour.turn(i)", to)
    app.until(f"tour.at === {to} && tour.resting")


def sent(app, name):
    return app.js("n => calls.filter(c => c[n] !== undefined).map(c => c[n])", name)


def the_frame_of_the_tour_never_moves(browser, html):
    """One heading and one choice, always at the same place, and inside the window."""
    for width, height in ((1220, 800), (920, 600), (800, 700), (460, 820), (420, 640), (420, 320), (360, 480), (1920, 1080)):
        app = begin_tour(browser, html, width=width, height=height)
        assert app.js("[...tour.node.querySelectorAll('.pg')].map(p => p.dataset.page)") == ["welcome", "import", "containers", "light", "signin"]
        assert "Safari" not in app.js("tour.node.textContent")
        app.js("p => window.browserProfiles(p)", BROWSERS)
        places = set()
        for page in range(5):
            if page:
                turn(app, page)
            seen = app.js("[...tour.node.querySelectorAll('.pg')].filter(p => getComputedStyle(p).visibility === 'visible' && !p.inert).map(p => p.dataset.page)")
            assert seen == [app.js("tour.page")], seen
            name = f"[data-page={seen[0]}]"
            heading, back, steps = (app.js(WHERE + f"('{n}')") for n in (name + " h1", ".back", ".steps"))
            places.add((*heading[:2], back[0], back[1], steps[1]))
            assert app.js("tour.node.querySelector('.steps').getAttribute('aria-label')") == f"Step {page + 1} of 5"
            for part in (f"{name} h1", ".back", ".next"):
                x, y, w, h = app.js(WHERE + f"('{part}')")
                assert x >= 0 and y >= 0 and x + w <= width and y + h <= height, (width, height, part, x, y, w, h)
            # What is picked never lies under the buttons.
            pick = app.js(WHERE + f"('{name} .pick')")
            assert pick[1] + pick[3] <= back[1], (width, height, name, pick, back)
            wide = app.js(f"[...tour.node.querySelectorAll('{name} :is(h1 span,.says b)')].map(n => {{const r = document.createRange(); r.selectNodeContents(n); const b = r.getBoundingClientRect(); return b.right}})")
            assert max(wide) <= width, (width, wide)
        assert len(places) == 1, places
        app.close()


def the_tour_is_left_with_what_was_picked(browser, html):
    app = begin_tour(browser, html)
    assert app.js("$('panes').inert && sidebar.inert && $('bar').inert")
    app.js("p => window.browserProfiles(p)", BROWSERS)
    # Enter goes on, from wherever the page put the keyboard.
    app.page.keyboard.press("Enter")
    app.until("tour.page === 'import' && tour.resting")
    rows = app.js("[...tour.node.querySelectorAll('.from .opt')].map(r => [r.querySelector('b').textContent, r.getAttribute('aria-checked'), r.disabled])")
    assert rows == [["Start fresh", "true", False], ["<b>One</b>", "false", False], ["Locked", "false", True]], rows
    assert sent(app, "import") == [], "nothing comes along unasked"
    app.page.keyboard.press("ArrowDown")
    app.until("tour.node.querySelector('.next').innerText.startsWith('Import')")
    app.page.keyboard.press("Enter")
    assert sent(app, "import") == [[1, {"browser": {"index": 0, "bookmarks": True, "history": True}}]]
    assert app.js("tour.page") == "import", "it waits"
    app.js("window.importFinished({bookmarks:1,history:2300,passwords:null,warnings:[]}, 1)")
    app.until("tour.node.querySelector('[data-page=import] .heard').textContent.startsWith('Imported 1 bookmark')")
    app.page.keyboard.press("Enter")
    app.until("tour.page === 'containers' && tour.resting")
    # A lost choice of the keyboard is not a choice: only a press changes one.
    boxes = "[...tour.node.querySelectorAll('.sides .opt')].map(b => [b.querySelector('b').textContent, b.getAttribute('aria-checked')])"
    assert app.js(boxes) == [["Personal", "true"], ["Work", "true"], ["School", "false"]]
    app.page.keyboard.press("Space")
    assert app.js(boxes)[0] == ["Personal", "true"], "what is there stays"
    app.page.keyboard.press("ArrowDown")
    app.page.keyboard.press("Space")
    app.page.keyboard.press("ArrowDown")
    app.page.keyboard.press("Space")
    assert app.js(boxes) == [["Personal", "true"], ["Work", "false"], ["School", "true"]]
    assert app.js("[...tour.node.querySelectorAll('.names [role=tab]')].map(b => b.innerText.trim())") == ["Personal", "School"]
    app.page.keyboard.press("Enter")
    app.until("tour.page === 'light' && tour.resting")
    app.page.keyboard.press("ArrowDown")
    app.until("isNight()")
    assert sent(app, "choose")[-1][0]["appearance"] == "dark"
    turn(app, 4)
    assert sent(app, "preferences") == sent(app, "seedContainers") == []
    app.js("tour.node.querySelector('.next').click()")
    assert sent(app, "seedContainers") == [[["School", "moss"]]]
    assert sent(app, "preferences")[0]["onboarded"] is True
    app.js("s => window.render(s)", state(prefs={"appearance": "dark"}))
    app.until("!document.querySelector('#tour')")
    assert app.js("!$('panes').inert && !sidebar.inert && document.activeElement.matches('.start input')")
    app.close()
    # Whoever skips it gets nothing but the browser.
    app = begin_tour(browser, html)
    app.js("tour.node.querySelector('.back').click()")
    assert sent(app, "seedContainers") == [] and sent(app, "preferences")[0]["onboarded"] is True
    app.close()
    # The second time, what exists is shown and nothing is ticked for them.
    app = begin_tour(browser, html, state(setup=True, spaces=[[1, "Personal", "indigo", 2], [2, "work", "teal", 1]]))
    turn(app, 2)
    assert app.js(boxes) == [["Personal", "true"], ["work", "true"], ["School", "false"]]
    app.close()


def the_tour_gets_over_a_change_of_mind(browser, html):
    app = begin_tour(browser, html)
    app.js("p => window.browserProfiles(p)", [BROWSERS[1], BROWSERS[0]])
    turn(app, 1)
    label = "tour.node.querySelector('[data-page=%s]').getAttribute('aria-label')"
    assert app.js(label % "import") == "Step 2 of 5"
    # The arrows go past a browser that cannot be read.
    picked = "tour.node.querySelector('.from [aria-checked=true] b').textContent"
    app.page.keyboard.press("ArrowDown")
    assert app.js(picked) == "<b>One</b>" and app.js("document.activeElement.matches('.from [aria-checked=true]')")
    app.page.keyboard.press("ArrowDown")
    assert app.js(picked) == "Start fresh"
    app.page.keyboard.press("ArrowUp")
    # What did not come along can be asked for again.
    word = "tour.node.querySelector('.next').firstChild.textContent"
    for answer in ("null", "{bookmarks:0,history:0,passwords:null,warnings:['Close the browser and try again.']}, 1"):
        app.page.keyboard.press("Enter")
        app.until(word + " === 'Importing'")
        app.js(f"window.importFinished({answer})")
        app.until(word + " === 'Import' && tour.node.querySelector('[data-page=import] .heard').textContent.includes('ry again')")
    assert len(sent(app, "import")) == 2
    # A container is left out while another one is shown.
    turn(app, 2)
    box = "tour.node.querySelectorAll('.sides .opt')[%d].click()"
    view = """(() => { const b = tour.node.querySelector('.mini').getBoundingClientRect(), x = b.x + b.width / 2;
        return [...tour.node.querySelectorAll('.space')].filter(n => { const r = n.getBoundingClientRect(); return r.x < x && r.right > x }).map(n => n.querySelector('b').textContent).join() })()"""
    app.js(box % 2)
    app.until(f"tour.resting && {view} === 'Reading list'")
    app.js(box % 1)
    app.until(f"tour.resting && {view} === 'Reading list'")
    app.js(box % 2)
    app.until(f"tour.resting && {view} === 'Morning paper'")
    # It is played again while the last one is still going away.
    app.js("floeCurve.rate = 1; tour.turn(4); tour.node.querySelector('.back').click(); 0")
    app.js("tour.turn(0); 0")
    app.until("tour.at === 0")
    app.js("tour.node.querySelector('.back').click()")
    assert app.js("s => (window.render(s), window.old = tour.node, old.inert)", state())
    app.render(state(setup=True, spaces=FRESH))
    assert app.js("tour.node !== old && !old.isConnected && tour.node.isConnected && !tour.node.inert")
    app.page.wait_for_timeout(2000)
    assert app.js("document.querySelectorAll('#tour').length === 1 && $('panes').inert && tour.node.isConnected")
    # This time nothing is ticked for them.
    assert app.js("[...tour.node.querySelectorAll('.sides .opt')].map(b => b.getAttribute('aria-checked'))") == ["true", "false", "false"]
    app.close()


def a_long_list_of_browsers_fits_in_a_low_window(browser, html):
    app = begin_tour(browser, html, width=420, height=320)
    app.js("p => window.browserProfiles(p)", [BROWSERS[0] | {"label": f"Browser {i}"} for i in range(8)])
    turn(app, 1)
    seen = """(s => { const r = tour.node.querySelector(s).getBoundingClientRect(), b = tour.node.querySelector('.from').getBoundingClientRect(), f = tour.node.querySelector('footer').getBoundingClientRect();
        return [r.top - b.top, b.bottom - r.bottom, f.top - r.bottom].map(Math.round) })"""
    for key in ["ArrowDown"] * 8 + ["ArrowUp"] * 3:
        app.page.keyboard.press(key)
        above, below, _ = app.js(seen + "(':focus')")
        assert above >= 0 and below >= 0, (key, above, below)
    app.page.keyboard.press("Enter")
    app.js("window.importFinished({bookmarks:0,history:0,passwords:null,warnings:['Close the browser and try again.']}, 1)")
    app.until("tour.node.querySelector('[data-page=import] .heard').textContent.includes('Close the browser')")
    _, below, foot = app.js(seen + "('[data-page=import] .heard')")
    assert below < 0 <= foot, (below, foot)
    app.close()


def the_tour_keeps_the_keyboard(browser, html):
    app = begin_tour(browser, html)
    turn(app, 4)
    assert app.js("tour.node.querySelector('[data-page=signin]').getAttribute('aria-label')") == "Step 5 of 5. Sign in without a password. Ask Windows Hello."
    assert app.js("tour.node.matches('[role=dialog][aria-modal=true]')")
    stops = []
    for _ in range(5):
        app.page.keyboard.press("Tab")
        stops.append(app.js("document.activeElement.className.split(' ').pop() || document.activeElement.ariaLabel"))
    assert stops == ["back", "next", "Search or enter address", "play", "back"], stops
    assert app.js("getComputedStyle(document.activeElement).outlineStyle") == "solid", "the keyboard can be seen"
    app.js("tour.node.querySelector('.play').focus()")
    app.page.keyboard.press("Enter")
    app.until("tour.demo === 'sheet' && document.activeElement.matches('.yes')")
    sheet = app.js("tour.node.querySelector('.sheet').innerText")
    assert "Demo" in sheet and "Windows Hello" in sheet and "nothing is signed in" in sheet, sheet
    for _ in range(3):
        app.page.keyboard.press("Tab")
        assert app.js("!!document.activeElement.closest('.sheet')")
    assert app.js("tour.node.querySelector('.col').inert && +getComputedStyle(tour.node.querySelector('.stand.on')).opacity === 1")
    x, y, w, h = app.js(WHERE + "('.sheet')")
    app.page.mouse.click(x - 30, y + h // 2)
    assert app.js("tour.demo === 'sheet' && !!document.activeElement.closest('.sheet')"), "the page behind the sheet takes nothing"
    app.page.keyboard.press("Escape")
    app.until("tour.demo === '' && document.activeElement.matches('.play') && tour.node.querySelector('.sheet').hidden")
    app.page.keyboard.press("Enter")
    app.until("document.activeElement.matches('.yes')")
    app.page.keyboard.press("Enter")
    app.until("tour.demo === 'done' && document.activeElement.matches('.next')")
    assert app.js("tour.page") == "signin", "the same press does not leave the tour"
    assert sent(app, "fromSafari") == []
    app.close()


def safari_state(alone=False, imported=False, waits=False):
    return {"alone": alone, "imported": imported, "waits": waits}


def says(app, word, count=0, names=(), into=None):
    """The host is played by hand. It says how far the import is."""
    app.js("a => window.safariImport(...a)", [word, {"count": count, "names": list(names), "into": into} if count else {}])


WORD = "tour.node.querySelector('.next').firstChild.textContent"
HEARD = "tour.node.querySelector('[data-page=%s] .heard').textContent"
COUNT = "tour.node.querySelector('.steps').getAttribute('aria-label')"
SITES = ("google.com", "github.com", "amazon.com")


def safari_comes_over_with_one_button(browser, html):
    app = begin_tour(browser, html, mac(setup=True, safari=safari_state(), spaces=FRESH, prefs={"onboarded": False}))
    assert app.js("[...tour.node.querySelectorAll('.pg')].map(p => p.dataset.page)")[-3:] == ["signin", "allow", "came"]
    turn(app, 4)
    # What may not be needed is not counted.
    assert app.js(COUNT) == "Step 5 of 5" and app.js(WORD) == "Import from Safari"
    assert "Windows" not in app.js("tour.node.textContent")
    assert sent(app, "fromSafari") == [], "nothing is read unasked"
    # The host may say something new at any time.
    app.render(mac(url="https://another.test/", setup=True, safari=safari_state(), spaces=FRESH, prefs={"onboarded": False}))
    app.page.keyboard.press("Enter")
    assert sent(app, "fromSafari") == ["import"]
    says(app, "busy")
    app.until(WORD + " === 'One moment'")
    app.page.keyboard.press("Enter")
    app.js("tour.node.querySelector('.later').click()")
    assert sent(app, "fromSafari") == ["import"] and app.js("tour.page") == "signin", "it is on its way"
    # Back calls it off, also if the host never answers. What was on its way changes nothing.
    app.js("tour.node.querySelector('.back').click()")
    app.until("tour.page === 'light' && tour.resting")
    assert sent(app, "fromSafari") == ["import", "stop"]
    for word in ("busy", "none", "over"):
        says(app, word)
        assert app.js(WORD) not in ("One moment", "Try again") and app.js("tour.page") == "light"
    turn(app, 4)
    app.until("tour.page === 'signin'")
    assert app.js(WORD) == "Import from Safari" and app.js(HEARD % "signin") == ""
    app.page.keyboard.press("Enter")
    says(app, "over")
    assert app.js(WORD) == "Import from Safari", "the end of the last one"
    says(app, "busy")
    app.js("calls = calls.filter(c => c.fromSafari !== 'stop').slice(0, -1); 0")
    for word, part in (("none", "no saved sign-ins"), ("unread", "didn’t work")):
        says(app, word)
        app.until(HEARD % "signin" + f".includes('{part}') && " + WORD + " === 'Try again'")
    app.page.keyboard.press("Enter")
    assert sent(app, "fromSafari") == ["import"] * 2
    says(app, "busy")
    # The page turns by itself then. Whoever is typing an address goes on with that.
    app.page.keyboard.type("neverssl")
    says(app, "done", 1204, SITES, "Personal")
    app.until("tour.page === 'came' && tour.resting")
    app.page.keyboard.type(".com")
    assert app.js(f"{FIELD}.value") == "neverssl.com" and app.js(f"document.activeElement === {FIELD}")
    app.js(f"{FIELD}.value = ''; {FIELD}.dispatchEvent(new Event('input')); tour.node.querySelector('[data-page=came]').focus()")
    # The screen between them never came, so there are six and not seven.
    assert app.js(COUNT) == "Step 6 of 6"
    words = app.js("tour.node.querySelector('[data-page=came]').innerText.replace(/\\s+/g, ' ')")
    assert words.startswith("Brought over sign-ins for 1,204 sites.") and "And 1,201 more." in words, words
    assert "If a site still asks, sign in there once." in words, "it promises no more than it knows"
    assert app.js("[...tour.node.querySelectorAll('.came b')].map(b => b.textContent)") == list(SITES)
    assert words.count("In Personal") == 3, words
    read = app.js("(n => [n.getAttribute('aria-label'), document.getElementById(n.getAttribute('aria-describedby')).textContent])(document.activeElement)")
    assert "Brought over sign-ins for 1,204 sites." in read[0] and "google.com" in read[1], read
    says(app, "done", 1, ["<b>one</b>.test"])
    app.until("tour.node.querySelector('[data-page=came] h1').textContent.endsWith('for 1 site.')")
    assert app.js("tour.node.querySelector('.came b').textContent") == "<b>one</b>.test" and "more" not in app.js(HEARD % "came")
    app.page.keyboard.press("Enter")
    assert sent(app, "preferences")[0]["onboarded"] is True
    app.close()
    # Whoever wants none of it is done here, with what they picked.
    app = begin_tour(browser, html, mac(setup=True, safari=safari_state(), spaces=FRESH, prefs={"onboarded": False}))
    turn(app, 4)
    app.js("tour.node.querySelector('.later').click()")
    assert sent(app, "preferences")[0]["onboarded"] is True and sent(app, "fromSafari") == []
    assert sent(app, "seedContainers") == [[["Work", "rust"]]]
    app.close()


def the_one_screen_that_explains_the_switch(browser, html):
    for alone in (True, False):
        safari = safari_state(alone=alone)
        app = begin_tour(browser, html, mac(setup=True, safari=safari, spaces=FRESH, prefs={"onboarded": alone}))
        pages = app.js("[...tour.node.querySelectorAll('.pg')].map(p => p.dataset.page)")
        assert (pages == ["allow", "came"]) == alone, pages
        if not alone:
            turn(app, 4)
            app.page.keyboard.press("Enter")
            says(app, "busy")
        says(app, "closed")
        app.until("tour.page === 'allow' && tour.resting && document.activeElement.matches('[data-page=allow]')")
        name = app.js("[tour.node.getAttribute('aria-label'), document.getElementById(tour.node.getAttribute('aria-describedby'))?.textContent]")
        assert name[0] == ("Import from Safari" if alone else "Welcome to floe") and name[1], name
        read = app.js("(n => [n.getAttribute('aria-label'), document.getElementById(n.getAttribute('aria-describedby')).textContent])(document.activeElement)")
        assert "macOS asks you to allow this once." in read[0] and "Turn on the floe switch" in read[1], read
        assert app.js(COUNT) == ("Step 1 of 2" if alone else "Step 6 of 7")
        picture = app.js("tour.node.querySelector('.stand.on [role=img]').getAttribute('aria-label')")
        assert picture.startswith("Picture") and "switch beside floe" in picture, picture
        assert app.js(WORD) == "Open System Settings" and "allow" not in sent(app, "fromSafari")
        app.page.keyboard.press("Enter")
        assert sent(app, "fromSafari")[-1] == "allow"
        # macOS may close floe now, so what was picked is handed over before that.
        assert sent(app, "seedContainers") == ([] if alone else [[["Work", "rust"]]])
        says(app, "waiting")
        app.until(HEARD % "allow" + ".includes('Turn on floe in the list')")
        # Back in floe, and the switch is still off.
        app.js("document.hasFocus = () => true; dispatchEvent(new Event('focus')); 0")
        app.until(HEARD % "allow" + ".includes('Press + and pick it')", 6)
        if alone:
            assert app.js("tour.node.querySelector('.back').innerText") == "Close"
        else:
            app.js("tour.node.querySelector('.back').click()")
            app.until("tour.page === 'signin' && tour.resting")
            assert sent(app, "fromSafari")[-1] == "stop"
            app.page.keyboard.press("Enter")
            says(app, "closed")
            app.until("tour.page === 'allow' && tour.resting")
            # Back at once, before the host has said a word.
            app.js("tour.node.querySelector('.next').click(); tour.node.querySelector('.back').click()")
            assert sent(app, "fromSafari")[-2:] == ["allow", "stop"]
            app.until("tour.page === 'signin' && tour.resting")
            app.page.keyboard.press("Enter")
            says(app, "closed")
            app.until("tour.page === 'allow' && tour.resting")
            app.page.keyboard.press("Enter")
            says(app, "waiting")
        # The switch is on. Nobody has to press anything any more.
        count = len(app.js("calls"))
        says(app, "busy")
        app.until(WORD + " === 'One moment'")
        says(app, "done", 23, SITES)
        app.until("tour.page === 'came' && tour.resting")
        assert not [c for c in app.js("calls")[count:] if "fromSafari" in c]
        words = app.js("tour.node.querySelector('[data-page=came]').innerText.replace(/\\s+/g, ' ')")
        assert words.startswith("Brought over sign-ins for 23 sites.") and "And 20 more." in words, words
        assert app.js(COUNT) == ("Step 2 of 2" if alone else "Step 7 of 7")
        assert app.js(WORD) == ("Done" if alone else "Open floe")
        text = app.js("[...tour.node.querySelectorAll('[data-page=signin],[data-page=allow],[data-page=came],[data-for=allow]')].map(n => n.textContent).join(' ')").lower()
        assert not [w for w in ("cookie", "container", "sandbox", "folder", "directory", "binary", "file") if w in text], text
        app.page.keyboard.press("Enter")
        assert sent(app, "preferences")[-1]["onboarded"] is True
        assert len(sent(app, "seedContainers")) == (0 if alone else 1), "once is enough"
        app.close()
    # In a small window the picture comes when it is asked for, and goes with any key.
    app = begin_tour(browser, html, mac(setup=True, safari=safari_state(alone=True), prefs={"onboarded": True}), width=700, height=440)
    seen = "tour.node.querySelector('.stand.on .shot').checkVisibility()"
    assert not app.js(seen)
    app.page.keyboard.press("Tab")
    assert app.js("document.activeElement.matches('.see')")
    app.page.keyboard.press("Enter")
    assert app.js(seen) and app.js("document.activeElement.matches('.see[aria-expanded=true]')")
    app.page.keyboard.press("Escape")
    assert not app.js(seen) and app.js("tour.page") == "allow"
    app.close()
    # The wide button keeps clear of the marks beside it, and stays in the window.
    for width, height in ((1220, 800), (920, 600), (460, 820), (420, 320), (360, 480)):
        app = begin_tour(browser, html, mac(setup=True, safari=safari_state(alone=True), prefs={"onboarded": True}), width=width, height=height)
        back, steps, next_ = (app.js(WHERE + f"('{n}')") for n in (".back", ".steps", ".next"))
        marks = app.js("(s => s.checkVisibility({visibilityProperty: true}))(tour.node.querySelector('.steps'))")
        assert next_[0] + next_[2] <= width and back[0] + back[2] <= next_[0], (width, back, next_)
        assert not marks or back[0] + back[2] <= steps[0] and steps[0] + steps[2] <= next_[0], (width, back, steps, next_)
        app.close()
    # Where nothing may move, the switch of the picture is on.
    app = Chrome(browser, html)
    app.page.emulate_media(reduced_motion="reduce")
    app.js("strokeArt.make = () => null; 0")
    app.render(mac(setup=True, safari=safari_state(alone=True), prefs={"onboarded": True}))
    app.until("tour.node && tour.resting")
    assert app.js("tour.node.querySelector('.stand').getAnimations({subtree: true}).length") == 0
    assert app.js("getComputedStyle(tour.node.querySelector('.wet')).clipPath") == "none"
    app.close()


def floe_goes_on_after_it_was_opened_again(browser, html):
    """macOS closes floe when the switch is turned on, and opens it again."""
    for alone in (False, True):
        app = begin_tour(browser, html, mac(setup=True, safari=safari_state(alone=alone, waits=True), prefs={"onboarded": alone}, spaces=[[1, "Personal", "indigo", 1], [2, "Work", "rust", 0]]))
        assert app.js("tour.page") == "allow" and app.js("[...tour.node.querySelectorAll('.pg')].filter(p => !p.inert).length") == 1
        assert "Turn on floe" in app.js(HEARD % "allow")
        says(app, "busy")
        says(app, "done", 2, SITES[:2])
        app.until("tour.page === 'came' && tour.resting")
        app.page.keyboard.press("Enter")
        assert sent(app, "preferences")[0]["onboarded"] is True and sent(app, "seedContainers") == []
        app.close()


def settings_import_again(browser, html):
    settings = lambda **k: mac(url="floe:settings", safari=safari_state(**k))
    app = Chrome(browser, html, settings(), apple=True)
    row = "document.querySelector('#bring-sign-ins')"
    value, told, button = row + ".querySelector('.value').textContent", row + ".querySelector('small')", row + ".querySelector('button')"
    assert app.js(f"{row}.isConnected && {row}.querySelectorAll('button').length") == 1, "one button"
    assert app.js(value) == "Import" and app.js(told + ".hidden")
    app.js(button + ".click()")
    assert sent(app, "fromSafari") == ["import"]
    says(app, "busy")
    assert app.js(value) == "Importing…" and app.js(button + ".disabled")
    app.render(settings())
    assert app.js(value) == "Importing…", "the host may say something else meanwhile"
    says(app, "done", 23, SITES, "Work")
    assert app.js(value) == "Import again" and not app.js(button + ".disabled")
    assert app.js(told + ".textContent") == "Brought over sign-ins for 23 sites: google.com, github.com, amazon.com and 20 more. They are in Work."
    assert app.js(f"(t => t.scrollWidth <= t.clientWidth && t.getBoundingClientRect().bottom <= {row}.getBoundingClientRect().bottom)({told})"), "all of it can be read"
    says(app, "unread")
    assert "didn’t work" in app.js(told + ".textContent") and app.js(value) == "Import again"
    # If macOS keeps Safari closed, the tour has the screen for it, and the row is as before.
    says(app, "closed")
    assert app.js(told + ".hidden") and not app.js(button + ".disabled")
    # Whoever leaves that screen while it is on its way finds the button as it was.
    says(app, "busy")
    says(app, "over")
    assert app.js(told + ".hidden") and not app.js(button + ".disabled") and app.js(value) == "Import again"
    app.close()
    app = Chrome(browser, html, settings(imported=True), apple=True)
    app.until(value + " === 'Import again'")
    app.close()


def the_stroke_is_painted_and_follows_the_answers(browser, html):
    app = Chrome(browser, html, width=700, height=440)
    app.js("""const make = strokeArt.make; window.seen = {};
        strokeArt.make = (c) => { const art = make(c), paint = art.paint; art.paint = (v) => (Object.assign(seen, v), paint(v)); return art }; 0""")
    app.js("floeCurve.rate = 20")
    app.js("s => window.render(s)", first_start())
    app.until("tour.resting", 20)
    assert app.js("!tour.node.matches('.plain') && seen.dusk === 0 && seen.bloom === 1")
    at = [app.js("seen.cam")]
    for page in range(1, 5):
        app.js("i => tour.turn(i)", page)
        app.until(f"tour.at === {page} && tour.resting", 20)
        at.append(app.js("seen.cam"))
    assert at == sorted(set(at)), at
    app.js("tour.turn(3); 0")
    app.until("tour.at === 3 && tour.resting", 20)
    app.js("tour.node.querySelector('[data-v=dark]').click()")
    app.until("seen.dusk === 1", 20)
    app.close()


FIELD = "tour.node.querySelector('.ask input')"


def an_address_can_be_typed_from_the_first_moment(browser, html):
    # It can be seen and pressed in every window, and lies on nothing else.
    for os in (state, mac):
        for width, height in ((1220, 800), (800, 700), (460, 820), (420, 640), (420, 320), (360, 480)):
            app = begin_tour(browser, html, os(setup=True, spaces=FRESH, prefs={"onboarded": False}), width=width, height=height)
            x, y, w, h = app.js(WHERE + "('.ask')")
            assert w >= 150 and h >= 28 and x >= (84 if os is mac else 12) and x + w <= width - (12 if os is mac else 140), (width, height, x, y, w, h)
            assert app.js(f"document.activeElement === {FIELD}"), "the caret is in it"
            for page in range(5):
                if page:
                    turn(app, page)
                assert app.js("([x, y]) => document.elementFromPoint(x, y)?.closest('.ask') !== null", [x + w // 2, y + h // 2])
                for part in (".pg:not([inert]) h1", ".stand.on .mini"):
                    under = app.js("s => { const n = tour.node.querySelector(s), r = n?.checkVisibility() && n.getBoundingClientRect(); return r ? r.top : 9999 }", part)
                    assert under >= y + h, (width, height, page, part, under, y + h)
            app.close()
    # Without a press, before anything else: it opens, and the tour is over.
    app = begin_tour(browser, html)
    app.page.keyboard.type("neverssl.com/a?b")
    assert app.js("getComputedStyle(tour.node.querySelector('.next kbd')).visibility") == "hidden", "Enter does something else now"
    app.page.keyboard.press("Enter")
    order = app.js("calls.filter(c => c.preferences || c.go).map(c => c.go || c.preferences.onboarded)")
    assert order == [True, "neverssl.com/a?b"], order
    assert sent(app, "seedContainers") == []
    app.page.keyboard.press("Enter")
    assert len(sent(app, "go")) == 1, "once"
    app.js("floeCurve.rate = 1")
    app.render(state([tab(1, url="https://neverssl.com/a?b") | {"loading": True}]))
    app.until("!document.querySelector('#tour')", 2)
    assert app.js("!$('bar').inert && address.value === 'https://neverssl.com/a?b'")
    app.close()
    # Nothing typed: Enter begins the tour, as the button says.
    app = begin_tour(browser, html)
    app.page.keyboard.press("Enter")
    app.until("tour.page === 'import' && tour.resting")
    assert sent(app, "go") == [] and app.js(f"document.activeElement !== {FIELD}")
    # Later on a letter finds it, and so does the shortcut.
    app.page.keyboard.type("floe")
    assert app.js(f"document.activeElement === {FIELD} && {FIELD}.value === 'floe'")
    app.js("tour.node.querySelector('.back').focus()")
    app.js("window.openBar('url')")
    assert app.js(f"document.activeElement === {FIELD} && {FIELD}.selectionEnd === 4")
    # What cannot be opened is said, and the browser is there to try again.
    app.js(f"{FIELD}.value = 'javascript:alert(1)'")
    app.page.keyboard.press("Enter")
    assert sent(app, "go")[-1:] == ["javascript:alert(1)"]
    app.render(state())
    app.js("window.invalidAddress()")
    assert app.js("$('message').textContent.includes('can’t be opened')") and app.js("address.value") == "javascript:alert(1)"
    app.close()
    # The one screen that belongs to Settings has the address bar right behind it.
    app = begin_tour(browser, html, mac(setup=True, safari=safari_state(alone=True), prefs={"onboarded": True}))
    assert app.js("!tour.node.querySelector('.ask')")
    app.js("window.openBar('url')")
    app.close()


def a_site_without_https_is_called_that(browser, html):
    app = Chrome(browser, html, state([tab(1, url="https://safe.test/")]))
    seen = "!$('insecure').hidden && $('insecure').checkVisibility()"
    assert not app.js(seen)
    for url, plain in (("http://old.test/", True), ("http://localhost.old.test/", True), ("http://localhost:8000/", False), ("http://127.0.0.1/", False),
                       ("http://[::1]:80/", False), ("about:blank", False), ("https://http.test/", False), ("http://192.168.0.1/", True)):
        app.render(state([tab(1, url=url)]))
        assert bool(app.js(seen)) == plain, url
    assert app.js("$('insecure').innerText") == "Not secure"
    x, y, w, h = app.js("(() => { const r = $('insecure').getBoundingClientRect(), a = address.getBoundingClientRect(); return [r.x, r.width, a.right, a.width] })()")
    assert y > 40 and x >= w and h > 60, (x, y, w, h)
    app.js("$('insecure').click()")
    assert "no secure connection" in app.js("$('message').textContent")
    app.close()


def what_is_said_of_a_page_stays_until_it_is_gone(browser, html):
    """While the host makes the page of a tab, the one before it is still on screen."""
    shield = lambda id, host: {**state([tab(1)])["shield"], "target": id, "host": host}
    old, new = tab(1, url="http://old.test/"), tab(2, url="https://new.test/")
    app = Chrome(browser, html, state([old, new], shield=shield(1, "old.test")))
    said = "[!$('insecure').hidden, $('shield').dataset.action, address.value, address.placeholder]"
    was = app.js(said)
    assert was[0] and "old.test" in was[1], was
    coming = {**new, "coming": True, "going": True, "loading": True, "fresh": True}
    app.render(state([old, coming], active=2, panes=[2], shield=shield(2, "new.test")))
    assert app.js(said) == [*was[:2], "", "Opening…"]
    app.js("address.focus()")
    assert app.js("address.value") == ""
    app.js("$('shield').click()")
    assert not sent(app, "pauseSite")
    app.render(state([old, new], active=2, panes=[2], shield=shield(2, "new.test")))
    now = app.js(said)
    assert not now[0] and "new.test" in now[1] and now[2] == "https://new.test/", now
    # A page that wakes without https is called that as soon as it is there.
    app.render(state([{**old, "coming": True, "going": True}, new], active=1, shield=shield(1, "old.test")))
    assert not app.js(said)[0]
    app.render(state([old, new], active=1, shield=shield(1, "old.test")))
    assert app.js(said)[0]
    app.close()


def the_tour_is_calm_and_does_without_a_painting(browser, html):
    app = Chrome(browser, html)
    app.page.emulate_media(reduced_motion="reduce")
    if browser.browser_type.name == "webkit":
        app.js("strokeArt.make = () => null; 0")  # as in begin_tour
    app.render(first_start())
    app.until("tour.node && tour.resting")
    for page in range(1, 5):
        app.js("i => tour.turn(i)", page)
        moved = app.js("tour.node.getAnimations({subtree:true}).filter(a => a.effect.getKeyframes().some(k => k.transform || k.translate)).length")
        assert moved == 0 and app.js("floeCurve.resting")
        app.until("tour.resting", 1)
    app.close()
    # Without WebGL a plain stroke lies on the paper and everything else is the same.
    app = Chrome(browser, html)
    app.js("HTMLCanvasElement.prototype.getContext = (get => function (kind, ...a) { return kind === 'webgl' ? null : get.call(this, kind, ...a) })(HTMLCanvasElement.prototype.getContext); 0")
    app.render(first_start())
    app.until("tour.node && tour.resting")
    assert app.js("tour.node.matches('.plain') && tour.node.querySelector('.streak').getBoundingClientRect().width > 300")
    turn(app, 2)
    app.js("tour.node.querySelector('.back').click()")
    app.until("tour.at === 1 && tour.resting")
    app.close()


def windows_never_hears_of_safari(browser, html):
    app = Chrome(browser, html, state([tab(1, url="https://github.com/sessions/two-factor/webauthn")]))
    assert app.js("passkeys.hidden")
    assert app.js("commandRows('passkey').length") == 0
    app.close()


def the_kind_of_a_page_is_on_the_body(browser, html):
    """A rule like `body:has(.remote)` makes WebKit style everything again after any change."""
    web, start, other = tab(1), tab(2, url="about:blank"), tab(3, url="floe:settings")
    all_of = [web, start, other, tab(4)]
    app = Chrome(browser, html, state(all_of, active=1))
    app.js("""window.wrong=[];window.look=()=>{for(const [name,kind] of [['has-page','.remote'],['has-start','.empty']])
      if(document.body.classList.contains(name)!==document.body.matches(`:has(${kind})`))wrong.push(name)};
      new MutationObserver(look).observe(document.body,{subtree:true,childList:true,attributes:true,attributeFilter:['class']})""")
    for splits, active in (((), 2), ((), 1), ((), 3), ([[1, 2]], 1), ((), 4), ([[2, 3]], 3), ((), 2), ((), 1)):
        app.js("s=>{window.render(s);look()}", state(all_of, active=active, splits=splits))
        app.page.wait_for_timeout(60)  # the last one is still leaving
        app.js("look()")
        app.until("floeCurve.resting")
        app.js("look()")
    assert app.js("[document.body.classList.contains('has-page'),document.body.classList.contains('has-start')]") == [True, False]
    assert app.js("wrong") == []
    rules = app.js("""[...document.styleSheets].flatMap(function all(s){return [...s.cssRules].flatMap(r=>[r.selectorText,...(r.cssRules?all(r):[])])})
      .filter(s=>s&&/(body|:root|html)[^ ]*:has/.test(s))""")
    assert rules == [], rules
    app.close()


def suggestions_show_the_icon_of_their_site(browser, html):
    """In the address bar and in the command view, which is a document of its own."""
    dot = lambda color: "data:image/svg+xml;base64," + base64.b64encode(
        f"<svg xmlns='http://www.w3.org/2000/svg' width='16' height='16'><rect width='16' height='16' fill='{color}'/></svg>".encode()).decode()
    hits = [{"title": "Inbox", "value": "https://mail.test/", "search": False, "tab": 2},
            {"title": "Seen before", "value": "https://code.test/x", "search": False, "tab": None},
            {"title": "No icon", "value": "https://bare.test/", "search": False, "tab": None},
            {"title": "Bare tab", "value": "https://bare.test/tab", "search": False, "tab": 3},
            {"title": "words", "value": "words", "search": True, "tab": None}]
    tabs = [tab(1, url="about:blank"), tab(2, url="https://mail.test/"), tab(3, url="https://bare.test/tab")]
    signs = """[...document.querySelectorAll('#results .suggestion')].map(b => {
        const n = b.firstElementChild, img = n.querySelector?.('img');
        return img ? img.src : (n.matches('svg') ? n : n.querySelector('svg')).dataset.i })"""
    for floating in (False, True):
        app = Chrome(browser, html.replace("<body>", "<body class=palette>", 1) if floating else html, state(tabs))
        if floating:
            app.js("address.focus()")
        else:
            app.js("window.openBar('url')")
        app.until("document.activeElement === address")
        app.js("address.value = 'a'; address.dispatchEvent(new Event('input', {bubbles: true})); 0")
        app.js(f"window.hitIcon('m', '{dot('red')}'); window.hitIcon('c', '{dot('blue')}'); 0")
        show = "([hits, keys]) => window.receiveSuggestions(revision, hits, keys)"
        app.js(show, [hits, ["m", "c", None, None, None]])
        app.until("document.querySelectorAll('#results .suggestion').length >= 5")
        want = [dot("red"), dot("blue"), "history", "globe", "search"]
        assert app.js(signs)[:5] == want, (floating, app.js(signs))
        # The same row takes another icon, and gives it up again.
        app.js(show, [hits, ["c", None, "m", None, None]])
        want = [dot("blue"), "history", dot("red"), "globe", "search"]
        assert app.js(signs)[:5] == want, (floating, app.js(signs))
        # An older host sends no icons at all.
        app.js("hits => window.receiveSuggestions(revision, hits)", hits)
        assert app.js(signs)[:3] == ["globe", "history", "history"], app.js(signs)
        app.close()


def offer(phase, **more):
    """What the host says of an update, as `Updates::state` has it."""
    version = None if phase == "idle" else "0.2.0"
    return {"phase": phase, "version": version, "part": 0, "reason": None, "prompt": False, "later": False,
            "updated": None} | more


UPDATES = "calls.filter(c => c.update).map(c => c.update)"
GO = "document.querySelector('#update .does button')"


def told(app, next):
    app.js("u => window.receiveUpdate(u)", next)
    app.until("floeCurve.resting")


def the_update_button_is_at_the_foot_and_only_when_needed(browser, html):
    for apple in (False, True):
        for night in ("dark", "light"):
            app = Chrome(browser, html, state([tab(1), tab(2)], prefs={"appearance": night}, mac=apple), apple=apple)
            assert app.js("document.getElementById('update').hidden"), "there without an update"
            told(app, offer("available"))
            box = app.js(f"""(()=>{{const r={GO}.getBoundingClientRect(),foot=document.getElementById('foot').getBoundingClientRect(),
              s=getComputedStyle({GO});return {{x:r.x,right:r.right,low:innerHeight-r.bottom,h:r.height,gap:r.y-foot.bottom,
              round:s.borderRadius,paper:s.backgroundColor,line:s.boxShadow}}}})()""")
            assert (box["x"], box["right"], box["low"], box["gap"]) == (8, 248, 8, 8), box
            assert box["h"] >= 40 and box["round"] == "12px", box
            assert "4, 15, 34" in box["paper"] and "230, 197, 192" in box["line"], box
            assert app.js(f"{GO}.innerText.replace(/\\s+/g, ' ').trim()") == "Update floe v0.2.0"
            assert app.js(f"{GO}.getAttribute('aria-label')") == "Update floe, floe 0.2.0"
            told(app, offer("idle"))
            app.until("document.getElementById('update').hidden")
            app.close()


def the_update_button_says_how_far_it_is(browser, html):
    app = Chrome(browser, html, state([tab(1), tab(2)], prefs={"appearance": "dark"}, update=offer("available")))
    heard = "document.getElementById('update-voice').textContent"
    says = f"{GO}.innerText.replace(/\\s+/g, ' ').trim()"
    assert app.js(heard) == "floe 0.2.0 is available."
    app.page.locator("#update .does button").click()
    assert app.js(UPDATES) == ["press"]
    # Only a new state is read out. The number on the button is not.
    app.js("window.said = []; new MutationObserver(() => said.push(document.getElementById('update-voice').textContent)).observe(document.getElementById('update-voice'), {childList: true}); 0")
    wet = """(() => { const n = document.querySelector('#update canvas'), w = n.width, d = n.getContext('2d').getImageData(0, 0, w, 40).data;
      let last = -1; for (let i = 3; i < d.length; i += 4) if (d[i]) last = Math.max(last, (i >> 2) % w); return last / w; })()"""
    before = -1
    for part in (0, .1, .42, .9):
        told(app, offer("downloading", part=part))
        app.until(f"{says} === 'Downloading {int(part * 100)}%'")  # the words have changed over
        much = app.js(wet)
        assert before < much and abs(much - part) < .12, (part, much)
        before = much
    assert app.js("said") == ["Downloading floe 0.2.0."], app.js("said")
    assert app.js(f"{GO}.getAttribute('aria-disabled')") == "true"
    told(app, offer("checking", part=1))
    assert app.js(f"{GO}.dataset.phase") == "checking"
    told(app, offer("ready", part=1))
    app.until(f"{says} === 'Restart to update v0.2.0'")
    app.until("document.querySelector('#update').getAnimations({subtree: true}).length === 0")
    assert app.js(heard) == "The update is ready. Restart to update."
    assert app.js("getComputedStyle(document.querySelector('#update .pale')).backgroundColor") == "rgb(217, 233, 232)"
    assert app.js("getComputedStyle(document.querySelector('#update .pale')).opacity") == "1"
    assert app.js("getComputedStyle(document.querySelector('#update .face b')).color") == "rgb(4, 15, 34)"
    told(app, offer("ready", part=1, later=True))
    app.until(f"{says} === 'Installs on next launch v0.2.0'")
    app.close()


def a_failed_update_says_why_and_that_tabs_are_safe(browser, html):
    app = Chrome(browser, html, state([tab(1), tab(2)], prefs={"appearance": "dark"}, update=offer("available")))
    foot = "document.getElementById('foot').getBoundingClientRect().bottom"
    reasons = ["offline", "nothing", "elsewhere", "unsigned", "malformed", "older", "mismatch", "publisher",
               "notarization", "place", "storage", "install"]
    seen = set()
    for reason in reasons:
        told(app, offer("failed", reason=reason))
        got = app.js(f"""(()=>{{const b={GO}.getBoundingClientRect(),w=document.querySelector('#update .why').getBoundingClientRect(),
          t=document.querySelector('#update .face b').getBoundingClientRect();
          return {{low:innerHeight-b.bottom,h:b.height,inside:w.bottom<=b.bottom-6&&w.right<=b.right,under:w.y-t.bottom,gap:b.y-{foot},
          why:document.querySelector('#update .why').textContent,name:{GO}.getAttribute('aria-label')}}}})()""")
        assert got["low"] == 8 and got["gap"] == 8 and got["inside"] and 0 <= got["under"] < 6, (reason, got)
        assert 56 <= got["h"] <= 80, (reason, got)
        assert got["why"].endswith(" Your tabs are safe.") and got["why"] in got["name"], got
        seen.add(got["why"])
    assert len(seen) == len(reasons), "two reasons in the same words"
    told(app, offer("failed", reason="offline"))
    app.page.locator("#update .does button").click()
    # A copy that cannot replace itself leads to the release instead.
    told(app, offer("failed", reason="place"))
    app.page.locator("#update .does button").click()
    assert app.js(UPDATES) == ["press", "notes"]
    told(app, offer("available"))
    assert app.js(f"{GO}.getBoundingClientRect().height") == 44
    app.close()


def the_update_prompt_is_docked_and_comes_once(browser, html):
    app = Chrome(browser, html, state([tab(1), tab(2)]))
    told(app, offer("available", prompt=True))
    app.until(UPDATES + ".length")
    assert app.js(UPDATES) == ["shown"]
    box = app.js(f"""(()=>{{const c=document.querySelector('.update-card').getBoundingClientRect(),b={GO}.getBoundingClientRect(),
      p=document.querySelector('.pane').getBoundingClientRect();return {{gap:b.y-c.bottom,right:c.right,page:p.x}}}})()""")
    assert box["gap"] == 8 and box["right"] <= box["page"], ("it lies over the page", box)
    assert "floe 0.2.0 is ready" in app.page.locator(".update-card").inner_text()
    # The words sit in the middle, and the row ends where the card does. Apple's letters are the widest.
    row = app.js("""(()=>{const c=document.querySelector('.update-card'),y=c.querySelector('.yes'),w=document.createRange();w.selectNodeContents(y);
      const t=w.getBoundingClientRect(),b=y.getBoundingClientRect(),n=c.querySelector('.news').getBoundingClientRect();
      return [t.left-b.left,b.right-t.right,c.getBoundingClientRect().right-n.right]})()""")
    assert abs(row[0] - row[1]) < 1 and row[2] >= 13, row
    assert app.js("document.activeElement === document.body || !document.activeElement.closest('.update-card')"), "took the keyboard"
    told(app, offer("available", prompt=True))
    assert app.js(UPDATES) == ["shown"], "said twice"
    app.page.locator(".update-card .news").click()
    app.page.locator(".update-card .yes").click()
    app.page.locator(".update-card .no").click()
    assert app.js(UPDATES) == ["shown", "notes", "press", "later"]
    told(app, offer("available"))
    app.until("!document.querySelector('.update-card')")
    assert app.js(f"{GO}.getBoundingClientRect().height") == 44, "the button went as well"
    # A version is words, whatever it says.
    told(app, offer("available", prompt=True, version="<img src=x onerror=alert(1)>"))
    assert app.js("!document.querySelector('.update-card img') && !document.querySelector('#update img')")
    app.close()


def the_update_prompt_waits_for_a_place_of_its_own(browser, html):
    card = "document.querySelector('#update-corner .update-card')"
    for prefs in ({"sidebar_mode": "overlay"}, {"tab_position": "top"}):
        pages = [tab(1), tab(2, url="about:blank")]
        app = Chrome(browser, html, state(pages, prefs=prefs, update=offer("available", prompt=True)))
        app.page.wait_for_timeout(100)
        assert app.js(UPDATES) == [], "counted as shown behind a page"
        app.render(state(pages, prefs=prefs, active=2, update=offer("available", prompt=True)))
        app.until(f"{card} && calls.some(c => c.update === 'shown')")
        box = app.js(f"(()=>{{const r={card}.getBoundingClientRect();return [r.x, innerHeight - r.bottom]}})()")
        assert box == [16, 16], box
        if "tab_position" in prefs:
            row = app.js(f"(()=>{{const r={GO}.getBoundingClientRect();return [r.y, r.bottom, r.right, r.width]}})()")
            assert row[0] >= 0 and row[1] <= 44 and row[2] <= 1100 - 98 and row[3] > 80, row
        else:
            app.js("peekSidebar()")
            app.until("floeCurve.resting && document.querySelector('#update .said .update-card')")
        app.close()


def the_note_after_an_update_is_small_and_goes(browser, html):
    app = Chrome(browser, html, state([tab(1)], update=offer("idle", updated="0.2.0")))
    app.until("document.querySelector('.update-card.note')")
    assert app.js("document.querySelector('.note p').textContent.replace(/\\s+/g, ' ').trim()") == "Updated to v0.2.0 · What’s new"
    assert app.js("document.querySelector('.note').getBoundingClientRect().height") <= 44
    app.page.locator(".note .news").click()
    app.page.locator(".note .no").click()
    assert app.js(UPDATES) == ["notes", "later"]
    told(app, offer("idle"))
    app.until("document.getElementById('update').hidden")
    app.close()


def the_update_menu_offers_the_next_launch(browser, html):
    app = Chrome(browser, html, state([tab(1), tab(2)], update=offer("available")))
    items = "[...document.querySelectorAll('.pick [role=menuitem]')].map(n => n.textContent)"
    go = app.page.locator("#update .does button")
    go.click(button="right")
    app.until("menus.on && floeCurve.resting")
    assert app.js(items) == ["Update now", "Install on next launch", "What’s new"], app.js(items)
    app.page.locator(".pick [role=menuitem]").nth(1).click()
    assert app.js(UPDATES) == ["nextLaunch"]
    for next, want in [
        (offer("downloading", part=.3), ["Install on next launch", "What’s new"]),
        (offer("ready"), ["Restart to update", "Install on next launch", "What’s new"]),
        (offer("ready", later=True), ["Restart to update", "What’s new"]),
        (offer("failed", reason="offline"), ["Retry update", "Install on next launch", "What’s new"]),
    ]:
        told(app, next)
        assert app.js("update.picks().map(x => x.say)") == want, next
    told(app, offer("idle"))
    assert app.js("update.commands()") == [["Check for updates", {"update": "menu"}]]
    app.close()


def an_update_is_calm_for_who_asked_for_that(browser, html):
    app = Chrome(browser, html, state([tab(1)]))
    app.page.emulate_media(reduced_motion="reduce")
    app.js("u => window.receiveUpdate(u)", offer("available", prompt=True))
    # It is in its place at once, and only its light comes up.
    assert app.js(f"[{GO}.style.transform, {GO}.getBoundingClientRect().height]") == ["", 44]
    assert app.js("""document.querySelector('#update').getAnimations({subtree: true}).filter(a => !(a instanceof CSSTransition))
      .every(a => a.effect.getTiming().duration <= 160 && a.effect.getKeyframes().every(k => !('transform' in k)))""")
    app.close()


TESTS = [the_update_button_is_at_the_foot_and_only_when_needed, the_update_button_says_how_far_it_is, a_failed_update_says_why_and_that_tabs_are_safe, the_update_prompt_is_docked_and_comes_once,
         the_update_prompt_waits_for_a_place_of_its_own, the_note_after_an_update_is_small_and_goes, the_update_menu_offers_the_next_launch, an_update_is_calm_for_who_asked_for_that,
         the_kind_of_a_page_is_on_the_body, suggestions_show_the_icon_of_their_site, saved_rows_drag_close_remove_and_undo, deleting_a_folder_keeps_its_rows_and_offers_undo, the_key_is_quiet_and_only_asks_the_host, the_key_belongs_to_its_tab,
         windows_never_hears_of_safari, the_frame_of_the_tour_never_moves, the_tour_is_left_with_what_was_picked, the_tour_gets_over_a_change_of_mind, a_long_list_of_browsers_fits_in_a_low_window, the_tour_keeps_the_keyboard,
         an_address_can_be_typed_from_the_first_moment, a_site_without_https_is_called_that, what_is_said_of_a_page_stays_until_it_is_gone,
         safari_comes_over_with_one_button, the_one_screen_that_explains_the_switch, floe_goes_on_after_it_was_opened_again, settings_import_again, the_stroke_is_painted_and_follows_the_answers, the_tour_is_calm_and_does_without_a_painting, notice_stays_long_enough_to_read, browsing_data_of_personal_can_be_cleared,
         a_dragged_tab_lands_where_it_always_did, of_two_places_in_one_spot_the_first_is_taken,
         dragging_keeps_up_with_the_pointer, every_row_of_a_long_menu_can_be_read,
         the_view_is_still_there_for_the_next_new_tab, the_view_is_painted_between_frames,
         the_view_is_painted_once_after_a_resize, folding_only_moves_what_can_be_seen,
         a_page_says_how_it_follows_the_window, settings_come_in_without_measuring_or_fonts,
         widgets_are_only_there_with_their_feature,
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
