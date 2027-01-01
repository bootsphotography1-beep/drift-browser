"""The save and update prompt of the vault. See chrome_ui.py for how to run it.
Every name and secret here is made up."""
import base64
import sys
import traceback
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from playwright.sync_api import sync_playwright

from chrome_ui import Chrome, document, state, tab

PROMPT = dict(kind="prompt", token="t1", site="https://accounts.example.test", mode="login",
              user="mika@example.test", lookalike=False, phase="ask", replaces=None, peek=False,
              tip=310, error=None)
SENT = "calls.filter(c => c.vault && !c.vault.height).map(c => c.vault)"


def prompt(browser, html, prefs=None, reduced=False, **more):
    app = Chrome.__new__(Chrome)
    app.page = browser.new_page(viewport={"width": 344, "height": 460},
                                reduced_motion="reduce" if reduced else "no-preference")
    app.page.set_default_timeout(5000)
    app.errors = []
    app.page.on("pageerror", lambda e: app.errors.append(str(e)))
    app.js = app.page.evaluate
    app.js("window.calls=[];window.ipc={postMessage:s=>calls.push(JSON.parse(s.slice(7)))};0")
    app.page.set_content(html.replace("<body>", "<body class=palette>", 1))
    app.js("s => window.render(s)", state([tab(1)], vault=PROMPT | more, prefs=prefs or {}))
    app.until("document.querySelector('.vault-prompt')?.offsetHeight > 0 && floeCurve.resting && floeMotion.resting")
    calm(app)
    return app


def calm(app):
    """A press only counts once what it is on has been there for half a second."""
    app.page.wait_for_timeout(520)


def still(app, on=True):
    """The clock stands, so that a slow computer makes no early press a late one."""
    app.js("on => { on ? (n => performance.now = () => n)(performance.now()) : delete performance.now }", on)


def move(app, token="t1", **changes):
    app.js("([t, c]) => window.vaultUpdate(t, c)", [token, changes])
    app.until("floeCurve.resting && floeMotion.resting")
    if changes.get("phase") in ("ready", "checking", "failed"):
        calm(app)


def button(app, name):
    return app.page.get_by_role("button", name=name, exact=True)


def text(app):
    return app.page.locator(".vault-prompt").inner_text()


def one_press_checks_and_a_second_one_saves(browser, html):
    app = prompt(browser, html)
    assert "Save password?" in text(app) and "accounts.example.test" in text(app), text(app)
    assert "mika@example.test" in text(app)
    button(app, "Continue").click()
    assert app.js(SENT) == [{"review": "t1"}]
    move(app, phase="checking")
    assert button(app, "Continue").count() == 0, "nothing to press twice"
    assert "Waiting for" in app.page.get_by_role("status").inner_text()
    button(app, "Cancel").click()
    move(app, phase="ready", mode="save")
    button(app, "Save password").click()
    assert app.js(SENT)[1:] == [{"cancel": "t1"}, {"accept": "t1"}]
    move(app, phase="saved")
    assert "Password saved" in text(app)
    app.until("calls.at(-1) === 'dismiss'")
    app.close()


def an_update_names_the_login_that_it_replaces(browser, html):
    app = prompt(browser, html)
    old = app.page.locator(".vault-prompt .tuck")
    assert old.bounding_box()["height"] == 0
    move(app, phase="ready", mode="update", replaces="old@example.test")
    assert "Update password?" in text(app) and "old@example.test" in text(app)
    assert old.bounding_box()["height"] > 20
    button(app, "Update password").click()
    assert app.js(SENT) == [{"accept": "t1"}]
    app.close()


def it_can_be_put_off_or_turned_off(browser, html):
    for name, says in (("Not now", "later"), ("Never for this site", "never")):
        app = prompt(browser, html)
        button(app, name).click()
        app.until("calls.some(c => c.vault && (c.vault.later || c.vault.never))")
        assert app.js(SENT) == [{says: "t1"}]
        app.close()


def a_failure_says_why_and_ends_there(browser, html):
    app = prompt(browser, html)
    button(app, "Continue").focus()
    move(app, phase="failed", error="denied")
    assert "Nothing changed" in text(app) and "next time you sign in" in text(app)
    # The host has nothing left to check, so no button pretends that it has.
    assert button(app, "Continue").count() == button(app, "Never for this site").count() == 0
    assert app.js("document.activeElement.textContent") == "Close"
    button(app, "Close").click()
    app.until("calls.some(c => c.vault?.later)")
    assert app.js(SENT) == [{"later": "t1"}]
    app.close()


def a_name_that_only_the_check_knows_is_shown(browser, html):
    app = prompt(browser, html, user="")
    assert "No username" in text(app)
    move(app, phase="ready", mode="update", user="mika@example.test", replaces="mika@example.test")
    assert "No username" not in text(app) and text(app).count("mika@example.test") == 1
    assert "Saved password" in text(app), "the name is not said twice"
    app.close()


def a_password_is_only_shown_for_a_moment(browser, html):
    app = prompt(browser, html)
    assert button(app, "Show password").count() == 0, "only where the host can show it"
    app.js("window.vaultPeek('t1', 'made-up-secret')")
    assert "made-up-secret" not in app.js("document.documentElement.outerHTML")
    app.close()
    app = prompt(browser, html, peek=True)
    button(app, "Show password").click()
    assert app.js(SENT) == [{"peek": "t1"}]
    app.js("window.vaultPeek('other', 'made-up-secret')")
    assert "made-up-secret" not in text(app)
    app.js("window.vaultPeek('t1', 'made-up-secret')")
    assert "made-up-secret" in text(app)
    app.js("dispatchEvent(new Event('blur'))")
    assert "made-up-secret" not in app.js("document.documentElement.outerHTML")
    app.js("window.vaultPeek('t1', 'made-up-secret')")
    move(app, phase="checking")
    assert "made-up-secret" not in app.js("document.documentElement.outerHTML")
    app.close()


def names_are_only_ever_words(browser, html):
    evil = "<img src=x onerror=window.pwned=1>"
    app = prompt(browser, html, user=evil)
    move(app, phase="ready", mode="update", replaces=evil)
    assert evil in text(app)
    assert app.js("!window.pwned && !document.querySelector('.vault-prompt img')")
    app.close()


def a_page_cannot_press_for_somebody(browser, html):
    app = prompt(browser, html, peek=True)
    app.js("document.querySelectorAll('.vault-prompt button').forEach(b => b.click())")
    assert app.js(SENT) == []
    app.js("window.vaultUpdate('stale', {phase: 'saved'})")
    assert "Save password?" in text(app), "an old token changes nothing"
    app.close()


def a_press_meant_for_the_page_is_not_taken(browser, html):
    app = prompt(browser, html)
    still(app)
    app.js("window.render({...state, vault: {...state.vault, token: 't2'}})")
    at = button(app, "Never for this site").bounding_box()
    x, y = at["x"] + 20, at["y"] + 10
    app.page.mouse.click(x, y)
    assert app.js(SENT) == [], "too early"
    app.page.mouse.move(x, y)
    app.page.mouse.down()
    still(app, False)
    calm(app)
    app.page.mouse.up()
    assert app.js(SENT) == [], "it began too early"
    app.page.mouse.click(x, y)
    app.until("calls.some(c => c.vault?.never)")
    app.close()


def a_long_address_is_never_cut(browser, html):
    site = "https://" + "accounts-" * 9 + "x.sign-in.example.test"
    app = prompt(browser, html, site=site)
    shown = app.js("""(() => { const n = document.querySelector('.vault-prompt .where'), r = document.createRange();
        r.selectNodeContents(n); const w = r.getBoundingClientRect(), s = document.querySelector('.vault-prompt .slab-dark').getBoundingClientRect();
        return [n.textContent, w.left >= s.left && w.right <= s.right && w.bottom <= s.bottom] })()""")
    assert shown == [site[8:], True], shown
    app.close()


# Two pictures of what is behind the prompt, as the host sends them: chrome, then page.
BEHIND = """([token, paint]) => { const pic = (w, h) => { const n = document.createElement('canvas'); n.width = w; n.height = h;
    const g = n.getContext('2d'); for (let x = 0, i = 0; x < w; x += 40, i++) { g.fillStyle = paint[i % paint.length]; g.fillRect(x, 0, 40, h) }
    return n.toDataURL('image/jpeg', .95).split(',')[1] };
  window.vaultBehind(token, 0, 2, [-8, -40, 1200, 800], pic(1200, 800));
  window.vaultBehind(token, 1, 2, [120, -40, 1080, 800], pic(1080, 800)); }"""
FROSTED = "getComputedStyle(document.querySelector('.vault-prompt .behind')).opacity === '1'"


def frost(app, *paint, token="t1"):
    app.js(BEHIND, [token, paint])
    app.until(FROSTED)


def it_can_be_read_over_any_page(browser, html):
    """Takes the words away, and measures the brightest pixel that each one stood on."""
    words = """(() => { const paint = c => { const g = document.createElement('canvas').getContext('2d'); g.fillStyle = c; g.fillRect(0, 0, 1, 1); return [...g.getImageData(0, 0, 1, 1).data].slice(0, 3) };
      const all = [...document.querySelectorAll('.vault-prompt :is(h2, bdi, .status, .bullets, .plain, .field > span)')].filter(n => n.offsetHeight && n.textContent);
      const out = all.map(n => [n.textContent, paint(getComputedStyle(n).color), (r => (r.selectNodeContents(n), r = r.getBoundingClientRect(), [r.x, r.y, r.width, r.height]))(document.createRange())]);
      document.querySelector('.vault-prompt .body').style.visibility = 'hidden'; return out })()"""
    measure = """([words, shot]) => new Promise(done => { const img = new Image(); img.onload = () => {
        const n = document.createElement('canvas'); n.width = img.width; n.height = img.height;
        const g = n.getContext('2d'), k = img.width / innerWidth; g.drawImage(img, 0, 0); const d = g.getImageData(0, 0, n.width, n.height).data;
        const lum = c => { const v = [...c].slice(0, 3).map(n => (n /= 255, n <= .04045 ? n / 12.92 : ((n + .055) / 1.055) ** 2.4)); return .2126 * v[0] + .7152 * v[1] + .0722 * v[2] };
        done(words.map(([text, color, at]) => { let most = 0; const [x, y, w, h] = at.map(v => Math.round(v * k));
          for (let j = y; j < y + h; j += 2) for (let i = x; i < x + w; i += 2) { const o = 4 * (j * n.width + i); most = Math.max(most, lum([d[o], d[o + 1], d[o + 2]])) }
          return [(lum(color) + .05) / (most + .05), text, +most.toFixed(3)] }).sort((a, b) => a[0] - b[0])[0]) };
      img.src = 'data:image/png;base64,' + shot })"""
    worst = []
    for theme in ("gunjo", "asagi", "rokusho", "bengara", "shikon", "sumi"):
        app = prompt(browser, html, prefs={"theme": theme, "appearance": "light", "glass": True, "clarity": 0})
        # White is the brightest there is. The others are for what a blur makes of them.
        for paint in [["#fff"]] + [["#000"], ["#fff", "#000"], ["#ff0", "#0ff", "#f0f"]] * (theme == "gunjo"):
            for changes in ({"phase": "ready", "mode": "update", "replaces": "old@example.test"}, {"phase": "failed", "error": "denied"}):
                app.js("c => window.vaultUpdate('t1', c)", changes)
                app.until("floeMotion.resting")
                frost(app, *paint)
                app.page.wait_for_timeout(60)
                there = app.js(words)
                shot = base64.b64encode(app.page.screenshot()).decode()
                worst.append((app.js(measure, [there, shot]), theme, paint))
                app.js("document.querySelector('.vault-prompt .body').style.visibility = ''")
        app.close()
    low = min(worst)
    assert low[0][0] >= 4.5, low


def the_page_shows_through_the_glass(browser, html):
    middle = "getComputedStyle(document.querySelector('.vault-prompt .slab-dark')).backgroundColor"
    app = prompt(browser, html, prefs={"glass": True})
    assert not app.js(FROSTED) and not app.js(middle).endswith(", 0)"), "solid until there is something to show"
    app.js(BEHIND, ["other", ["#fff"]])
    app.js("window.vaultBehind('t1', 0, 2, [0, 0, 9, 9], 'AAAA')")
    app.page.wait_for_timeout(300)
    assert not app.js(FROSTED), "of another prompt, or not all of it"
    spots = []
    for paint in ("#fff", "#000"):
        frost(app, paint)
        app.page.wait_for_timeout(60)
        spots.append(app.js("""() => { const n = document.querySelector('.vault-prompt .behind canvas'); return n.getContext('2d').getImageData(50, 50, 1, 1).data[0] }"""))
    assert spots[0] > 240 and spots[1] < 15, spots
    app.js("window.vaultPeek('t1', 'x')")
    app.close()
    app = prompt(browser, html, prefs={"glass": False})
    app.js(BEHIND, ["t1", ["#fff"]])
    app.page.wait_for_timeout(300)
    assert not app.js(FROSTED), "solid for whoever turned the glass off"
    app.close()


def it_has_no_color_and_its_light_is_made_of_dots(browser, html):
    """Gray whatever the ink is, over a gray page. Only a warning is allowed to be red."""
    hue = """shot => new Promise(done => { const img = new Image(); img.onload = () => { const n = document.createElement('canvas'); n.width = img.width; n.height = img.height;
        const g = n.getContext('2d'); g.drawImage(img, 0, 0); const d = g.getImageData(0, 0, n.width, n.height).data; let most = 0;
        for (let i = 0; i < d.length; i += 4) most = Math.max(most, Math.max(d[i], d[i + 1], d[i + 2]) - Math.min(d[i], d[i + 1], d[i + 2])); done(most) };
      img.src = 'data:image/png;base64,' + shot })"""
    for theme in ("gunjo", "bengara", "shikon"):
        app = prompt(browser, html, prefs={"theme": theme, "appearance": "light", "glass": True})
        move(app, phase="ready", mode="update", replaces="old@example.test")
        frost(app, "#fff", "#888")
        app.page.wait_for_timeout(60)
        box = app.js("(r => [r.x, r.y, r.width, r.height])(document.querySelector('.vault-prompt .slab-dark').getBoundingClientRect())")
        # Inside the round corners, which the page is seen past.
        clip = {"x": box[0] + 6, "y": box[1] + 6, "width": box[2] - 12, "height": box[3] - 12}
        most = app.js(hue, base64.b64encode(app.page.screenshot(clip=clip)).decode())
        assert most <= 6, (theme, most)
        # Every dot is as bright as the next. Only how many there are changes.
        tones = app.js("""[...document.querySelectorAll('.vault-prompt canvas.dots')].map(n => { const d = n.getContext('2d').getImageData(0, 0, n.width, n.height).data, a = new Set();
          for (let i = 3; i < d.length; i += 4) a.add(d[i]); return a.size })""")
        assert tones == [2, 2, 2], tones
        app.close()


def the_glass_is_sprung_and_the_words_are_not(browser, html):
    app = prompt(browser, html)
    for token, least, most in (("bloom", .01, .06), ("stretch", .005, .04), ("snap", -1, .0001), ("press", -1, .0001)):
        over = app.js("t => Math.max(...floeMotion.sample(t)) - 1", token)
        assert least < over < most, (token, over)
    # Every frame of an opening and of a row that opens under the words.
    app.js("""window.frames_ = []; const at = () => { const b = document.querySelector('.vault-prompt .body'), g = document.querySelector('.vault-prompt .slab-dark');
      if (b) { const y = n => new DOMMatrix(getComputedStyle(n).transform); frames_.push([y(g).a, y(b).f, y(b).a, y(b.querySelector('.go')).f, document.querySelector('.vault-prompt .slab').offsetHeight, getComputedStyle(document.querySelector('.vault-prompt .clip')).clipPath, getComputedStyle(b.querySelector('.fields')).clipPath]) } requestAnimationFrame(at) }; requestAnimationFrame(at); 0""")
    app.js("window.render({...state, vault: {...state.vault, token: 't2'}})")
    app.page.wait_for_timeout(700)
    opening = app.js("frames_.splice(0)")
    glass = [f[0] for f in opening if f[1]]
    assert min(glass) < .97, "the glass grows"
    assert all(f[5] != "none" for f in opening if f[0] < .9999), "no word is seen outside of it"
    assert all(-4.01 <= f[1] <= 0 and f[2] == 1 for f in opening), "the words come down once, at their own size"
    move(app, token="t2", phase="ready", mode="update", replaces="old@example.test")
    frames = app.js("frames_.splice(0)")
    assert all(f[6] != "none" for f in frames if f[3] < -.01), "nothing stands on the row that opens"
    falling = [f[3] for f in frames]
    assert min(falling) < -5 and max(falling) <= 0 and falling[-1] == 0, falling
    low = falling.index(min(falling))
    assert all(b >= a - .01 for a, b in zip(falling[low:], falling[low + 1:])), "down, and never back"
    app.js("vaultFloat.leave().then(() => window.left_ = true); 0")
    app.until("window.left_")
    assert app.js("getComputedStyle(document.querySelector('.vault-prompt .slab-dark')).opacity") == "0"
    app.close()


def the_host_hears_how_tall_it_is(browser, html):
    app = prompt(browser, html)
    tall = "calls.filter(c => c.vault?.height).map(c => c.vault.height).at(-1)"
    first = app.js(tall)
    move(app, phase="ready", mode="update", replaces="old@example.test")
    assert first[0] == "t1" and app.js(tall)[1] > first[1]
    move(app, phase="saved")
    app.until(tall + "[1] < " + str(first[1]))
    assert app.js(tall)[1] == app.js("Math.ceil(document.querySelector('.vault-prompt .slab-dark').offsetHeight) + 32")
    app.close()


def calm_without_motion(browser, html):
    app = prompt(browser, html, reduced=True)
    app.js("window.render({...state, vault: {...state.vault, token: 't2'}})")
    at = app.js("['.slab-dark', '.body'].map(s => getComputedStyle(document.querySelector('.vault-prompt ' + s)).transform)")
    assert at == ["none", "none"], "it is there at once, and only fades"
    moved = app.js("document.getAnimations().flatMap(a => a.effect.getKeyframes()).some(k => k.transform || k.clipPath)")
    assert not moved
    move(app, token="t2", phase="checking")
    assert "Waiting for" in text(app)
    app.close()


def the_key_in_the_address_field_leads_to_it(browser, html):
    for prefs in ({"tab_position": "side"}, {"tab_position": "top"}):
        app = Chrome(browser, html, state([tab(1, url="https://accounts.example.test/")], prefs=prefs))
        key = app.page.locator("#vault-key")
        assert not key.is_visible()
        app.js("calls.length = 0; window.vaultKey('t1')")
        field, at = app.page.locator("#field").bounding_box(), key.bounding_box()
        [[token, [x, y, w, h, middle]]] = app.js("calls.filter(c => c.vault?.spot).map(c => c.vault.spot)")
        assert token == "t1" and at["width"] > 0
        assert max(abs(a - b) for a, b in zip([x, y, w, h], [field[k] for k in ("x", "y", "width", "height")])) < 1
        assert x < middle < x + w
        app.js("document.getElementById('vault-key').click()")
        assert not app.js("calls.filter(c => c.vault?.focus)"), "a script is nobody"
        key.click()
        assert app.js("calls.filter(c => c.vault?.focus).map(c => c.vault)") == [{"focus": "t1"}]
        app.js("window.vaultKey(null)")
        app.page.wait_for_function("document.getElementById('vault-key').hidden")
        app.close()


def the_keyboard_comes_in_when_asked(browser, html):
    app = prompt(browser, html)
    assert app.js("document.activeElement === document.body"), "it never takes the keyboard by itself"
    app.js("window.vaultFocus()")
    assert app.js("document.activeElement.textContent") == "Continue"
    app.page.keyboard.press("Enter")
    assert app.js(SENT) == [{"review": "t1"}]
    app.close()


TESTS = [one_press_checks_and_a_second_one_saves, an_update_names_the_login_that_it_replaces,
         it_can_be_put_off_or_turned_off, a_failure_says_why_and_ends_there,
         a_name_that_only_the_check_knows_is_shown,
         a_password_is_only_shown_for_a_moment, names_are_only_ever_words, a_page_cannot_press_for_somebody,
         a_press_meant_for_the_page_is_not_taken,
         a_long_address_is_never_cut, it_can_be_read_over_any_page,
         the_page_shows_through_the_glass, it_has_no_color_and_its_light_is_made_of_dots, the_glass_is_sprung_and_the_words_are_not,
         the_host_hears_how_tall_it_is, calm_without_motion, the_key_in_the_address_field_leads_to_it,
         the_keyboard_comes_in_when_asked]


def run(job):
    """Every test has a browser of its own, so that they can run side by side."""
    engine, test = job
    with sync_playwright() as engines:
        options = {"channel": "msedge"} if engine == "chromium" and sys.platform == "win32" else {}
        browser = getattr(engines, engine).launch(**options)
        try:
            test(browser, document())
            print("PASS", engine, test.__name__)
            return 0
        except Exception:
            print("FAIL", engine, test.__name__, traceback.format_exc()[-900:])
            return 1
        finally:
            browser.close()


if __name__ == "__main__":
    jobs = [(e, t) for e in ("chromium", "webkit") for t in TESTS
            if len(sys.argv) == 1 or any(a in t.__name__ for a in sys.argv[1:])]
    with ThreadPoolExecutor(10) as pool:
        sys.exit(min(1, sum(pool.map(run, jobs))))
