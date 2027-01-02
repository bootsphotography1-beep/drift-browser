"""A GitHub of our own, with one signed release. update_app.py and update_mac.py use it."""
import base64
import hashlib
import http.server
import json
import os
import threading
import time

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

RELEASES = "/bootsphotography1-beep/drift-browser/releases/"


class Signer:
    """minisign, written down once more, so floe is not only held against itself."""

    def __init__(self):
        self.key, self.id = Ed25519PrivateKey.generate(), os.urandom(8)
        raw = self.key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)
        self.public = base64.b64encode(b"Ed" + self.id + raw).decode()

    def sign(self, data):
        own = self.key.sign(hashlib.blake2b(data).digest())
        about = b"floe test"
        lines = ["untrusted comment: test", base64.b64encode(b"ED" + self.id + own).decode(),
                 "trusted comment: " + about.decode(), base64.b64encode(self.key.sign(own + about)).decode()]
        return ("\n".join(lines) + "\n").encode()


class GitHub:
    """Serves one release. `slow` is how long the setup takes."""

    def __init__(self, signer, setup, version="0.2.0", slow=0, target="windows-x64", end="-setup.exe"):
        self.slow, self.asked, self.files = slow, [], {}
        name = f"floe-{version}-{target}{end}"
        about = {"target": target, "name": name, "size": len(setup), "sha256": hashlib.sha256(setup).hexdigest()}
        listed = json.dumps({"schema": 1, "app": "org.floe.browser", "version": version, "expires": int(time.time()) + 3600, "files": [about]}).encode()
        for place in ("latest/download/", f"download/v{version}/"):
            self.files[place + "floe-update.json"] = listed
            self.files[place + "floe-update.json.minisig"] = signer.sign(listed)
        self.setup = f"download/v{version}/{name}"
        self.files[self.setup] = setup
        hub = self

        class Site(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_GET(self):
                hub.asked.append((self.path, {k.title(): v for k, v in self.headers.items()}))
                place = self.path.removeprefix(RELEASES)
                # As GitHub does it: the address of a file leads to another one.
                if place in hub.files:
                    self.send_response(302)
                    self.send_header("Location", "/asset/" + place)
                    self.end_headers()
                    return
                body = hub.files.get(self.path.removeprefix("/asset/"))
                self.send_response(200 if body else 404)
                self.send_header("Content-Length", str(len(body or b"")))
                self.end_headers()
                steps = 40 if self.path.endswith(end) and hub.slow else 1
                part = len(body or b"") // steps + 1
                try:
                    for i in range(steps):
                        self.wfile.write((body or b"")[i * part:(i + 1) * part])
                        time.sleep(hub.slow / steps)
                except OSError:
                    pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.base = f"http://127.0.0.1:{self.server.server_port}/"
