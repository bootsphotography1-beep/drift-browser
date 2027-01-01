"""What src/desktop/favicon.js tells floe about the icons of a page, in real engines.

uv run --with playwright python tests/site_icons.py [name ...]

Every site here is made up and answered by the test. floe runs the script in a
world of its own (src/desktop/macos_icons.rs). Here it shares one with the page,
so that part is checked in tests/mac_pages.rs.
"""
import json
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from playwright.sync_api import sync_playwright

SCRIPT = (Path(__file__).parent.parent / "src/desktop/favicon.js").read_text(encoding="utf8")
EAR = "window.told=[];window.at=[];window.webkit={messageHandlers:{floeIcons:{postMessage:s=>{told.push(JSON.parse(s));at.push(performance.now())}}}};"


class Site:
    def __init__(self, browser, html, scheme="light"):
        self.page = browser.new_page(color_scheme=scheme)
        self.errors = []
        self.page.on("pageerror", lambda e: self.errors.append(str(e)))
        self.page.add_init_script(EAR + SCRIPT)
        self.html = html
        self.page.route("**/*", lambda r: r.fulfill(content_type="text/html", body=self.html) if r.request.is_navigation_request() else r.abort())
        self.page.goto("https://a.test/deep/page?secret=1")
        self.js = self.page.evaluate

    def told(self, count, seconds=4):
        for _ in range(seconds * 50):
            if self.js("told.length") >= count:
                break
            self.page.wait_for_timeout(20)
        told = self.js("told")
        assert len(told) == count, told
        return told

    def quiet(self, count, ms=1700):
        self.page.wait_for_timeout(ms)
        assert self.js("told.length") == count, self.js("told")

    def close(self):
        assert not self.errors, self.errors
        self.page.close()


def every_kind_of_link_is_told_with_its_whole_address(browser):
    site = Site(browser, """<!doctype html><head><base href=https://cdn.a.test/x/>
        <link rel="shortcut icon" href=/one.ico><link rel="alternate icon" type=image/png href=two.png>
        <link rel=icon type=image/svg+xml sizes=any href="logo.svg?v=2">
        <link rel=apple-touch-icon sizes=180x180 href=https://b.test/touch.png>
        <link rel=mask-icon href=/mask.svg><link rel=fluid-icon href=/fluid.png>
        <link rel=stylesheet href=/icon.css><link rel=icon></head>""")
    assert site.told(1) == [[
        ["https://cdn.a.test/one.ico", "shortcut icon", "", ""],
        ["https://cdn.a.test/x/two.png", "alternate icon", "", "image/png"],
        ["https://cdn.a.test/x/logo.svg?v=2", "icon", "any", "image/svg+xml"],
        ["https://b.test/touch.png", "apple-touch-icon", "180x180", ""],
    ]]
    site.quiet(1)
    assert site.js("floeIcons()") is True
    site.close()


def a_page_without_links_says_so_once(browser):
    site = Site(browser, "<!doctype html><title>bare</title><p>nothing")
    assert site.told(1) == [[]]
    site.js("document.head.append(document.createElement('style')); document.title = 'another'")
    site.quiet(1)
    site.close()


def an_icon_set_by_script_after_loading_is_told(browser):
    """As Gmail does, long after the page has loaded."""
    site = Site(browser, "<!doctype html><head></head><body>app")
    site.told(1)
    site.page.wait_for_timeout(400)
    site.js("{const l = document.createElement('link'); l.rel = 'icon'; l.href = '/unread-0.png'; document.head.append(l)}")
    assert site.told(2)[1] == [["https://a.test/unread-0.png", "icon", "", ""]]
    # Another address on the same link, a new link in its place, and none.
    site.js("document.querySelector('link').href = '/unread-1.png'")
    assert site.told(3)[2][0][0].endswith("/unread-1.png")
    site.js("document.querySelector('link').outerHTML = '<link rel=\"icon\" href=\"/unread-2.png\">'")
    assert site.told(4)[3][0][0].endswith("/unread-2.png")
    site.js("document.querySelector('link').remove()")
    assert site.told(5)[4] == []
    # An application may replace the head altogether.
    site.js("{const h = document.createElement('head'); h.innerHTML = '<link rel=icon href=/new-head.png>'; document.head.replaceWith(h)}")
    assert site.told(6)[5][0][0].endswith("/new-head.png")
    site.js("document.querySelector('link').href = '/still-heard.png'")
    assert site.told(7)[6][0][0].endswith("/still-heard.png")
    site.close()


def a_page_that_spins_its_icon_is_not_followed_every_time(browser):
    site = Site(browser, "<!doctype html><head><link rel=icon href=/0.png></head>")
    site.told(1)
    site.js("{let i = 0; window.spin = setInterval(() => document.querySelector('link').href = `/${++i}.png`, 10)}")
    site.page.wait_for_timeout(3000)
    site.js("clearInterval(spin)")
    count = site.js("told.length")
    assert 2 <= count <= 5, count
    site.page.wait_for_timeout(1300)
    last = site.js("document.querySelector('link').href")
    assert site.js("told.at(-1)[0][0]") == last, "the last one always arrives"
    site.close()


def the_icon_for_dark_mode_is_the_one_told(browser):
    html = """<!doctype html><head><link rel=icon href=/day.svg media="(prefers-color-scheme: light)">
        <link rel=icon href=/night.svg media="(prefers-color-scheme: dark)"></head>"""
    site = Site(browser, html, "dark")
    assert [l[0] for l in site.told(1)[0]] == ["https://a.test/night.svg"]
    site.page.emulate_media(color_scheme="light")
    assert [l[0] for l in site.told(2)[1]] == ["https://a.test/day.svg"]
    site.close()


def a_page_cannot_send_more_than_there_is_room_for(browser):
    many = "".join(f"<link rel=icon href=/{i}.png>" for i in range(50))
    site = Site(browser, f"<!doctype html><head>{many}</head>")
    told = site.told(1)[0]
    assert len(told) == 16 and told[-1][0].endswith("/49.png"), "the later ones count"
    site.close()
    huge = "A" * 700000
    site = Site(browser, f"""<!doctype html><head><link rel=icon href="data:image/png;base64,{huge}">
        <link rel=icon href="data:image/png;base64,{huge}"><link rel=icon href=/small.png></head>""")
    assert len(json.dumps(site.told(1)[0])) < 1000000
    site.close()


TESTS = [every_kind_of_link_is_told_with_its_whole_address, a_page_without_links_says_so_once,
         an_icon_set_by_script_after_loading_is_told, a_page_that_spins_its_icon_is_not_followed_every_time,
         the_icon_for_dark_mode_is_the_one_told, a_page_cannot_send_more_than_there_is_room_for]


def run(name):
    failed = 0
    with sync_playwright() as engines:
        options = {"channel": "msedge"} if name == "chromium" and sys.platform == "win32" else {}
        browser = getattr(engines, name).launch(**options)
        for test in TESTS:
            if len(sys.argv) > 1 and not any(a in test.__name__ for a in sys.argv[1:]):
                continue
            try:
                test(browser)
                print("PASS", name, test.__name__, flush=True)
            except Exception as error:
                failed += 1
                print("FAIL", name, test.__name__, "\n ", f"{type(error).__name__}: {error}"[:900])
        browser.close()
    return failed


if __name__ == "__main__":
    with ThreadPoolExecutor() as pool:
        sys.exit(min(1, sum(pool.map(run, ["chromium", "webkit"]))))
