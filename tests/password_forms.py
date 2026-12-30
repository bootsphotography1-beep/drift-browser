"""After cargo test and uv run --with playwright playwright install webkit, run
uv run --with playwright python tests/password_forms.py on Windows.
Use only synthetic credentials and intercepted documents. No OS vault access.
"""
import sys
from pathlib import Path
from playwright.sync_api import sync_playwright

DETECT = Path("src/desktop/passwords/detect.js").read_text(encoding="utf8")
FORM = """<form onsubmit="event.preventDefault()"><input autocomplete=username>
<input type=password autocomplete=current-password><button>Log in</button></form>"""
SITE = "https://example.test/"


def check(browser):
    page = browser.new_page()
    page.set_default_timeout(3000)
    page.add_init_script("""window.messages = [];
        window.ipc = {postMessage: s => messages.push(JSON.parse(s.split('__FLOE_FORM__:')[1]))};
    """ + DETECT)
    page.route("**/*", lambda r: r.fulfill(content_type="text/html", body=FORM))
    for url in ("http://example.test/", "http://127.0.0.2/", "http://[::1]/"):
        page.goto(url)
        page.locator("input").first.click()
        assert page.evaluate("messages.length") == 0
    page.goto(SITE)
    page.evaluate("""() => {const f=document.createElement('iframe');
        f.src='https://child.test/'; document.body.append(f);}""")
    frame = page.frame_locator("iframe")
    frame.locator("input").first.click()
    assert frame.locator("form").evaluate("() => messages.length") == 0
    assert page.evaluate("messages.length") == 0
    page.locator("input").first.click()
    assert page.evaluate("messages[0][2]") == "focus"
    assert page.locator("[type=password]").input_value() == ""
    page.evaluate("""() => {
      window.events = [];
      for (const name of ["input","change"]) document.addEventListener(name, e => events.push(e.type));
      window[messages[0][1]]("alice", "synthetic");
    }""")
    assert page.locator("input").first.input_value() == "alice"
    assert page.locator("[type=password]").input_value() == "synthetic"
    assert page.evaluate("events") == ["input", "change"] * 2
    page.locator("button").click()
    assert page.evaluate("messages.length") == 1
    page.locator("[type=password]").fill("edited")
    page.locator("button").click()
    assert page.evaluate("messages.at(-1).slice(2)") == ["save", "alice", "edited"]
    page.goto(SITE)
    page.evaluate("document.forms[0].action = 'https://child.test/'")
    page.locator("[type=password]").fill("fake")
    page.locator("button").click()
    assert page.evaluate("messages.length") == 0
    # The site can redraw or change the destination in response to the
    # username input event. Recheck before putting the password in the DOM.
    page.goto(SITE)
    page.locator("input").first.click()
    page.evaluate("""() => {
        document.querySelector('input').oninput = () => {
            document.forms[0].action = 'https://child.test/';
        };
        window[messages[0][1]]("alice", "fixture-new");
    }""")
    assert page.locator("[type=password]").input_value() == ""
    page.goto("http://localhost/")
    page.evaluate("""document.body.innerHTML =
      '<div role=form><input type=email><input type=password autocomplete=current-password>' +
      '<input type=password autocomplete=new-password><input type=password autocomplete=new-password>' +
      '<button type=button>Change password</button></div>'""")
    for n, value in enumerate(["abc@example.test", "old", "new", "new"]):
        page.locator("input").nth(n).fill(value)
    page.locator("button").click()
    assert page.evaluate("messages.at(-1).slice(2)") == ["save", "abc@example.test", "new"]
    page.close()


def chrome(browser):
    files = Path("target/debug/build").glob("floe*/**/out/chrome.html")
    html = max(files, key=lambda f: f.stat().st_mtime).read_text(encoding="utf8")
    html = html.replace("__FLOE_NONCE__", "Zm9vYmFy").replace("__FLOE_CHANNEL__", "chrome")
    page = browser.new_page(viewport={"width": 352, "height": 252})
    page.set_default_timeout(3000)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.evaluate("""window.calls=[];window.TILES={};window.ipc={postMessage:s =>
        calls.push(JSON.parse(s.slice(7)))}""")
    page.set_content(html.replace("<body>", "<body class=palette>"))
    assert not errors, errors
    assert page.evaluate("calls.includes('showPalette')")
    for save in (False, True):
        page.evaluate("""save => window.render({active:1,current:1, prefs:{theme:"gunjo"},
            login:{save,site:"https://example.test",token:"nonce",user:"alice",users:["alice"]}})""", save)
        control = page.locator(".verify" if save else ".login-choices button")
        if save:
            assert control.inner_text() == "Update password"
            assert page.get_by_label("Username", exact=True).input_value() == "alice"
            assert page.get_by_role("img", name="Masked password").inner_text() == "\u2022" * 8
            page.evaluate("window.dispatchEvent(new Event('blur'))")
            page.wait_for_timeout(350)
            assert not page.evaluate("calls.includes('dismiss')")
            assert page.locator(".login-offer").evaluate("n => n.scrollHeight <= n.clientHeight")
            assert page.locator("#login-title").inner_text() == "Update password?"
        control.click()
        page.wait_for_function("calls.some(c => c.password)")
        assert page.evaluate("calls.find(c => c.password).password") == (
            {"save": ["nonce", "alice"]} if save else {"fill": ["nonce", 0]})
        page.evaluate("calls.length = 0")
    page.evaluate("""window.render({active:1,current:1,prefs:{theme:"gunjo"},
        login:{save:true,site:"https://example.test",token:"nonce",user:"",users:[]}})""")
    assert page.locator(".verify").is_disabled()
    page.get_by_label("Username", exact=True).fill("alice@example.test")
    assert page.locator(".verify").inner_text() == "Save password"
    page.locator(".verify").click()
    page.wait_for_function("calls.some(c => c.password)")
    assert page.evaluate("calls.find(c => c.password).password") == {"save": ["nonce", "alice@example.test"]}
    page.set_viewport_size({"width": 900, "height": 700})
    page.evaluate("""() => {
        document.body.className = "";
        document.body.replaceChildren(settings);
        settingsPart("passwords");
    }""")
    page.locator(".login-manager button").first.click()
    assert page.evaluate("calls.some(c => c.password === 'unlock')")
    page.evaluate("""savedLogins(1,1,'session',[['https://example.test','<b>alice</b>']])""")
    assert page.locator(".login-list b").count() == 0
    assert page.locator(".login-list output").inner_text() != "visible"
    page.locator(".login-tools button").first.click()
    assert page.evaluate("calls.some(c => c.password?.reveal?.[0] === 'session')")
    page.evaluate("revealLogin('session',0,'visible')")
    assert page.locator(".login-list output").inner_text() == "visible"
    page.evaluate("window.dispatchEvent(new Event('blur'))")
    assert page.locator(".login-list output").inner_text() != "visible"
    page.evaluate("revealLogin('session',0,'visible')")
    page.get_by_role("button", name="Edit", exact=True).click()
    assert page.locator(".login-list output").inner_text() != "visible"
    replacement = page.get_by_label("New password", exact=True)
    assert replacement.input_value() == "" and replacement.get_attribute("type") == "password"
    save = page.get_by_role("button", name="Save changes")
    assert save.is_disabled()
    page.get_by_label("Username", exact=True).fill("renamed")
    replacement.fill("fixture-new")
    save.click()
    assert page.evaluate("calls.at(-1).password.edit") == ["session", 0, "renamed", "fixture-new"]
    assert not replacement.count()
    page.get_by_role("button", name="Edit", exact=True).click()
    replacement.fill("fixture-abandoned")
    page.get_by_role("button", name="Cancel", exact=True).click()
    assert not replacement.count()
    page.get_by_role("button", name="Delete", exact=True).click()
    assert not page.evaluate("calls.some(c => c.password?.delete)")
    # Clicking Edit must cancel a pending deletion without moving the
    # button out from under the pointer between mouse down and mouse up.
    page.get_by_role("button", name="Edit", exact=True).click()
    replacement.fill("fixture-abandoned")
    page.evaluate("window.dispatchEvent(new Event('blur'))")
    assert not replacement.count()
    page.get_by_role("button", name="Delete", exact=True).click()
    page.get_by_role("button", name="Confirm delete", exact=True).click()
    assert page.evaluate("calls.at(-1).password.delete") == ["session", 0]
    page.locator(".login-manager input").fill("none")
    assert page.locator(".login-list output").count() == 0
    page.evaluate("lockPasswords()")
    page.evaluate("revealLogin('session',0,'stale')")
    assert not page.locator(".login-list output").count()
    assert not page.locator(".login-manager input").is_visible()
    assert not errors, errors
    page.close()


with sync_playwright() as engines:
    chrome_options = {"channel": "msedge"} if sys.platform == "win32" else {}
    for engine, options in [(engines.chromium, chrome_options), (engines.webkit, {})]:
        instance = engine.launch(**options)
        check(instance)
        chrome(instance)
        print("PASS", engine.name, "popover, manager, origin, frame, focus, fill events, submit, SPA password change")
        instance.close()
