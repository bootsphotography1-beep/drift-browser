"""The in-field vault menu in the floating view. See chrome_ui.py for setup."""
import os
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import chrome_ui
from chrome_ui import Chrome, state, tab

MENU = dict(kind="menu", token="t1", site="https://example.test", phase="locked", filter="",
            keys=False, up=False, lookalike=False, rows=[], error=None)
LOGINS = [dict(index=i * 3 + 7, name="example.test", user=name + "@example.test")
          for i, name in enumerate(["mika", "ren", "mai", "sora", "aki", "yui", "jin"])]
CARDS = [dict(index=11, brand="visa", last4="4242"), dict(index=29, brand="amex", last4="0012")]
SENT = "calls.filter(c => c.vault && !c.vault.height).map(c => c.vault)"
HEIGHT = "calls.filter(c => c.vault?.height).at(-1).vault.height"
ACTIVE = ".vault-options:not([inert]) [aria-selected=true]"
SHOTS = Path(os.environ.get("CARGO_TARGET_DIR", chrome_ui.ROOT / "target")) / "shots"


def menu(browser, html, width=360, card=False, reduced=False, mac=False, appearance="light", **changes):
    app = Chrome.__new__(Chrome)
    app.page = browser.new_page(viewport={"width": width + 16, "height": 490}, device_scale_factor=2,
                                reduced_motion="reduce" if reduced else "no-preference")
    app.page.set_default_timeout(3000)
    app.errors = []
    app.page.on("pageerror", lambda e: app.errors.append(str(e)))
    app.js = app.page.evaluate
    app.js("window.calls=[];window.ipc={postMessage:s=>calls.push(JSON.parse(s.slice(7)))};0")
    if mac:
        app.js("Object.defineProperty(navigator, 'platform', {get: () => 'MacIntel'}); 0")
    app.page.set_content(html.replace("<body>", "<body class=palette>", 1))
    app.js("""() => {
      const p = Element.prototype, original = Object.getOwnPropertyDescriptor(p, 'innerHTML');
      Object.defineProperty(p, 'innerHTML', {...original, set(value) {
        if (/example[.]test|onerror=/.test(value)) throw Error("Untrusted markup");
        original.set.call(this, value);
      }});
    }""")
    data = MENU | {"for": "card" if card else "login"} | changes
    app.js("s => window.render(s)", state([tab(1)], vault=data, mac=mac, prefs={"appearance": appearance}))
    app.until("floeCurve.resting && floeMotion.resting && document.querySelector('.vault-menu')?.offsetHeight > 0")
    calm(app)
    return app


def calm(app):
    """A press only counts once what it is on has been there for half a second."""
    app.page.wait_for_timeout(660)


def still(app, on=True):
    """The clock stands, so that a slow computer makes no early press a late one."""
    app.js("on => { on ? (n => performance.now = () => n)(performance.now()) : delete performance.now }", on)


def move(app, **changes):
    app.js("c => vaultUpdate('t1', c)", changes)
    app.until("floeCurve.resting && floeMotion.resting && !document.querySelector('.vault-menu .departing')")
    if "phase" in changes:
        calm(app)


def shot(app, name):
    app.page.wait_for_timeout(310)
    box = app.page.locator(".vault-menu").bounding_box()
    clip = dict(x=0, y=box["y"] - 8, width=box["width"] + 16, height=box["height"] + 16)
    SHOTS.mkdir(parents=True, exist_ok=True)
    app.page.screenshot(path=SHOTS / f"{app.page.context.browser.browser_type.name}-{name}.png",
                        clip=clip, omit_background=True)


def unlock_cancel_and_retry(browser, html):
    app = menu(browser, html, mac=True)
    p = app.page
    unlock = p.get_by_role("button", name="Unlock to fill")
    assert "Use Touch ID to see your logins" in unlock.inner_text()
    app.js("document.querySelector('.unlock').click(); vaultUpdate('old', {phase:'failed'})")
    assert app.js(SENT) == []
    unlock.hover()
    shot(app, "unlock")
    unlock.click()
    move(app, phase="checking")
    assert "Waiting for Touch ID" in p.get_by_role("status").inner_text()
    p.get_by_role("button", name="Cancel").click()
    move(app, phase="failed", error="denied")
    assert "Nothing changed" in p.get_by_role("status").inner_text()
    p.get_by_role("button", name="Try again").click()
    assert app.js(SENT) == [{"suggest": "t1"}, {"cancel": "t1"}, {"suggest": "t1"}]
    app.close()


def keyboard_and_scroll(browser, html):
    app = menu(browser, html, phase="open", rows=LOGINS, width=480, appearance="dark")
    p = app.page
    selected = p.locator(ACTIVE)
    assert p.get_by_role("listbox").bounding_box()["height"] == 280
    p.keyboard.press("ArrowDown")
    assert "mika" in selected.inner_text()
    p.get_by_role("option").nth(2).hover()
    assert "mai" in selected.inner_text()
    move(app, keys=True)
    assert app.js("document.activeElement.matches('[role=listbox]')")
    for key, name in [("ArrowUp", "jin"), ("ArrowDown", "mika"), ("End", "jin"), ("Home", "mika"), ("ArrowDown", "ren")]:
        p.keyboard.press(key)
        assert name in selected.inner_text(), key
    shot(app, "keyboard")
    app.js("window.dispatchEvent(new KeyboardEvent('keydown', {key:'Enter'}))")
    p.keyboard.press("Enter")
    move(app, phase="filling")
    assert "Waiting for" in p.get_by_role("status").inner_text()
    p.get_by_role("button", name="Cancel").click()
    p.keyboard.press("Escape")
    assert app.js(SENT) == [{"fill": ["t1", 10]}, {"cancel": "t1"}, {"later": "t1"}]
    app.close()


def filter_and_arm(browser, html):
    app = menu(browser, html, reduced=True, keys=True)
    p = app.page
    move(app, phase="open")
    assert "No logins saved for example.test" in p.get_by_role("status").inner_text()
    app.js("([rows, filter]) => vaultUpdate('t1', {rows, filter})", [LOGINS, "REN"])
    p.mouse.click(80, 38)
    assert app.js(SENT) == []
    move(app)
    assert p.get_by_role("option").count() == 1
    move(app, filter="none")
    assert "No match for what you typed" in p.get_by_role("status").inner_text()
    move(app, filter="EXAMPLE")
    assert p.get_by_role("option").count() == 7
    assert not app.js("document.querySelector('.vault-menu').getAnimations({subtree:true}).some(a => a.effect.getKeyframes().some(k => k.transform || k.clipPath))")
    move(app, filter="ReN")
    calm(app)
    p.get_by_role("option").click()
    assert app.js(SENT) == [{"fill": ["t1", 10]}]
    app.close()


def warning_and_untrusted_text(browser, html):
    evil = "<img src=x onerror=alert(1)>"
    app = menu(browser, html, phase="open", rows=LOGINS[:2] + [dict(index=12, name="example.test", user=evil)],
               lookalike=True, width=220)
    p = app.page
    assert evil in p.get_by_role("option").last.inner_text()
    assert not p.locator(".vault-menu img").count()
    assert "another one: example.test" in p.get_by_role("status").inner_text()
    move(app, filter="@")
    calm(app)
    option = p.get_by_role("option").first
    still(app)
    option.click()
    assert app.js(SENT) == [] and "Press again to fill on example.test" in option.inner_text()
    option.click()
    assert app.js(SENT) == [], "a double click is one answer"
    still(app, False)
    calm(app)
    shot(app, "warning")
    option.click()
    assert app.js(SENT) == [{"fill": ["t1", 7]}]
    app.close()


def card_code_belongs_to_one_command(browser, html):
    for i, code in enumerate(["783", "6739"]):
        app = menu(browser, html, card=True, width=220 if i else 320)
        p = app.page
        assert "to see your cards" in p.locator(".unlock").inner_text()
        move(app, phase="open", rows=CARDS, filter="AmEx" if i else "4242")
        assert p.get_by_role("option").count() == 1
        calm(app)
        p.get_by_role("option").click()
        field = p.get_by_label("Security code")
        assert field.get_attribute("maxlength") == "4"
        field.fill(code)
        app.js("window.savedInput = document.querySelector('#vault-code'); 0")
        calm(app)
        p.get_by_role("button", name="Back").click()
        assert app.js("savedInput.value") == ""
        calm(app)
        p.get_by_role("option").click()
        field.fill(code[:-1])
        p.keyboard.press("Enter")
        fill = p.get_by_role("button", name="Fill card")
        assert fill.is_disabled() and app.js(SENT) == []
        field.fill(code)
        shot(app, "amex" if i else "visa")
        calm(app)
        if i:
            fill.click()
        else:
            p.keyboard.press("Enter")
        assert field.input_value() == ""
        assert code not in p.locator(".vault-menu").evaluate("n => n.outerHTML")
        assert app.js(SENT) == [{"fillCard": ["t1", CARDS[i]["index"], code]}]
        assert app.js("code => calls.filter(c => JSON.stringify(c).includes(code)).length", code) == 1
        move(app, phase="filling")
        assert not field.count()
        assert ("American Express" if i else "Visa") in p.locator(".vault-menu").inner_text()
        move(app, phase="open")
        calm(app)
        p.get_by_role("option").click()
        field.fill(code)
        app.js("window.savedInput = document.querySelector('#vault-code'); 0")
        if i:
            app.js("vaultFloat.clear()")
        else:
            move(app, phase="locked")
            assert app.js("vaultFloat.data.rows.length") == 0
        assert app.js("savedInput.value") == ""
        assert app.js(SENT) == [{"fillCard": ["t1", CARDS[i]["index"], code]}]
        app.close()


def a_press_meant_for_the_page_is_not_taken(browser, html):
    app = menu(browser, html)
    p = app.page
    again = "([t, phase]) => window.render({...state, vault: {...state.vault, token: t, phase}})"
    p.mouse.move(120, 40)
    still(app)
    app.js(again, ["t1", "failed"])
    app.js(again, ["t1", "locked"])
    p.mouse.down()
    p.mouse.up()
    assert app.js(SENT) == [], "too early"
    p.mouse.down()
    still(app, False)
    calm(app)
    p.mouse.up()
    assert app.js(SENT) == [], "it began too early"
    p.mouse.down()
    p.mouse.up()
    assert app.js(SENT) == [{"suggest": "t1"}]
    app.close()


def a_short_list_does_not_fade_at_its_end(browser, html):
    app = menu(browser, html, phase="open", rows=LOGINS)
    move(app, filter="ren")
    app.until("!document.querySelector('.vault-options').matches('.more-below, .more-above')")
    app.close()


def height_appearance_and_exit(browser, html):
    for width, up, appearance in [(220, True, "light"), (480, False, "dark")]:
        app = menu(browser, html, width=width, up=up, appearance=appearance, mac=True)
        slab = app.page.locator(".vault-menu .slab-dark")
        box = slab.bounding_box()
        assert box["width"] == width and box["x"] == 8
        assert (box["y"] + box["height"] == 482) if up else box["y"] == 8
        assert slab.evaluate("s => getComputedStyle(s).colorScheme") == "dark"
        assert app.js(HEIGHT) == ["t1", box["height"] + 16]
        app.js("rows => vaultUpdate('t1', {phase:'open', rows})", LOGINS)
        assert app.js(HEIGHT) == ["t1", 308]
        app.until("floeCurve.resting && floeMotion.resting")
        app.js("vaultUpdate('t1', {filter:'ren'})")
        assert app.js(HEIGHT) == ["t1", 308]
        app.until("floeCurve.resting && floeMotion.resting")
        assert app.js(HEIGHT) == ["t1", 84]
        assert app.js("calls.filter(c => c.slab).at(-1).slab") == [8, 414 if up else 8, width, 68, 18, 1]
        app.js("vaultFloat.leave()")
        assert app.js("calls.filter(c => c.slab).at(-1).slab.at(-1)") == 0
        app.close()


if __name__ == "__main__":
    chrome_ui.TESTS = [unlock_cancel_and_retry, keyboard_and_scroll, filter_and_arm, warning_and_untrusted_text,
                       card_code_belongs_to_one_command, a_press_meant_for_the_page_is_not_taken,
                       a_short_list_does_not_fade_at_its_end, height_appearance_and_exit]
    with ThreadPoolExecutor() as pool:
        sys.exit(min(1, sum(pool.map(chrome_ui.run, ["chromium", "webkit"]))))
