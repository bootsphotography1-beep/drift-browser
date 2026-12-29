"""Run after cargo build with python3 tests/login_flow.py. Opens two test windows
in succession, using only a temporary profile and two local origins.
"""
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from contextlib import ExitStack
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, html="", status=200, **headers):
        self.send_response(status)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        for key, value in headers.items():
            self.send_header(key, value)
        self.end_headers()
        self.wfile.write(html.encode())

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        posts.append((self.path, self.headers.get("Referer"), self.headers.get("Origin"),
                      self.headers.get("Cookie"), body))
        if self.path == "/sso":
            self.reply(status=307, Location="/mfa")
        elif self.path == "/mfa":
            self.reply(status=303, Location=site + "/callback?code=fixture-secret")
        else:
            self.reply(status=404)

    def do_GET(self):
        if self.path == "/start?private=path":
            print("UA", self.headers.get("User-Agent"))
            self.reply(f"""<!doctype html><title>Sign in</title>
                <form method=post action="{provider}/sso"><input name=state value=fixture></form>
                <script>
                localStorage.login = 'yes';
                sessionStorage.pending = 'yes';
                const open = indexedDB.open("fixture", 1);
                open.onupgradeneeded = () => open.result.createObjectStore("login");
                open.onsuccess = () => {{
                    const tx = open.result.transaction("login", "readwrite");
                    tx.objectStore("login").put("yes", "saved");
                    tx.oncomplete = () => document.forms[0].submit();
                }};
                </script>""", **{"Set-Cookie": "login=yes; Max-Age=600; Path=/; HttpOnly; SameSite=Lax"})
        elif self.path in ("/callback?code=fixture-secret", "/"):
            visits.append((self.path, self.headers.get("Cookie")))
            self.reply("""<!doctype html><title>Account</title><script>
                const open = indexedDB.open("fixture");
                open.onsuccess = () => {
                    const read = open.result.transaction("login").objectStore("login").get("saved");
                    read.onsuccess = () => fetch("/result/" + [location.pathname === "/",
                        localStorage.login, read.result, sessionStorage.pending].join("/"));
                };
                </script>""")
        elif self.path.startswith("/result/"):
            results.append((self.path, self.headers.get("Cookie")))
            self.reply()
            done.set()
        else:
            self.reply(status=404)


def close(pid):
    if sys.platform == "darwin":
        subprocess.run(["osascript", "-l", "JavaScript", "-e",
            f'ObjC.import("AppKit"); $.NSRunningApplication.runningApplicationWithProcessIdentifier({pid}).terminate'],
            check=True)
    else:
        import ctypes
        from ctypes import wintypes
        user = ctypes.windll.user32

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def visit(hwnd, _):
            owner = wintypes.DWORD()
            user.GetWindowThreadProcessId(wintypes.HWND(hwnd), ctypes.byref(owner))
            if owner.value != pid:
                return True
            title = ctypes.create_unicode_buffer(128)
            user.GetWindowTextW(wintypes.HWND(hwnd), title, 128)
            if "floe" in title.value:
                user.PostMessageW(wintypes.HWND(hwnd), 0x10, 0, 0)
            return True

        user.EnumWindows(visit, 0)


def remove_test_key():
    marker = data / "profile.key-id"
    if not marker.exists():
        return
    account = str(uuid.UUID(bytes=marker.read_bytes()[:16]))
    service = "org.floe.browser.local-profile.v1"
    command = (["security", "delete-generic-password", "-a", account, "-s", service]
               if sys.platform == "darwin" else ["cmdkey", f"/delete:{account}.{service}"])
    subprocess.run(command, stdout=subprocess.DEVNULL, check=True)


def run(*args):
    done.clear()
    child = subprocess.Popen([exe, *args], env=env)
    try:
        for _ in range(150):
            if done.wait(0.1) or child.poll() is not None:
                break
        print("Test requests", len(posts), "results", len(results), flush=True)
        assert done.is_set(), "no result from test page"
        # Allow the WebKit network process to flush the persistent cookie.
        time.sleep(3 if sys.platform == "darwin" else 1)
        for _ in range(12):
            close(child.pid)
            if sys.platform == "darwin" or child.poll() is not None:
                break
            time.sleep(0.3)
            if child.poll() is not None:
                break
        assert child.wait(timeout=10) == 0
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()
        time.sleep(1)


if __name__ == "__main__":
    posts, visits, results, done = [], [], [], threading.Event()
    servers = [ThreadingHTTPServer(("127.0.0.1", 0), Handler) for _ in range(2)]
    site = f"http://127.0.0.1:{servers[0].server_port}"
    provider = f"http://localhost:{servers[1].server_port}"
    for server in servers:
        threading.Thread(target=server.serve_forever, daemon=True).start()
    with tempfile.TemporaryDirectory() as tmp, ExitStack() as cleanup:
        root = Path(tmp)
        env = dict(os.environ, LOCALAPPDATA=tmp, APPDATA=tmp, HOME=tmp,
                   FLOE_DOWNLOADS=str(root / "Downloads"))
        build = Path("target/debug")
        if sys.platform == "darwin":
            import plistlib
            # A fake CF home can prevent the network process from writing
            # cookies. Isolate the real WebKit store by bundle ID instead.
            env.pop("CFFIXED_USER_HOME", None)
            identity = "org.floe.test." + uuid.uuid4().hex
            library = Path.home() / "Library"
            for folder in ["WebKit", "HTTPStorages", "Caches"]:
                cleanup.callback(shutil.rmtree, library / folder / identity, ignore_errors=True)
            jar = library / "HTTPStorages" / (identity + ".binarycookies")
            cleanup.callback(jar.unlink, missing_ok=True)
            data = root / "Library/Application Support/floe"
            env["HOME"] = str(Path.home())
            env["FLOE_TEST_PROFILE_DIR"] = str(data)
            bundle = root / "Test.app/Contents"
            (bundle / "MacOS").mkdir(parents=True)
            (bundle / "Info.plist").write_bytes(plistlib.dumps(dict(
                CFBundleIdentifier=identity,
                CFBundleExecutable="floe", CFBundlePackageType="APPL")))
            exe = shutil.copy(build / "floe", bundle / "MacOS")
            subprocess.run(["codesign", "-fs", "-", bundle.parent], check=True)
        elif sys.platform == "win32":
            data = root / "floe"
            exe = shutil.copy(build / "floe.exe", root)
            shutil.copy(next(build.glob("build/webview2-com-sys*/**/out/x64/WebView2Loader.dll")), root)
            for key in list(env):
                if key.startswith("WEBVIEW2_"):
                    del env[key]
        else:
            raise SystemExit("Requires macOS or Windows")
        data.mkdir(parents=True)
        cleanup.callback(remove_test_key)
        (data / "preferences.json").write_text('{"onboarded":true}')
        run(site + "/start?private=path")
        saved = (data / "session.json").read_bytes()
        assert saved.startswith(b"FLOE\x00\x01")
        assert b"fixture-secret" not in saved and site.encode() not in saved
        run()
        assert posts == [(path, site + "/", site, None, b"state=fixture") for path in ("/sso", "/mfa")]
        assert visits == [("/callback?code=fixture-secret", "login=yes"), ("/", "login=yes")], visits
        assert results == [("/result/false/yes/yes/yes", "login=yes"),
                           ("/result/true/yes/yes/", "login=yes")]
        print("PASS cross-site POST, 307, MFA, 303, callback and persistent site data after restart")
