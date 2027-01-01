"""What detect.js tells the vault about a form, and what it lets the vault do there.
Run uv run --with playwright python tests/vault_forms.py [chromium|webkit]
Use only synthetic credentials and intercepted documents. No OS vault access.
"""
import sys
import traceback
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).parents[1]
# Form-behavior unit harness. Production transport is exercised separately.
DETECT = """const wire = {seal:s=>s,receiver:(fill,pay,look)=>Object.assign(fill,{pay,look})};""" + (ROOT / "src/desktop/passwords/detect.js").read_text(encoding="utf8")
AFTER = (ROOT / "src/desktop/locker/after.js").read_text(encoding="utf8").strip().removesuffix(";")
SITE = "https://example.test/"
LOGIN = """<form action="/in" onsubmit="event.preventDefault()"><input autocomplete=username>
<input type=password autocomplete=current-password><button>Log in</button></form><input id=other>
<div style="height:3000px"></div>"""
CARD = """<form action="/pay" onsubmit="event.preventDefault()"><input autocomplete=cc-name>
<input autocomplete=cc-number><input autocomplete=cc-exp placeholder="MM/YY"><input autocomplete=cc-csc></form>"""
SPLIT = """<form><input name=cardholder><input name=card_number><select name=exp_month>
%s</select><input name=exp_year maxlength=2><input name=cvc></form>""" % "".join(
    f"<option>{m:02}</option>" for m in range(1, 13))
NUMBER = "4242424242424242"


class Page:
    def __init__(self, browser, body):
        self.page = page = browser.new_page()
        page.set_default_timeout(10000)
        page.add_init_script("""window.messages = [];
            window.ipc = {postMessage: s => messages.push(JSON.parse(s.split('__FLOE_FORM__:')[1]))};
        """ + DETECT)
        page.route("**/*", lambda r: r.fulfill(content_type="text/html", body=body))
        page.goto(SITE)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.page.close()

    def said(self):
        """Every message so far, without site and key."""
        return [m[2:] for m in self.page.evaluate("messages")]

    def call(self, name, *args):
        name = f".{name}" if name else ""
        return self.page.evaluate(f"a => window[messages[0][1]]{name}(...a)", list(args))

    def values(self):
        return self.page.evaluate("Array.from(document.forms[0].elements, n => n.value)")


def login_menu(browser):
    with Page(browser, LOGIN) as p:
        user = p.page.locator("input").first
        user.click()
        kind, name, secret, hint, more = p.said()[0]
        assert (kind, name, secret, hint) == ("focus", "", "", "")
        assert more["actions"] == [SITE + "in"] and more["form"] == 1
        box = user.bounding_box()
        assert all(abs(a - b) <= 1 for a, b in zip(more["at"], [box[k] for k in ("x", "y", "width", "height")]))
        user.press_sequentially("al")
        user.press("ArrowDown")
        assert [m[:3] for m in p.said()[1:]] == [["type", "a", ""], ["type", "al", ""], ["down", "", ""]]
        # What goes into another field is never told, not even that it was.
        p.page.locator("[type=password]").press_sequentially("s3")
        assert "s3" not in str(p.said()) and [m[0] for m in p.said()].count("type") == 2
        assert p.page.evaluate("window[messages[0][1]].look()") is None


def scrolled_away(browser):
    with Page(browser, LOGIN) as p:
        p.page.locator("input").first.click()
        p.page.mouse.wheel(0, 300)
        p.page.wait_for_function("messages.length > 1")
        assert p.said()[1][0] == "dismiss"
        assert p.call("", "alice", "synthetic", 1) is False
        assert p.values()[:2] == ["", ""]


def login_fill(browser):
    with Page(browser, LOGIN) as p:
        p.page.locator("input").first.click()
        form = p.call("look")["form"]
        assert p.call("", "alice", "synthetic", form) is True
        assert p.values()[:2] == ["alice", "synthetic"]
        assert p.call("", "bob", "again", form) is False, "one fill for one choice"
        assert p.values()[:2] == ["alice", "synthetic"]
    # Another form, another destination or another field, and nothing goes in.
    for change in ("document.forms[0].action = 'https://child.test/'",
                   "document.forms[0].insertAdjacentHTML('beforeend', '<input name=more>')",
                   "document.forms[0].innerHTML = document.forms[0].innerHTML",
                   "document.querySelector('[type=password]').name = 'q'"):
        with Page(browser, LOGIN) as p:
            p.page.locator("input").first.click()
            form = p.call("look")["form"]
            p.page.evaluate(change)
            assert p.call("", "alice", "synthetic", form) is False, change
            assert "synthetic" not in p.values(), change
    # The page answers the name by changing where the form goes.
    with Page(browser, LOGIN) as p:
        p.page.evaluate("void (document.querySelector('input').oninput = () => { document.forms[0].action = 'https://child.test/' })")
        p.page.locator("input").first.click()
        assert p.call("", "alice", "synthetic", p.call("look")["form"]) is False
        assert p.values()[1] == ""


def submissions(browser):
    with Page(browser, LOGIN) as p:
        p.page.locator("input").first.fill("alice")
        p.page.locator("[type=password]").fill("synthetic")
        p.page.locator("button").click()
        kind, name, secret, _, more = p.said()[-1]
        assert (kind, name, secret) == ("save", "alice", "synthetic")
        assert (more["sort"], more["old"], more["actions"]) == ("login", "", [SITE + "in"])
    change = """<form onsubmit="event.preventDefault()"><input type=password autocomplete=current-password>
        <input type=password autocomplete=new-password><input type=password autocomplete=new-password><button>Go</button></form>"""
    with Page(browser, change) as p:
        fields = p.page.locator("input")
        for i, value in enumerate(["old one", "new one", "new one"]):
            fields.nth(i).fill(value)
        p.page.locator("button").click()
        assert p.said()[-1][0::2][:2] == ["save", "new one"]
        assert (p.said()[-1][4]["sort"], p.said()[-1][4]["old"]) == ("change", "old one")
    with Page(browser, change.replace("autocomplete=current-password", "hidden")) as p:
        for i in (1, 2):
            p.page.locator("input").nth(i).fill("new one")
        p.page.locator("button").click()
        assert p.said()[-1][4]["sort"] == "signup"


def cards(browser):
    with Page(browser, CARD) as p:
        p.page.locator("input").nth(1).click()
        assert p.said()[0][0] == "card" and p.said()[0][4]["actions"] == [SITE + "pay"]
        form = p.call("look")["form"]
        assert p.call("pay", form, "Floe Fixture", NUMBER, 4, 2040, "123") is True
        assert p.values() == ["Floe Fixture", NUMBER, "04/40", "123"]
        assert p.call("pay", form, "Floe Fixture", NUMBER, 4, 2040, "123") is False
    with Page(browser, SPLIT) as p:
        p.page.locator("[name=card_number]").click()
        assert p.said()[0][0] == "card"
        assert p.call("pay", p.call("look")["form"], "Floe Fixture", NUMBER, 11, 2040, "123") is True
        assert p.values() == ["Floe Fixture", NUMBER, "11", "40", "123"]
    with Page(browser, CARD.replace("autocomplete=cc-exp", "type=month autocomplete=cc-exp")) as p:
        p.page.locator("input").nth(1).click()
        assert p.call("pay", p.call("look")["form"], "Floe Fixture", NUMBER, 4, 2040, "123") is True
        assert p.values()[2] == "2040-04"
    # A field that will not have the date stops it before the number.
    with Page(browser, CARD) as p:
        p.page.evaluate("void (document.querySelectorAll('input')[2].oninput = e => { e.target.value = '' })")
        p.page.locator("input").nth(1).click()
        assert p.call("pay", p.call("look")["form"], "Floe Fixture", NUMBER, 4, 2040, "123") is False
        assert NUMBER not in p.values() and "123" not in p.values()
    # A login beside a card still gets its own list.
    with Page(browser, CARD.replace("<form", "<form id=both").replace("</form>",
            "<input name=email autocomplete=username><input type=password autocomplete=current-password></form>")) as p:
        p.page.locator("[name=email]").click()
        assert p.said()[0][0] == "focus"
    # Moved to another place halfway: neither the number nor the code goes in.
    with Page(browser, CARD) as p:
        p.page.evaluate("void (document.querySelector('input').oninput = () => { document.forms[0].action = 'https://child.test/' })")
        p.page.locator("input").nth(1).click()
        assert p.call("pay", p.call("look")["form"], "Floe Fixture", NUMBER, 4, 2040, "123") is False
        assert NUMBER not in p.values() and "123" not in p.values()
    # A number that is already there, a lone date and a code by text are no card to fill.
    with Page(browser, CARD) as p:
        p.page.locator("input").nth(1).fill("4")
        p.page.locator("input").nth(0).click()
        assert "card" not in [m[0] for m in p.said()[1:]]
    for body in ("<form><input name=exp_date><input name=name></form>", "<form><input autocomplete=one-time-code name=cvc></form>"):
        with Page(browser, body) as p:
            p.page.locator("input").first.click()
            assert "card" not in [m[0] for m in p.said()]


def afterwards(browser):
    look = lambda p: p.page.evaluate(AFTER)
    with Page(browser, LOGIN) as p:
        p.page.locator("[type=password]").fill("synthetic")
        assert look(p) == {"form": True, "said": False}
        p.page.evaluate("Object.defineProperty(document, 'readyState', {configurable: true, get: () => 'loading'}); 0")
        assert look(p) is None, "half a page says nothing"
        p.page.evaluate("delete document.readyState")
        p.page.evaluate("document.forms[0].hidden = true")
        assert look(p) == {"form": False, "said": False}
        p.page.evaluate("document.body.append('Your password has been changed.')")
        assert look(p) == {"form": False, "said": True}
        # Only pushed out of sight.
        p.page.evaluate("document.forms[0].hidden = false; document.querySelector('[type=password]').style = 'position:absolute;left:-9999px'")
        assert look(p)["form"] is False


CHECKS = [login_menu, scrolled_away, login_fill, submissions, cards, afterwards]


def run(job):
    engine, check = job
    with sync_playwright() as api:
        browser = api.chromium.launch(channel="msedge" if sys.platform == "win32" else None) if engine == "chromium" else api.webkit.launch()
        try:
            check(browser)
        except Exception:
            print("FAIL", engine, check.__name__, traceback.format_exc(limit=2))
            return False
        finally:
            browser.close()
    print("PASS", engine, check.__name__)
    return True


if __name__ == "__main__":
    engines = sys.argv[1:] or ["chromium", "webkit"]
    with ThreadPoolExecutor(6) as pool:
        sys.exit(not all(list(pool.map(run, [(e, c) for e in engines for c in CHECKS]))))
