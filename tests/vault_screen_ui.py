"""Headless Settings tests. See chrome_ui.py for setup. Only synthetic entries."""
import os
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import chrome_ui
from chrome_ui import Chrome, state, tab

SITE = "https://accounts.example.test"
USER = "mika@example.test"
SECRET = "only-a-fixture"
NUMBER = "4242424242424242"
EVIL = "<img src=x onerror=alert(1)>"
ROWS = [dict(index=7, site="https://z.example.test", user="mai@example.test", eligible=False),
        dict(index=3, site=SITE, user=USER, eligible=True),
        dict(index=9, site=SITE, brand="visa", last4="4242", eligible=True)]
SENT = "calls.filter(c => c.vault).map(c => c.vault)"


class Retina:
    def __init__(self, browser):
        self.browser = browser

    def new_page(self, **kwargs):
        return self.browser.new_page(device_scale_factor=2, **kwargs)


def start(browser, html, apple=False, width=1360, reduced=False):
    if os.environ.get("VAULT_SHOTS") and browser.browser_type.name == "chromium":
        browser = Retina(browser)
    app = Chrome(browser, html, state([tab(1, url="floe:settings")],
                 prefs={"appearance": "dark" if apple else "light"}), width=width, apple=apple)
    if reduced:
        app.page.emulate_media(reduced_motion="reduce")
    app.box = app.page.locator(".vault-screen")
    app.btn = lambda label: app.box.get_by_role("button", name=label, exact=True)
    app.click = lambda label: app.btn(label).click()
    app.last = lambda: app.js(SENT + ".at(-1)")
    app.page.get_by_role("button", name="Passwords & Cards", exact=True).click()
    assert app.last() == "open", app.errors
    assert app.box.evaluate("n=>getComputedStyle(n).colorScheme") == "dark"
    return app


def shot(app, name):
    if os.environ.get("VAULT_SHOTS") and app.page.context.browser.browser_type.name == "chromium":
        app.page.wait_for_timeout(380)
        app.box.screenshot(path=Path(os.environ["VAULT_SHOTS"]) / (name + ".png"))


def phase(app, name="open", rows=ROWS):
    app.js("d=>vaultScreen(d)", dict(phase=name, token="session", rows=rows, error="denied" if name == "failed" else None))
    if name == "open":
        app.until("document.querySelector('.vault-screen').classList.contains('opened')")


def clean(app):
    page = app.js("document.documentElement.outerHTML + Array.from(document.querySelectorAll('input'), i=>i.value).join(' ')")
    for value in (USER, SECRET, NUMBER, SITE, "z.example.test"):
        assert value not in page, value


def unlock(browser, html):
    for apple in (False, True):
        app = start(browser, html, apple)
        verifier = "Touch ID" if apple else "Windows Hello"
        phase(app, "none")
        app.click("Set up the vault")
        assert app.last() == "create"
        app.js("vaultScreen({phase:'none', error:'storage'})")
        app.click("Try again")
        assert app.last() == "create"
        phase(app, "locked")
        shot(app, "touch" if apple else "hello")
        app.js("document.querySelectorAll('.vault-screen button').forEach(b=>b.click())")
        assert app.last() == "create"
        app.click("Unlock with " + verifier)
        assert app.last() == "unlock"
        phase(app, "checking")
        assert "Waiting for " + verifier in app.box.inner_text()
        shot(app, "scan" if apple else "waiting")
        app.click("Cancel")
        assert app.last() == "stop"
        phase(app, "failed")
        assert "Nothing changed" in app.box.inner_text()
        app.click("Try again")
        assert app.last() == "unlock"
        app.click("Use Mac password instead" if apple else "Use PIN instead")
        assert app.last() == "unlock" and ("Use Password…" if apple else "More choices") in app.box.inner_text()
        phase(app, "checking")
        app.js("rows=>vaultScreen({phase:'open',token:'session',rows})", ROWS)
        assert "Unlocked" in app.box.inner_text()
        app.until("document.querySelector('.vault-screen').classList.contains('opened')")
        assert app.box.locator(".vault-panel").is_visible()
        shot(app, "dark" if apple else "light")
        app.click("Lock vault")
        assert app.last() == "lock"
        clean(app)
        app.close()


def details(browser, html):
    app = start(browser, html)
    phase(app, rows=[ROWS[0] | {"user": EVIL}, *ROWS[1:]])
    panel = app.box.locator(".vault-panel")
    assert SITE in panel.inner_text()
    assert EVIL in app.box.inner_text() and not app.box.locator("img").count()
    for label, field in (("username", "user"), ("password", "password")):
        app.click("Copy " + label)
        assert app.last() == {"copy": ["session", 3, field]}
        app.js("vaultDone('session','copied')")
        assert "Copied" in app.box.inner_text()
    app.click("Show password")
    assert app.last() == {"reveal": ["session", 3]}
    tall = panel.bounding_box()["height"]
    assert "Waiting for Windows Hello" in app.box.inner_text()
    app.js("vaultSecret('old',3,{password:'stale-secret'})")
    assert "stale-secret" not in panel.inner_text()
    reveal = "s=>vaultSecret('session',3,{password:s})"
    for how in ("Hide password", "blur", "row"):
        if how != "Hide password":
            app.click("Show password")
        app.js(reveal, SECRET)
        assert SECRET in panel.inner_text()
        assert panel.bounding_box()["height"] == tall, "nothing jumps"
        if how == "row":
            app.box.get_by_role("option").last.click()
        elif how == "blur":
            app.js("dispatchEvent(new Event('blur'))")
        else:
            app.click(how)
        assert SECRET not in panel.inner_text()
    assert not app.btn("Edit").count() and "no longer" in panel.inner_text()
    app.js(reveal, SECRET)
    assert SECRET not in panel.inner_text()
    app.click("Delete")
    app.click("Keep")
    app.click("Delete")
    app.click("Delete")
    assert app.last() == {"delete": ["session", 7]}
    assert "Waiting for Windows Hello" in app.box.inner_text()
    app.click("Copy username")
    assert app.last() == {"delete": ["session", 7]}, "one question at a time"
    app.js("vaultDone('session','canceled')")
    app.box.get_by_role("option").first.click()
    app.click("Show password")
    app.js(reveal, SECRET)
    assert SECRET in panel.inner_text()
    app.box.get_by_role("tab", name="Cards").click()
    assert SECRET not in app.js("document.documentElement.outerHTML") and app.box.locator(".vault-item").count() == 1
    shot(app, "cards")
    app.click("Show card number")
    app.js("n=>vaultSecret('session',9,{name:'Test Name',number:n,month:2,year:2099})", NUMBER)
    app.box.get_by_role("tab", name="Passwords").click()
    assert NUMBER not in app.js("document.documentElement.outerHTML") and "Test Name" not in panel.inner_text()
    app.box.get_by_role("tab", name="Cards").click()
    for label, field in (("card number", "number"), ("name on card", "holder")):
        app.click("Copy " + label)
        assert app.last() == {"copy": ["session", 9, field]}
        app.js("vaultDone('session','copied')")
    app.click("Show card number")
    assert app.last() == {"reveal": ["session", 9]}
    app.js("n=>vaultSecret('session',9,{name:'Test Name',number:n,month:2,year:2099})", NUMBER)
    assert all(s in panel.inner_text() for s in (NUMBER, "Test Name", "02/2099"))
    phase(app, "locked")
    clean(app)
    app.close()


def editor(browser, html):
    app = start(browser, html)
    phase(app, rows=[])
    assert "No passwords yet" in app.box.inner_text()

    def fill(label, value):
        app.box.get_by_label(label, exact=True).fill(value)

    app.click("Add password")
    fill("Website", "http://example.test")
    fill("Username", USER)
    assert "https://" in app.box.inner_text()
    fill("Website", SITE)
    fill("Password", SECRET)
    app.click("Show password")
    app.click("Save")
    assert app.last() == {"addLogin": ["session", SITE, USER, SECRET]}
    clean(app)
    phase(app)
    app.click("Edit")
    fill("New password", SECRET)
    app.page.keyboard.press("Enter")
    assert app.last() == {"editLogin": ["session", 3, USER, SECRET]}
    assert "Waiting for Windows Hello" in app.box.inner_text()
    app.js("vaultDone('session','canceled')")
    app.box.get_by_role("tab", name="Cards").click()
    for editing in (False, True):
        app.click("Edit" if editing else "Add card")
        if not editing:
            fill("Website", SITE)
        fill("Name on card", "Test Name")
        fill("Card number", NUMBER[:-1] + "1")
        fill("Month", "13")
        fill("Year", "1990")
        app.click("Save")
        assert all(s in app.box.inner_text() for s in ("Check the card number", "from 1 to 12", "four digits"))
        fill("Card number", NUMBER)
        fill("Month", "02")
        fill("Year", "2099")
        shot(app, "edit" if editing else "add")
        app.click("Save")
        assert app.last() == {"editCard" if editing else "addCard":
                              ["session", 9 if editing else SITE, "Test Name", NUMBER, 2, 2099]}, app.last()
        app.js("vaultDone('session','canceled')")
    for how in ("Cancel", "lock"):
        app.click("Add card")
        fill("Card number", NUMBER)
        app.click("Show card number")
        field = app.box.get_by_label("Card number", exact=True)
        assert field.get_attribute("type") == "text"
        # Going to another window to fetch something keeps what is typed, unseen.
        app.js("dispatchEvent(new Event('blur'))")
        assert field.get_attribute("type") == "password" and field.input_value() == NUMBER
        app.click("Lock vault" if how == "lock" else "Cancel")
        assert not app.box.locator(".vault-editor").count()
    clean(app)
    app.close()


def after_a_change(browser, html):
    app = start(browser, html)
    phase(app)
    refresh = "([rows, what]) => { vaultScreen({phase:'open',token:'next',rows}); vaultDone('next',what) }"
    new = {"index": len(ROWS), "site": "https://zz.example.test", "user": "new@example.test", "eligible": True}
    rows = [r | {"index": i} for i, r in enumerate(ROWS)]
    app.js(refresh, [rows + [new], "saved"])
    assert "new@example.test" in app.box.locator(".vault-panel").inner_text(), "the new one is in view"
    assert "Saved" in app.box.inner_text()
    app.js("vaultDone('next','failed','legacy')")
    assert "Earlier saved logins" in app.box.locator(".vault-right").inner_text()
    # The dialog of the system may give the keyboard back a little late.
    app.click("Show password")
    app.js("Object.defineProperty(document,'hasFocus',{configurable:true,value:()=>false}); 0")
    app.js("([i,password])=>vaultSecret('next',i,{password})", [new["index"], SECRET])
    assert SECRET not in app.box.inner_text()
    app.js("delete document.hasFocus")
    app.until("document.querySelector('.vault-panel').textContent.includes(%r)" % SECRET)
    app.click("Hide password")
    app.click("Show password")
    app.js("Object.defineProperty(document,'hasFocus',{configurable:true,value:()=>false}); 0")
    app.js("([i,password])=>vaultSecret('next',i,{password})", [new["index"], SECRET])
    app.page.wait_for_timeout(1700)
    app.js("delete document.hasFocus")
    app.page.wait_for_timeout(200)
    assert SECRET not in app.box.inner_text(), "nobody came back"
    app.close()


def what_somebody_reads_stays(browser, html):
    app = start(browser, html)
    phase(app)
    app.js("document.querySelector('.vault-panel').firstElementChild.dataset.same = 1; 0")
    search = app.box.get_by_label("Search vault")
    for letters in ("m", "mi", "mika", ""):
        search.fill(letters)
        assert app.box.locator(".vault-panel [data-same]").count() == 1, letters
    search.fill("mai")
    assert "mai@example.test" in app.box.locator(".vault-panel").inner_text()
    app.click("Delete")
    app.page.keyboard.press("Shift+Tab")
    app.page.keyboard.press("Enter")
    assert app.last() == {"delete": ["session", 7]}
    assert app.js("document.activeElement.textContent") == "Delete", "the keyboard stays in the panel"
    app.click("Add password")
    app.click("Save")
    red, plain = (app.js("s => getComputedStyle(document.querySelector(s)).color", s)
                  for s in (".vault-editor .status span", ".vault-editor label"))
    assert red != plain, "a mistake looks like one"
    app.close()


def narrow_keyboard(browser, html):
    app = start(browser, html, True, 960, True)
    phase(app)
    press = app.page.keyboard.press
    search = app.box.get_by_label("Search vault")
    search.fill("no result")
    assert "Nothing found" in app.box.inner_text()
    press("Escape")
    assert not search.input_value()
    assert not app.box.locator(".vault-panel").is_visible()
    shot(app, "narrow")
    press("ArrowDown")
    press("ArrowDown")
    press("Enter")
    assert "mai@example.test" in app.box.locator(".vault-panel").inner_text()
    press("Enter")
    press("ArrowUp")
    press("Enter")
    assert USER in app.box.locator(".vault-panel").inner_text()
    assert not app.box.evaluate("""n=>n.getAnimations({subtree:true}).flatMap(a=>a.effect.getKeyframes())
        .some(k=>k.transform || k.clipPath || k.filter)""")
    press("Enter")
    app.box.get_by_role("tab", name="Passwords").focus()
    press("ArrowRight")
    assert "Visa" in app.box.inner_text()
    app.page.locator("[data-to=general]").click()
    assert app.last() == "lock"
    clean(app)
    app.close()


def lifetime(browser, html):
    app = start(browser, html)
    app.page.clock.install()
    phase(app)
    app.click("Show password")
    app.js("s=>vaultSecret('session',3,{password:s})", SECRET)
    app.page.clock.fast_forward(15000)
    app.box.get_by_label("Search vault").focus()
    app.page.keyboard.press("Shift")
    app.page.keyboard.press("Shift")
    assert app.js(SENT).count({"stay": "session"}) == 1
    assert SECRET in app.box.inner_text()
    app.page.clock.fast_forward(15100)
    assert SECRET not in app.box.inner_text() and USER in app.box.inner_text()
    app.page.clock.fast_forward(16000)
    assert app.last() == "lock"
    clean(app)
    phase(app)
    app.js("calls.length=0")
    app.js("Object.defineProperty(document,'hidden',{configurable:true,value:true}); document.dispatchEvent(new Event('visibilitychange'))")
    assert app.last() == "lock"
    clean(app)
    app.js("delete document.hidden; document.dispatchEvent(new Event('visibilitychange'))")
    assert app.last() == "open"
    phase(app)
    app.render(state([tab(1, url="floe:settings"), tab(2)], active=2))
    assert app.last() == "lock"
    clean(app)
    app.close()


if __name__ == "__main__":
    chrome_ui.TESTS = [unlock, details, editor, after_a_change, what_somebody_reads_stays, narrow_keyboard, lifetime]
    with ThreadPoolExecutor() as pool:
        sys.exit(min(1, sum(pool.map(chrome_ui.run, ["chromium", "webkit"]))))
