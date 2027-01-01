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
    assert page.evaluate("messages.at(-1).slice(2, 5)") == ["save", "alice", "edited"]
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
    assert page.evaluate("messages.at(-1).slice(2, 5)") == ["save", "abc@example.test", "new"]
    page.close()

ADA = "ada@example.test"
PASSWORD = "<input type=password name=p><button>Log in</button>"
AWAY = "style='position:absolute;left:-9999px'"
# What the page holds, and the name the save offer must carry. The name comes
# from a field of the same form. Second: an address the page only shows.
SAVES = {
    "an offscreen field": (f"<form><input autocomplete=username value={ADA} {AWAY}>{PASSWORD}</form>", ADA, ""),
    "a field that is not rendered": (f"<form><input type=email value={ADA} style='display:none'>{PASSWORD}</form>", ADA, ""),
    "a hidden input": (f"<form><input type=hidden name=username value={ADA}>{PASSWORD}</form>", ADA, ""),
    "a hidden input with a plain name": (f"<form><input type=hidden name=username value=ada_l>{PASSWORD}</form>", "ada_l", ""),
    "a nested field name": (f"<form><input type=hidden name='session[email]' value={ADA}>{PASSWORD}</form>", ADA, ""),
    "a readonly field": (f"<form><input name=loginfmt value={ADA} readonly>{PASSWORD}</form>", ADA, ""),
    "a disabled field": (f"<form><input type=email value={ADA} disabled>{PASSWORD}</form>", ADA, ""),
    "what is typed before what is hidden": (
        f"<form><input type=hidden name=username value=old@example.test><input name=email value={ADA}>{PASSWORD}</form>", ADA, ""),
    "a hidden name before a field for something else": (
        f"<form><input type=hidden name=email value={ADA}><input name=fullname value=Ada>{PASSWORD}</form>", ADA, ""),
    "a trap left empty": (f"<form><input name=username {AWAY}>{PASSWORD}</form>", "", ""),
    "a flag, a token and a number": (
        "<form><input type=hidden name=login value=1><input type=hidden name=user_token value=abcdef>"
        f"<input type=hidden name=userid value=4711><input type=hidden name=username value=true>{PASSWORD}</form>", "", ""),
    "a hidden name in another form": (f"<form><input type=hidden name=username value={ADA}></form><form>{PASSWORD}</form>", "", ""),
    "a name with a control character": (
        f"<form><input type=hidden name=username value='ada&#x202e;@example.test'>{PASSWORD}</form>", "", ""),
    "an endless name": (f"<form><input type=hidden name=username value={'a' * 9000}@example.test>{PASSWORD}</form>", "", ""),
    "a hidden copy of the password": (f"<form><input type=hidden name=username value=secret-1>{PASSWORD}</form>", "", ""),
    "an address above the form": (f"<h1>Welcome</h1><p>{ADA}</p><form>{PASSWORD}</form>", "", ADA),
    "an address in a sentence": (f"<p>Enter the password for {ADA}.</p><form>{PASSWORD}</form>", "", ADA),
    "the same address twice": (f"<p>{ADA}</p><form><b>{ADA}</b>{PASSWORD}</form>", "", ADA),
    "two addresses": (f"<p>{ADA}</p><p>bob@example.test</p><form>{PASSWORD}</form>", "", ""),
    "a masked address": (f"<p>a***@example.test</p><p>a\u2022\u2022@example.test</p><form>{PASSWORD}</form>", "", ""),
    "an address to write to": (
        f"<form>{PASSWORD}</form><a href=mailto:x@example.test>x@example.test</a> support@example.test<footer>{ADA}</footer>", "", ""),
    "an address nobody sees": (f"<p style='display:none'>{ADA}</p><p style='visibility:hidden'>{ADA}</p><form>{PASSWORD}</form>", "", ""),
    "an address far away": (f"<form>{PASSWORD}</form><p style='margin-top:900px'>{ADA}</p>", "", ""),
    "an address in a script": (f"<script>var a = '{ADA}'</script><form>{PASSWORD}</form>", "", ""),
}
# A first step, and what floe may remember of it.
STEPS = {
    "a name": ("<form><input autocomplete='username webauthn'><button>Next</button></form>", ADA, [ADA]),
    "an address": ("<form><input type=email name=identifier><button>Next</button></form>", ADA, [ADA]),
    "no form": ("<div><input name=loginfmt><button>Next</button></div>", ADA, [ADA]),
    "a newsletter": ("<form action=/subscribe><input type=email name=email><button>Next</button></form>", ADA, []),
    "a code": ("<form><input name=login_code><button>Next</button></form>", "123456", []),
    "a code by its purpose": ("<form><input name=user autocomplete=one-time-code><button>Next</button></form>", "123456", []),
    "a search": ("<form role=search><input name=user_search><button>Next</button></form>", "ada", []),
    "a card number": ("<form><input name=card autocomplete=cc-number><button>Next</button></form>", "4242", []),
}


def names(browser):
    page = browser.new_page()
    page.set_default_timeout(3000)
    page.add_init_script("""window.messages = [];
        window.ipc = {postMessage: s => messages.push(JSON.parse(s.split('__FLOE_FORM__:')[1]))};
        addEventListener('submit', e => e.preventDefault());
    """ + DETECT)
    body = ""
    page.route("**/*", lambda r: r.fulfill(content_type="text/html; charset=utf-8", body="<!doctype html>" + body))
    failed = []

    def say(name, got, want):
        if got != want:
            failed.append(name)
            print("FAIL", browser.browser_type.name, name, got, "instead of", want)

    def sent(kind):
        return [m[3:5] + [h for h in m[5:6] if h] for m in page.evaluate("messages") if m[2] == kind]

    for name, (body, user, hint) in SAVES.items():
        page.goto(SITE)
        page.locator("[type=password]").fill("secret-1")
        page.locator("button").click()
        want = [[user, "secret-1"] + ([hint] if hint else [])]
        say(name, sent("save"), want)
    for name, (body, text, want) in STEPS.items():
        for enter in (False, True):
            page.goto(SITE)
            page.locator("input").fill(text)
            page.locator("input").press("Enter") if enter else page.locator("button").click()
            say(f"step: {name}{', Enter' if enter else ''}", [m[0] for m in sent("name")], want)
            say(f"step: {name}, no more than a name", [m for m in sent("name") if m[1:] != [""]], [])
    body = STEPS["a name"][0]
    page.goto(SITE)
    page.evaluate("""() => { const n = document.querySelector('input'); n.focus(); n.value = 'forged';
        n.dispatchEvent(new Event('input', {bubbles: true})); n.dispatchEvent(new Event('change', {bubbles: true}));
        document.querySelector('button').click(); }""")
    say("a name that the page typed itself", sent("name"), [])
    # floe may have forgotten it in the meantime.
    page.goto(SITE)
    for _ in range(2):
        page.locator("input").fill("")
        page.locator("input").type(ADA)
        page.locator("input").press("Enter")
    say("the same name typed again", sent("name"), [[ADA, ""]] * 2)
    page.goto("http://example.test/")
    page.locator("input").fill(ADA)
    page.locator("button").click()
    say("a name on an insecure page", page.evaluate("messages.length"), 0)

    # Buttons that never submit their form, as on Google, by click and by Enter.
    body = f"<form><input type=email value={ADA} {AWAY}><input type=password><button type=button>Next</button></form>"
    for enter in (False, True):
        page.goto(SITE)
        page.locator("[type=password]").fill("secret-1")
        page.locator("[type=password]").press("Enter") if enter else page.locator("button").click()
        say(f"a button that does not submit{', Enter' if enter else ''}", sent("save"), [[ADA, "secret-1"]])

    # Filling a first step takes a name and nothing else.
    body = STEPS["a name"][0]
    page.goto(SITE)
    page.locator("input").click()
    say("a first step asks for names", [len(sent("account")), len(sent("focus"))], [1, 0])
    if sent("account"):
        page.evaluate("window[messages[0][1]]('ada', 'secret-1')")
        say("a password has no place in a first step", page.locator("input").input_value(), "")
        page.locator("button").focus()
        page.locator("input").focus()
        page.evaluate("window[messages.at(-1)[1]]('ada')")
        say("a name is filled in", page.locator("input").input_value(), "ada")
        page.evaluate("window[messages[0][1]]('bob')")
        say("only once", page.locator("input").input_value(), "ada")
    body = "<form><input type=email name=email><button>Join</button></form>"
    page.goto(SITE)
    page.locator("input").click()
    say("any other address field asks for nothing", sent("account"), [])
    body = "<form><input name=username autocomplete=username><input type=password autocomplete=new-password></form>"
    page.goto(SITE)
    page.locator("input").first.click()
    say("a new account asks for nothing", page.evaluate("messages.length"), 0)
    # A second step says whose password it wants.
    for body, want in ((SAVES["an offscreen field"][0], [ADA, ""]), (SAVES["an address above the form"][0], ["", "", ADA]),
                       (FORM, ["", ""])):
        page.goto(SITE)
        page.locator("[type=password]").click()
        say("a second step names its account", sent("focus"), [want])
        page.evaluate("window[messages[0][1]]('ada')")
        say("a password field takes no lone name", page.locator("[type=password]").input_value(), "")
    page.close()
    return failed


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
        if save:
            # A name that floe found is a suggestion, and can be corrected.
            field = page.get_by_label("Username", exact=True)
            field.fill("bob")
            assert control.inner_text() == "Save password"
            field.fill("alice")
            assert control.inner_text() == "Update password"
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
    page.evaluate("""calls.length = 0; window.render({active:1,current:1,prefs:{theme:"gunjo"},
        login:{save:false,name:true,site:"https://example.test",token:"nonce",user:"",users:["alice"]}})""")
    assert page.locator("#login-title").inner_text() == "Choose an account"
    page.locator(".login-choices button").click()
    page.wait_for_function("calls.some(c => c.password)")
    assert page.evaluate("calls.find(c => c.password).password") == {"fill": ["nonce", 0]}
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


failed = []
with sync_playwright() as engines:
    chrome_options = {"channel": "msedge"} if sys.platform == "win32" else {}
    for engine, options in [(engines.chromium, chrome_options), (engines.webkit, {})]:
        instance = engine.launch(**options)
        check(instance)
        print("PASS", engine.name, "origin, frame, focus, fill events, submit, SPA password change")
        wrong = names(instance)
        failed += wrong
        print("FAIL" if wrong else "PASS", engine.name, f"names: {len(SAVES)} forms, {len(STEPS)} first steps, {len(wrong)} wrong")
        if "--page" not in sys.argv:
            chrome(instance)
            print("PASS", engine.name, "popover, manager")
        instance.close()
sys.exit(bool(failed))
