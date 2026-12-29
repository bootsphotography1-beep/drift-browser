"""The trusted chrome in real engines, without the app and without a profile.

After cargo build or cargo check, and once
uv run --with playwright playwright install webkit, run
uv run --with playwright python tests/chrome_ui.py [name ...]
"""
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

    def until(self, check):
        # Playwright would compile this in the page, which its policy forbids.
        for _ in range(250):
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


TESTS = [notice_stays_long_enough_to_read, browsing_data_of_personal_can_be_cleared,
         a_dragged_tab_lands_where_it_always_did, of_two_places_in_one_spot_the_first_is_taken,
         dragging_keeps_up_with_the_pointer]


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
