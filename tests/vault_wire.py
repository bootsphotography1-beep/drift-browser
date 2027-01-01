"""Run with uv run --with playwright --with pynacl python tests/vault_wire.py.
Only intercepted synthetic pages. No profile or native credential access.
"""
import base64
import json
import secrets
import sys
import tempfile
from pathlib import Path

from nacl.public import Box, PrivateKey, PublicKey
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1] / "src/desktop/passwords"
SITE = "https://login.example.test"
FORM = """<form onsubmit="event.preventDefault()" action="/sign-in">
<input autocomplete=username><input type=password autocomplete=current-password>
<button>Log in</button></form>"""


def b64(data):
    return base64.b64encode(data).decode("ascii")


def check(browser):
    page = browser.new_page()
    page.set_default_timeout(7500)
    host = PrivateKey.generate()
    script = ("window.received=[];window.ipc={postMessage:s=>received.push(s)};"
              "(()=>{if(self!==top || !isSecureContext)return; const module={exports:{}};\n"
              + (ROOT / "nacl-fast.min.js").read_text("utf8") + "\n"
              + (ROOT / "wire.js").read_text("utf8") + "\n"
              + f"const wire=formWire(module.exports,'{b64(bytes(host.public_key))}');\n"
              + (ROOT / "detect.js").read_text("utf8") + "\n})();")
    page.add_init_script(script)
    page.route("**/*", lambda route: route.fulfill(content_type="text/html", body="<script>location.replace('https://other.example.test/')</script>")
               if route.request.url.endswith("/redirect") else route.fulfill(content_type="text/html", body=FORM))
    page.goto(SITE)
    page.locator("input").first.click()
    marker = "synthetic-" + secrets.token_hex(16)

    def unpack(message):
        assert marker not in message
        _, sender, nonce, body = message.split(":")
        box = Box(host, PublicKey(base64.b64decode(sender)))
        data = box.decrypt(base64.b64decode(body), base64.b64decode(nonce))
        return box, json.loads(data)

    box, focus = unpack(page.evaluate("received[0]"))
    site, key, kind, _, _, _, more = focus
    assert site == SITE and kind == "focus"

    def packet(destination=site, doc=key):
        iv = b"\x01" + secrets.token_bytes(23)
        data = json.dumps([destination, doc, "login", ["fixture", marker, more["form"]]]).encode()
        return [key, b64(iv), b64(box.encrypt(data, iv).ciphertext)]

    call = "([key, iv, body])=>window[key]?.(iv,body) || false"
    assert not page.evaluate(call, packet("https://other.example.test"))
    assert not page.evaluate(call, packet(doc=key + "x"))
    valid = packet()
    assert marker not in json.dumps(valid)
    assert page.evaluate(call, valid)
    assert page.locator("[type=password]").input_value() == marker
    page.locator("[type=password]").fill(marker + "-edit")
    page.locator("button").click()
    saves = [m for m in map(lambda s: unpack(s)[1], page.evaluate("received")) if m[2] == "save"]
    assert saves and saves[-1][4] == marker + "-edit"
    page.goto(SITE + "/redirect")
    page.wait_for_url("https://other.example.test/")
    page.locator("input").first.click()
    assert not page.evaluate(call, valid)
    assert page.locator("[type=password]").input_value() == ""
    # A same-origin replacement has a fresh receiver too.
    page.goto(SITE)
    page.locator("input").first.click()
    assert not page.evaluate(call, valid)
    assert page.locator("[type=password]").input_value() == ""
    page.evaluate("document.body.innerHTML = '<form><input autocomplete=username></form>'; received.length=0")
    page.locator("input").click()
    box, focus = next((b, d) for b, d in map(unpack, page.evaluate("received")) if d[2] == "account")
    site, key, kind, _, _, _, more = focus
    assert kind == "account"
    iv = b"\x01" + secrets.token_bytes(23)
    data = json.dumps([site, key, "login", ["fixture", None, more["form"]]]).encode()
    assert page.evaluate(call, [key, b64(iv), b64(box.encrypt(data, iv).ciphertext)])
    assert page.locator("input").input_value() == "fixture"
    page.close()
    return marker


with sync_playwright() as api:
    for engine in (api.chromium, api.webkit):
        opts = {"channel": "msedge"} if sys.platform == "win32" and engine == api.chromium else {}
        with tempfile.TemporaryDirectory(prefix="floe-wire-") as profile:
            with engine.launch_persistent_context(profile, **opts) as context:
                marker = check(context)
            files = [path for path in Path(profile).rglob("*") if path.is_file() and not path.is_symlink()]
            needles = [marker.encode(encoding) for encoding in ("utf8", "utf-16-le")]
            for path in files:
                content = path.read_bytes()
                assert not any(needle in content for needle in needles), "raw marker in disposable engine profile"
            print(engine.name, len(files), "disposable profile files scanned, UTF-8 and UTF-16LE")
            print(engine.name, "PASS encrypted submit and fill, wrong origin/document, redirects, name-only delivery, 0 raw markers")
