"""The glass of all four surfaces of the vault, over light, dark and busy pages.
See chrome_ui.py for how to run it. "webkit unlock" runs what has both in its name, and
one process for each engine and surface is a lot faster than one for all. Every name and secret here is made up.

With VAULT_SHOTS=<folder> it also keeps a picture of each surface over each page."""
import base64
import os
import sys
import traceback
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from playwright.sync_api import sync_playwright

from chrome_ui import TILES, Chrome, document, state, tab
from vault_menu_ui import CARDS, LOGINS, MENU
from vault_prompt_ui import PROMPT
from vault_screen_ui import ROWS

PAGES = {"white": ["#fff"], "black": ["#000"], "stripes": ["#fff", "#000"], "colors": ["#ff0", "#0ff", "#f0f"]}
INKS = ("gunjo", "asagi", "rokusho", "bengara", "shikon", "sumi")
# The least that each kind of text has to reach, over the worst pixel that it stands on.
LEAST = {"primary": 4.5, "secondary": 4.5, "button": 7, "warning": 4.5}
READY = dict(phase="ready", mode="update", replaces="old@example.test")
MANY = dict(phase="open", rows=LOGINS[:3])
# Every surface, in the states that differ in what stands on the glass.
SURFACES = {
    "save": [PROMPT | READY, PROMPT | dict(phase="failed", error="denied"), PROMPT | dict(lookalike=True)],
    "autofill": [MENU | MANY, MENU | MANY | dict(up=True), MENU, MENU | dict(phase="checking"), MENU | dict(phase="failed", error="denied"),
                 MENU | MANY | dict(lookalike=True), MENU | dict(phase="open", rows=CARDS) | {"for": "card"}],
    "unlock": ["locked", "checking", "failed"],
    "screen": ["login", "card", "add", "failed", "empty"],
}
PIC = """(paint) => { const n = document.createElement('canvas'); n.width = 1200; n.height = 1200;
  const g = n.getContext('2d'); for (let x = 0, i = 0; x < 1200; x += 40, i++) { g.fillStyle = paint[i % paint.length]; g.fillRect(x, 0, 40, 1200) } return n }"""


def show(browser, html, surface, kind, paint, theme="gunjo", clarity=50, glass=True, media=None, scale=1, prefs=None):
    """One surface at rest, over a page of stripes in the colors of `paint`."""
    prefs = {"glass": glass, "clarity": clarity, "theme": theme, "appearance": "light"} | (prefs or {})
    page = browser.new_page(viewport={"width": 1360, "height": 760}, device_scale_factor=scale, reduced_motion="reduce")
    page.set_default_timeout(20000)
    app = Chrome.__new__(Chrome)
    app.page, app.errors, app.js = page, [], page.evaluate
    page.on("pageerror", lambda e: app.errors.append(str(e)))
    if media:
        media(page)
    app.js("window.calls=[];window.ipc={postMessage:s=>calls.push(JSON.parse(s.slice(7)))}; 0")
    app.js("tiles => { window.TILES = tiles }", TILES)
    if isinstance(kind, dict):
        page.set_viewport_size({"width": 344 if kind["kind"] == "prompt" else 376, "height": 400})
        page.set_content(html.replace("<body>", "<body class=palette>", 1))
        data = kind if kind["kind"] == "prompt" else {"for": "login"} | kind
        app.js("s => window.render(s)", state([tab(1)], vault=data, prefs=prefs))
        behind(app, kind, paint)
        if glass and not media:
            app.until("getComputedStyle(document.querySelector('.vault .behind')).opacity === '1'")
        if surface == "autofill" and kind["rows"] and kind["for" if "for" in kind else "kind"] == "card":
            page.wait_for_timeout(560)
            page.get_by_role("option").first.click()
    else:
        # The evening behind Settings is a lot of drawing, and is covered here anyway.
        page.set_content(html.replace("</style>", "#scenery { display: none !important }</style>", 1))
        app.js("s => window.render(s)", state([tab(1, url="floe:settings")], prefs=prefs))
        page.get_by_role("button", name="Passwords & Cards", exact=True).click()
        behind(app, kind, paint)
        box = page.locator(".vault-screen")
        if surface == "unlock":
            app.js("phase => vaultScreen({phase, token:'s', error: phase === 'failed' ? 'denied' : null})", kind)
        else:
            app.js("rows => vaultScreen({phase:'open', token:'s', rows})", [] if kind == "empty" else ROWS)
            app.until("document.querySelector('.vault-screen').classList.contains('opened')")
            if kind in ("card", "add"):
                box.get_by_role("tab", name="Cards").click()
            if kind == "add":
                box.get_by_role("button", name="Add card", exact=True).click()
                box.get_by_role("button", name="Save", exact=True).click()
            if kind == "failed":
                app.js("vaultDone('s', 'failed', 'storage')")
        page.mouse.move(2, 2)
    app.until("floeCurve.resting && floeMotion.resting")
    at = GLASS % surface
    app.until(f"[...{at}.parentElement.children].every(n => n.hidden || getComputedStyle(n).opacity === '1') && "
              f"(n => {{ const r = n.getBoundingClientRect(); return r.width > 100 && r.height > 40 }})({at})", 15)
    app.until(f"(n => {{ for (; n; n = n.parentElement) if (getComputedStyle(n).opacity !== '1') return false; return true }})({at})", 15)
    page.wait_for_timeout(120)
    return app


def behind(app, kind, paint):
    if isinstance(kind, dict):
        # What the host sends. In a view that opens upwards it counts from the lower edge.
        y = -800 if kind.get("up") else -40
        app.js("([token, paint, y]) => { const jpeg = (" + PIC + ")(paint).toDataURL('image/jpeg', .95).split(',')[1];"
               "window.vaultBehind(token, 0, 1, [-80, y, 1200, 1200], jpeg) }", [kind["token"], paint, y])
    else:
        # The sheet of Settings lies behind these two. Something worse takes its place here.
        app.js("paint => { document.querySelector('.vault-screen').style.background = `url(${(" + PIC + ")(paint).toDataURL()})` }", paint)
    app.page.wait_for_timeout(150)


WORDS = """() => { const paint = c => { const g = document.createElement('canvas').getContext('2d'); g.fillStyle = c; g.fillRect(0, 0, 1, 1); return [...g.getImageData(0, 0, 1, 1).data].slice(0, 3) };
  const out = [], root = document.querySelector('.vault'), walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const add = (n, text, r) => { const s = getComputedStyle(n);
    if (!text.trim() || n.closest('[inert],[hidden],:disabled') || !n.checkVisibility({visibilityProperty: true, opacityProperty: true}) || r.width < 2 || r.height < 2) return;
    const view = n.closest('.vault-list,.vault-right,.vault-options')?.getBoundingClientRect();
    if (view && (r.top < view.top || r.bottom > view.bottom)) return;
    const c = paint(s.color), kind = n.closest('.primary') ? 'button' : n.closest('[data-tone=bad],.again,.danger') ? 'warning' : Math.min(...c) === 255 ? 'primary' : 'secondary';
    out.push([kind, text.trim(), c, [r.x, r.y, r.width, r.height]]) };
  for (let t; (t = walk.nextNode());) { const r = document.createRange(); r.selectNodeContents(t); for (const b of r.getClientRects()) add(t.parentElement, t.data, b) }
  for (const n of root.querySelectorAll('input')) add(n, n.value || n.placeholder || n.ariaLabel || n.id, (r => new DOMRect(r.x + 5, r.y + 5, r.width - 10, r.height - 10))(n.getBoundingClientRect()));
  const sheet = new CSSStyleSheet(); sheet.replaceSync('.vault *, .vault *::placeholder { color: transparent !important; transition: none !important; caret-color: transparent !important }');
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet]; return out }"""
MEASURE = """([words, shot]) => new Promise(done => { const img = new Image(); img.onload = () => {
  const n = document.createElement('canvas'); n.width = img.width; n.height = img.height; const g = n.getContext('2d'), k = img.width / innerWidth; g.drawImage(img, 0, 0);
  const d = g.getImageData(0, 0, n.width, n.height).data, lin = [...Array(256).keys()].map(v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4);
  const lum = (r, g, b) => .2126 * lin[r] + .7152 * lin[g] + .0722 * lin[b], least = {};
  for (const [kind, text, color, at] of words) { const mine = lum(...color), [x, y, w, h] = at.map(v => Math.round(v * k)); let worst = 99;
    for (let j = Math.max(0, y); j < Math.min(n.height, y + h); j++) for (let i = Math.max(0, x); i < Math.min(n.width, x + w); i++) { const o = 4 * (j * n.width + i), l = lum(d[o], d[o + 1], d[o + 2]);
      worst = Math.min(worst, (Math.max(mine, l) + .05) / (Math.min(mine, l) + .05)) }
    if (worst < (least[kind]?.[0] ?? 99)) least[kind] = [+worst.toFixed(2), text] }
  done(least) }; img.src = 'data:image/png;base64,' + shot })"""
HUE = """shot => new Promise(done => { const img = new Image(); img.onload = () => { const n = document.createElement('canvas'); n.width = img.width; n.height = img.height;
  const g = n.getContext('2d'); g.drawImage(img, 0, 0); const d = g.getImageData(0, 0, n.width, n.height).data; let most = 0;
  for (let i = 0; i < d.length; i += 4) most = Math.max(most, Math.max(d[i], d[i + 1], d[i + 2]) - Math.min(d[i], d[i + 1], d[i + 2])); done(most) };
  img.src = 'data:image/png;base64,' + shot })"""
GLASS = "document.querySelector({'unlock': '.vault-unlock > .slab-dark', 'screen': '.vault-book > .slab-dark'}[%r] || '.vault .slab-dark')"


def picture(app, clip=None):
    return base64.b64encode(app.page.screenshot(clip=clip)).decode()


def measure(app):
    """The worst contrast of each kind of text. The words themselves are taken away."""
    words = app.js(WORDS)
    app.page.wait_for_timeout(60)
    least = app.js(MEASURE, [words, picture(app)])
    app.js("document.adoptedStyleSheets = []; 0")
    return least


def good(least, where):
    assert least, (where, "nothing was measured")
    for kind, (ratio, text) in least.items():
        assert ratio >= LEAST[kind], (where, kind, ratio, text)


def it_can_be_read_over_any_page(browser, html, surface, i):
    shots = os.environ.get("VAULT_SHOTS") and browser.browser_type.name == "chromium"
    kind = SURFACES[surface][i]
    app = show(browser, html, surface, kind, PAGES["white"], scale=2 if shots else 1)
    for name, paint in PAGES.items():
        behind(app, kind, paint)
        if shots:
            box = app.js("(r => ({x: r.x, y: r.y, width: r.width, height: r.height}))(" + GLASS % surface + ".getBoundingClientRect())")
            app.page.screenshot(path=Path(os.environ["VAULT_SHOTS"]) / f"{surface}-{i}-{name}.png",
                                clip={"x": max(0, box["x"] - 8), "y": max(0, box["y"] - 8), "width": box["width"] + 16, "height": box["height"] + 16})
        least = measure(app)
        good(least, (surface, i, name))
        print(f"     {browser.browser_type.name:9}{surface:9}{i} {name:8}" + "".join(f"{n} {v[0]:5.2f}   " for n, v in sorted(least.items())))
    app.close()


def a_pointer_makes_nothing_harder_to_read(browser, html, surface, _):
    """Everything that can be pressed, with the pointer on it, over a white page."""
    for kind in SURFACES[surface][:1] + [k for k in SURFACES[surface] if k in ("card", "add")]:
        app = show(browser, html, surface, kind, ["#fff"])
        for button in app.page.locator(".vault :is(button, input):visible").all():
            button.scroll_into_view_if_needed()
            button.hover(force=True)
            app.page.wait_for_timeout(200)
            good(measure(app), (surface, kind if isinstance(kind, str) else "", button.inner_text() or button.get_attribute("aria-label")))
        app.close()


def no_ink_and_no_slider_makes_it_worse(browser, html, surface, _):
    """Gray in all six inks, and never clearer than it may be."""
    app = show(browser, html, surface, SURFACES[surface][0], ["#fff"])
    for theme in INKS:
        for clarity in (0, 100):
            app.js("([theme, clarity]) => { document.documentElement.dataset.theme = theme; paintClarity(clarity, document.documentElement, clarity / 100) }", [theme, clarity])
            app.page.wait_for_timeout(200)
            box = app.js("(r => [r.x, r.y, r.width, r.height])(" + GLASS % surface + ".getBoundingClientRect())")
            # Inside the round corners, which the page is seen past.
            clip = {"x": box[0] + 6, "y": box[1] + 6, "width": box[2] - 12, "height": box[3] - 12}
            good(measure(app), (surface, theme, clarity))
            most = app.js(HUE, picture(app, clip))
            assert most <= 6, (surface, theme, clarity, most)
    app.close()


def it_is_solid_for_whoever_asks(browser, html, surface, _):
    """The switch in chrome.js: less transparency, more contrast, or the glass turned off."""
    asks = {"contrast": lambda p: p.emulate_media(contrast="more")}
    if browser.browser_type.name == "chromium":
        asks["transparency"] = lambda p: p.context.new_cdp_session(p).send(
            "Emulation.setEmulatedMedia", {"features": [{"name": "prefers-reduced-transparency", "value": "reduce"}, {"name": "prefers-reduced-motion", "value": "reduce"}]})
    for name, media in asks.items() | {("settings", None)}:
        app = show(browser, html, surface, SURFACES[surface][0], ["#fff"], media=media, glass=name != "settings") if media else \
            show(browser, html, surface, SURFACES[surface][0], ["#fff"], glass=False)
        look = app.js("(n => { const s = getComputedStyle(n), b = n.querySelector('.behind'); return [s.backgroundColor, s.backgroundImage, s.backdropFilter || s.webkitBackdropFilter || 'none', getComputedStyle(b).opacity] })(" + GLASS % surface + ")")
        assert look == ["rgb(19, 19, 20)", "none", "none", "0"], (surface, name, look)
        if os.environ.get("VAULT_SHOTS") and name == "transparency":
            app.page.locator(".vault").screenshot(path=Path(os.environ["VAULT_SHOTS"]) / f"solid-{surface}.png")
        least = measure(app)
        good(least, (surface, name))
        if name != "contrast":
            print(f"     {browser.browser_type.name:9}{surface:9}solid ({name}) " + "   ".join(f"{k} {v[0]}" for k, v in sorted(least.items())))
        app.close()


def it_is_the_same_glass_everywhere(browser, html, surface, _):
    """All four are one glass: the same page has the same tone behind each of them."""
    tones = []
    for paint in (["#fff"], ["#000"]):
        app = show(browser, html, surface, SURFACES[surface][0], paint)
        x, y, w, h = app.js("(r => [r.x, r.y, r.width, r.height])(" + GLASS % surface + ".getBoundingClientRect())")
        spot = {"save": (w - 40, 40), "autofill": (w / 2, h - 32), "unlock": (30, h / 2), "screen": (w - 60, h - 60)}[surface]
        shot = picture(app, {"x": x + spot[0], "y": y + spot[1], "width": 1, "height": 1})
        tones.append(app.js("shot => new Promise(done => { const i = new Image(); i.onload = () => { const g = document.createElement('canvas').getContext('2d'); g.drawImage(i, 0, 0); done(g.getImageData(0, 0, 1, 1).data[1]) }; i.src = 'data:image/png;base64,' + shot })", shot))
        app.close()
    light, dark = tones
    print(f"     {browser.browser_type.name:9}{surface:9}white page looks {light}, black page {dark}")
    assert 91 <= light <= 99 and 3 <= dark <= 9, (surface, tones)


# Each test, and the parts that it is split into so that they can run side by side.
TESTS = {it_can_be_read_over_any_page: range(7), no_ink_and_no_slider_makes_it_worse: [""],
         a_pointer_makes_nothing_harder_to_read: [""],
         it_is_solid_for_whoever_asks: [""], it_is_the_same_glass_everywhere: [""]}


def run(job):
    """Every part has a browser of its own."""
    engine, test, surface, part, html = job
    name = f"{engine} {test.__name__} {surface} {part}".strip()
    with sync_playwright() as engines:
        options = {"channel": "msedge"} if engine == "chromium" and sys.platform == "win32" else {}
        browser = getattr(engines, engine).launch(**options)
        try:
            test(browser, html, surface, part)
            print("PASS", name)
            return 0
        except Exception:
            print("FAIL", name, traceback.format_exc()[-600:])
            return 1
        finally:
            browser.close()


if __name__ == "__main__":
    html = document()  # once: it looks through the whole build folder
    jobs = [(e, t, s, p, html) for e in ("chromium", "webkit") for t, parts in TESTS.items() for s in SURFACES for p in parts
            if t is not it_can_be_read_over_any_page or p < len(SURFACES[s])
            if len(sys.argv) == 1 or any(all(w in f"{e} {t.__name__} {s} {p}" for w in a.split()) for a in sys.argv[1:])]
    with ThreadPoolExecutor(int(os.environ.get("VAULT_JOBS", 12))) as pool:
        sys.exit(min(1, sum(pool.map(run, jobs))))
