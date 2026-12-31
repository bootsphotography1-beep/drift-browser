"""The save and update prompt of the vault, in its three looks. See chrome_ui.py
for how to run it. Every name and secret here is made up."""
import sys
import traceback
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from playwright.sync_api import sync_playwright

from chrome_ui import Chrome, document, state, tab

LOOKS = ["grown", "slip", "line"]
PROMPT = dict(kind="prompt", token="t1", site="https://accounts.example.test", mode="login",
              user="mika@example.test", lookalike=False, phase="ask", replaces=None, peek=False,
              tip=310, error=None)
SENT = "calls.filter(c => c.vault && !c.vault.height).map(c => c.vault)"


def prompt(browser, html, look="grown", prefs=None, reduced=False, **more):
    app = Chrome.__new__(Chrome)
    app.page = browser.new_page(viewport={"width": 344, "height": 460},
                                reduced_motion="reduce" if reduced else "no-preference")
    app.page.set_default_timeout(5000)
    app.errors = []
    app.page.on("pageerror", lambda e: app.errors.append(str(e)))
    app.js = app.page.evaluate
    app.js("window.calls=[];window.ipc={postMessage:s=>calls.push(JSON.parse(s.slice(7)))};0")
    app.page.set_content(html.replace("<body>", "<body class=palette>", 1))
    app.js("s => window.render(s)", state([tab(1)], vault=PROMPT | {"look": look} | more, prefs=prefs or {}))
    app.until("document.querySelector('.vault-prompt')?.offsetHeight > 0 && floeCurve.resting")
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
    app.until("floeCurve.resting")
    if changes.get("phase") in ("ready", "checking", "failed"):
        calm(app)


def button(app, name):
    return app.page.get_by_role("button", name=name, exact=True)


def text(app):
    return app.page.locator(".vault-prompt").inner_text()


def one_press_checks_and_a_second_one_saves(browser, html):
    for look in LOOKS:
        app = prompt(browser, html, look)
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
    for look in LOOKS:
        app = prompt(browser, html, look)
        old = app.page.locator(".vault-prompt .tuck").filter(has=app.page.locator("bdi"))
        assert old.first.bounding_box()["height"] == 0
        move(app, phase="ready", mode="update", replaces="old@example.test")
        assert "Update password?" in text(app) and "old@example.test" in text(app)
        assert old.first.bounding_box()["height"] > 20
        button(app, "Update" if look == "line" else "Update password").click()
        assert app.js(SENT) == [{"accept": "t1"}]
        app.close()


def it_can_be_put_off_or_turned_off(browser, html):
    for look in LOOKS:
        for name, says in (("Not now", "later"), ("Never for this site", "never")):
            app = prompt(browser, html, look)
            button(app, name).click()
            app.until("calls.some(c => c.vault && (c.vault.later || c.vault.never))")
            assert app.js(SENT) == [{says: "t1"}]
            app.close()


def a_failure_says_why_and_ends_there(browser, html):
    for look in LOOKS:
        app = prompt(browser, html, look)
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
    for look in LOOKS:
        app = prompt(browser, html, look, user="")
        assert "No username" in text(app)
        move(app, phase="ready", mode="update", user="mika@example.test", replaces="mika@example.test")
        assert "No username" not in text(app) and text(app).count("mika@example.test") == 1
        assert "Saved password" in text(app), "the name is not said twice"
        app.close()


def a_password_is_only_shown_for_a_moment(browser, html):
    for look in LOOKS:
        app = prompt(browser, html, look)
        assert button(app, "Show password").count() == 0, "only where the host can show it"
        app.js("window.vaultPeek('t1', 'made-up-secret')")
        assert "made-up-secret" not in app.js("document.documentElement.outerHTML")
        app.close()
        app = prompt(browser, html, look, peek=True)
        if look == "line":
            button(app, "Details").click()
            app.until("floeCurve.resting")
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
    for look in LOOKS:
        app = prompt(browser, html, look, user=evil)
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
    for look in LOOKS:
        app = prompt(browser, html, look, site=site)
        shown = app.js("""(() => { const n = document.querySelector('.vault-prompt .where'), r = document.createRange();
            r.selectNodeContents(n); const w = r.getBoundingClientRect(), s = document.querySelector('.vault-prompt .slab-dark').getBoundingClientRect();
            return [n.textContent, w.left >= s.left && w.right <= s.right && w.bottom <= s.bottom] })()""")
        assert shown == [site[8:], True], shown
        app.close()


def it_is_dark_by_day_and_its_words_can_be_read(browser, html):
    ratio = """(() => { const lum = c => { const v = c.match(/[\\d.]+/g).slice(0, 3).map(n => { n /= 255; return n <= .04045 ? n / 12.92 : ((n + .055) / 1.055) ** 2.4 });
        return .2126 * v[0] + .7152 * v[1] + .0722 * v[2] };
      const paint = c => { const g = document.createElement('canvas').getContext('2d'); g.fillStyle = c; g.fillRect(0, 0, 1, 1); return 'rgb(' + [...g.getImageData(0, 0, 1, 1).data].slice(0, 3) + ')' };
      const v = document.querySelector('.vault'), base = lum(paint(getComputedStyle(v).getPropertyValue('--raised')));
      return [base, ...[...v.querySelectorAll('h2, bdi, .status, .plain, .field > span')].map(n => (Math.max(lum(paint(getComputedStyle(n).color)), base) + .05) / (Math.min(lum(paint(getComputedStyle(n).color)), base) + .05))] })()"""
    for theme in ("gunjo", "asagi", "rokusho", "bengara", "shikon", "sumi"):
        for appearance in ("light", "dark"):
            app = prompt(browser, html, prefs={"theme": theme, "appearance": appearance})
            base, *words = app.js(ratio)
            assert base < .03 and min(words) >= 4.5, (theme, appearance, base, min(words))
            app.close()


def the_host_hears_how_tall_it_is(browser, html):
    app = prompt(browser, html)
    tall = "calls.filter(c => c.vault?.height).map(c => c.vault.height).at(-1)"
    first = app.js(tall)
    move(app, phase="ready", mode="update", replaces="old@example.test")
    assert first[0] == "t1" and app.js(tall)[1] > first[1]
    move(app, phase="saved")
    app.until(tall + "[1] < " + str(first[1]))
    assert app.js(tall)[1] == app.js("Math.ceil(document.querySelector('.vault-prompt .slab-dark').offsetHeight) + 16")
    app.close()


def calm_without_motion(browser, html):
    for look in LOOKS:
        app = prompt(browser, html, look, reduced=True)
        moved = app.js("document.getAnimations().flatMap(a => a.effect.getKeyframes()).some(k => k.transform || k.clipPath)")
        assert not moved
        move(app, phase="checking")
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
         a_long_address_is_never_cut, it_is_dark_by_day_and_its_words_can_be_read,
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
