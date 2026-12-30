"""Windows after cargo build: uv run --with websocket-client --with psutil python tests/plain_http.py [--exe path]
macOS: python3 tests/plain_http.py

Sites without https open in the real app, over http, and only then. Everything is
asked for over https first. The sites are stand-ins on this computer that floe
takes for remote ones. Needs openssl for a certificate that nobody trusts.
"""
import argparse
import json
import os
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAC = sys.platform == "darwin"
# floe trusts only localhost, 127.0.0.1 and [::1]. These are here as well.
HOST = "old.localhost" if MAC else "127.0.0.2"
BIND = "127.0.0.1" if MAC else "127.0.0.2"
FORM = "document.body.insertAdjacentHTML('beforeend', `<form method=post action='%s'><input name=secret value=private></form>`); document.forms[0].submit()"
WAYS = ("talk", "reset", "mute", "cert", "files")


class Old:
    """Answers http, and spoils https in its own way."""

    def __init__(self, way, tls=None, port=0, bind=BIND, host=HOST):
        self.way, self.tls, self.hits, self.secure = way, tls, [], 0
        first = socket.create_server((bind, port), backlog=64)
        self.port = first.getsockname()[1]
        self.sockets = [first]
        if MAC:
            self.sockets.append(socket.create_server(("::1", self.port), family=socket.AF_INET6, backlog=64))
        self.root = f"http://{host}" + (f":{self.port}" if self.port != 80 else "")
        for each in self.sockets:
            threading.Thread(target=self.serve, args=(each,), daemon=True).start()

    def serve(self, listening):
        while True:
            try:
                threading.Thread(target=self.answer, args=(listening.accept()[0],), daemon=True).start()
            except OSError:
                return

    def answer(self, link):
        try:
            with link:
                link.settimeout(60)
                if link.recv(1, socket.MSG_PEEK) == b"\x16":
                    self.secure += 1
                    if self.way == "reset":
                        link.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, b"\x01\x00\x00\x00" if os.name == "nt" else b"\x01\0\0\0\0\0\0\0")
                        return
                    if self.way == "mute":
                        return time.sleep(60)
                    if self.way == "cert":
                        with self.tls.wrap_socket(link, server_side=True) as safe:
                            return self.page(safe, True)
                    return link.sendall(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n")
                self.page(link)
        except OSError:
            pass

    def page(self, link, secure=False):
        head = b""
        while b"\r\n\r\n" not in head:
            if not (more := link.recv(4096)):
                return
            head += more
        method, path, _ = head.split(b"\r\n")[0].decode().split(" ", 2)
        if path != "/favicon.ico":
            self.hits.append(("https " if secure else "") + f"{method} {path}")
        kind, code, extra = "text/html", "200 OK", ""
        if path == "/more.js":
            kind, body = "text/javascript", "document.title += ' and more'"
        elif path == "/away":
            code, body, extra = "302 Found", "", f"Location: {self.next}\r\n"
        else:
            body = f"<title>Old</title><body>OLD {path}<script src='{self.files}/more.js'></script><iframe src='{self.files}/frame'></iframe>"
        data = body.encode()
        link.sendall(f"HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nCache-Control: no-store\r\n{extra}Content-Length: {len(data)}\r\nConnection: close\r\n\r\n".encode() + data)

    files = next = ""


def certificate(folder):
    """Made here and thrown away. Nobody trusts it."""
    key, cert = folder / "key.pem", folder / "cert.pem"
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", "/CN=other.test",
                    "-keyout", str(key), "-out", str(cert)], check=True, capture_output=True,
                   env=dict(os.environ, MSYS_NO_PATHCONV="1", MSYS2_ARG_CONV_EXCL="*"))
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.load_cert_chain(cert, key)
    return tls


def mac(old, root):
    build = subprocess.check_output(["cargo", "test", "--locked", "--test", "mac_pages",
                                     "--no-run", "--message-format=json"], cwd=ROOT)
    exe = next(item["executable"] for item in map(json.loads, build.splitlines())
               if item.get("reason") == "compiler-artifact" and item.get("executable")
               and item["target"]["name"] == "mac_pages")
    env = dict(os.environ, HOME=str(root), CFFIXED_USER_HOME=str(root), FLOE_DOWNLOADS=str(root))
    link, form, tab, away = fresh = [Old("talk") for _ in range(4)]
    for site in fresh:
        site.files = old["files"].root
    away.next = f"{link.root}/end"
    here = Old("talk", host="127.0.0.1")
    here.files = old["files"].root + "/here"
    slow = later, twice, shut = [Old("mute") for _ in range(3)]
    for site in slow:
        site.files = old["files"].root
    sites = [old[way] for way in WAYS] + fresh + [here, *slow]
    done = subprocess.run([exe, "--plain-http"] + [site.root for site in sites], env=env, timeout=200)
    assert done.returncode == 0, "a page did not come"
    for site in sites:
        assert site.secure or site in (old["files"], form, here), (site.way, "was not asked for https")
        assert not any("leak" in hit or "https" in hit for hit in site.hits), site.hits
        assert site is link or not any("POST" in hit for hit in site.hits), site.hits
    assert old["talk"].hits == ["GET /a%20b?q=1&r=", "GET /again"], old["talk"].hits
    assert old["cert"].hits == ["GET /typed"], old["cert"].hits
    assert link.hits == ["GET /linked", "GET /end", "POST /sent"] and form.hits == [], (link.hits, form.hits)
    assert later.hits == [] and shut.hits == [] and twice.hits == ["GET /two"], (later.hits, shut.hits, twice.hits)
    assert old["files"].hits.count("GET /frame"), "a frame of the same kind"
    assert here.hits and not any("/here" in hit for hit in old["files"].hits), old["files"].hits


def windows(exe, old, root):
    import websocket

    sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "tests")]
    from perf import App, wait_for
    from startup import forget_key

    def seen():
        """The document that can be seen, as the engine has it."""
        with urllib.request.urlopen(f"http://127.0.0.1:{app.port}/json/list", timeout=2) as f:
            for target in json.load(f):
                if target["type"] != "page" or target["title"] == "floe" or target["url"].startswith("data:"):
                    continue
                try:
                    ws = websocket.create_connection(target["webSocketDebuggerUrl"], suppress_origin=True, timeout=5)
                except websocket.WebSocketException:
                    continue
                try:
                    ws.send(json.dumps({"id": 1, "method": "Runtime.evaluate", "params": {"returnByValue": True, "userGesture": True,
                                        "expression": "JSON.stringify([location.href, document.title, document.body?.innerText.trim() || '', document.visibilityState])"}}))
                    while (reply := json.loads(ws.recv())).get("id") != 1:
                        pass
                    href, title, text, visible = json.loads(reply["result"]["result"]["value"])
                    if visible == "visible":
                        return [href, title, text, target["webSocketDebuggerUrl"]]
                except websocket.WebSocketConnectionClosedException:
                    continue  # its tab was closed just now
                finally:
                    ws.close()
        return ["", "", "", ""]

    def script(code):
        ws = websocket.create_connection(seen()[3], suppress_origin=True, timeout=5)
        ws.send(json.dumps({"id": 1, "method": "Runtime.evaluate", "params": {"expression": code, "userGesture": True}}))
        ws.recv()
        ws.close()

    def go(url):
        app.js(f"send({{go:{json.dumps(url)}}})")

    def said():
        return json.loads(app.js("JSON.stringify([active().url, address.value, !$('insecure').hidden])"))

    def opens(name, url, text, plain=True, title="Old and more", patience=10):
        try:
            wait_for(lambda: said() == [url, url, plain] and seen()[0] == url and seen()[1] == title and text in seen()[2], patience)
            print("PASS", name, flush=True)
        except TimeoutError:
            raise SystemExit(f"FAIL {name}: {said()} {seen()[:3]} {app.lines[-6:]}")

    # A fresh floe that is started for a link shows that, and keeps the tour for later.
    talk, reset, mute, cert, files = (old[way] for way in WAYS)
    app = App(str(exe), root, f"{talk.root}/a%20b?q=1&r=#part", setup=True)
    try:
        app.attach()
        opens("the first launch, for a site that has no https", f"{talk.root}/a%20b?q=1&r=#part", "OLD /a%20b?q=1&r=")
        assert talk.secure and talk.hits[0] == "GET /a%20b?q=1&r=", talk.hits
        assert app.js("!state.setup && !document.querySelector('#tour') && prefs.onboarded === false")
        assert files.hits.count("GET /frame"), "a frame of the same kind"
        tries = talk.secure
        go(f"{talk.root}/again")
        opens("the site is known now", f"{talk.root}/again", "OLD /again")
        assert talk.secure == tries, "it was asked for https again"
        app.js("$('insecure').click()")
        app.check("$('message').textContent.includes('no secure connection')")

        start = time.time()
        go(f"{reset.root}/")
        opens("https is broken off", f"{reset.root}/", "OLD /")
        go(mute.root)
        opens("https is never answered", f"{mute.root}/", "OLD /", patience=14)
        assert mute.secure, "https was not tried"
        print(f"     {time.time() - start:.1f} s for both")
        # Bare, as most people type it.
        go(cert.root.removeprefix("http://") + "/typed")
        opens("a certificate for another site, address without a scheme", f"{cert.root}/typed", "OLD /typed")

        # Somebody who asks for https gets that or nothing.
        before = len(cert.hits)
        go(cert.root.replace("http:", "https:") + "/safe")
        time.sleep(6)
        # The engine drops the request, so the page before it is still there.
        assert cert.hits[before:] == [] and "/safe" not in seen()[2] and said()[0] == seen()[0], (cert.hits[before:], seen()[:3], said())
        assert app.js("!active().loading"), "it is over"
        print("PASS an https address stays one")
        go("http://nobody.invalid/")
        time.sleep(6)
        assert said()[0].startswith("https://nobody.invalid") and not said()[2], said()
        print("PASS a name that is not known says nothing about https")

        # From a page: a link, a form, a new tab, and a script.
        fresh = [Old("talk") for _ in range(4)]
        for site in fresh:
            site.files = files.root
        link, form, tab, away = fresh
        go(f"{talk.root}/start")
        opens("back on a page", f"{talk.root}/start", "OLD /start")
        script(FORM % f"{form.root}/sent")
        time.sleep(2)
        assert form.hits == [] and seen()[0] == f"{talk.root}/start", (form.hits, seen()[:2])
        print("PASS a form is not sent to a site that was never asked for https")
        script(f"const a = document.createElement('a'); a.href = '{link.root}/linked'; document.body.append(a); a.click()")
        opens("a link in a page", f"{link.root}/linked", "OLD /linked")
        assert link.secure and set(link.hits) == {"GET /linked"}, link.hits
        tabs = app.js("state.tabs.length")
        script(f"const b = document.createElement('a'); b.href = '{tab.root}/tab'; b.target = '_blank'; document.body.append(b); b.click()")
        opens("a link that opens a tab", f"{tab.root}/tab", "OLD /tab")
        assert app.js("state.tabs.length") == tabs + 1 and tab.secure, (tabs, tab.secure)
        away.next = f"{link.root}/end"
        go(f"{away.root}/away")
        opens("a redirect between two of them", f"{link.root}/end", "OLD /end")

        # A form of such a site still works on that site.
        script(FORM % f"{link.root}/sent")
        opens("a form of a site without https", f"{link.root}/sent", "OLD /sent")
        assert link.hits[-1] == "POST /sent", link.hits

        # Nobody else can say that a site has no https, or bring an old address back.
        later, twice, shut = slow = [Old("mute") for _ in range(3)]
        for site in slow:
            site.files = files.root
        tabs = app.js("state.tabs.length")
        app.js("send('new')")
        wait_for(lambda: app.js("state.tabs.length") == tabs + 1, 5)
        go(shut.root)
        wait_for(lambda: shut.secure, 5)
        app.js("send({close: state.active})")
        wait_for(lambda: app.js("state.tabs.length") == tabs and seen()[1] == "Old and more", 5)
        app.js("send('restore')")
        opens("a tab that was closed too soon is opened again", f"{shut.root}/", "OLD /", patience=14)
        shut.hits.clear()
        go(f"{later.root}/first")
        wait_for(lambda: later.secure, 5)
        script(f"location.href = '{later.root.replace('http:', 'https:')}/next'")
        time.sleep(7)
        assert later.hits == [] and shut.hits == [], (later.hits, shut.hits)
        print("PASS neither a tab that was closed nor an address that was left comes back over http")
        go(f"{link.root}/end")
        opens("back on a page again", f"{link.root}/end", "OLD /end")
        for path in ("one", "two"):
            script(f"location.href = '{twice.root}/{path}'")
            time.sleep(1)
        assert twice.hits == [], twice.hits
        opens("a page asks twice, and https is still tried", f"{twice.root}/two", "OLD /two", patience=14)
        # The engine may ask again for the same if a connection breaks off.
        assert set(twice.hits) == {"GET /two"}, twice.hits

        # A page of this computer keeps out what comes in cleartext from elsewhere.
        here = Old("talk", bind="127.0.0.1", host="127.0.0.1")
        here.files = files.root
        count = len(files.hits)
        go(f"{here.root}/")
        opens("a page of this computer", f"{here.root}/", "OLD /", plain=False, title="Old")
        time.sleep(1)
        assert files.hits[count:] == [], files.hits[count:]
        print("PASS other pages bring nothing over http")
        sent = len(link.hits)
        script(FORM % f"{link.root}/leak")
        time.sleep(2)
        assert link.hits[sent:] == [] and seen()[0] == f"{here.root}/", (link.hits, seen()[:2])
        print("PASS other pages send no form over http, not even to a site that is known")
        try:
            usual = Old("talk", port=80)
        except OSError:
            print("SKIP the usual port, which is taken")
        else:
            usual.files = files.root
            go(HOST)
            opens("nobody listens for https", f"http://{HOST}/", "OLD /", patience=14)
        assert not app.errors, app.errors[:1]
    finally:
        app.proc.kill()
        app.proc.wait()
        forget_key(root)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", default=Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "debug/floe.exe")
    exe = Path(parser.parse_args().exe).resolve()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        folder = Path(folder)
        tls = certificate(folder)
        old = {way: Old(way, tls) for way in WAYS}
        for site in old.values():
            site.files = old["files"].root
        (root := folder / "home").mkdir()
        mac(old, root) if MAC else windows(exe, old, root)
    print("PASS sites without https open, and nothing else goes over http")
