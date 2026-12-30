#!/bin/sh
# Drive the sign-in popups, edit keys and pictures of a debug build on macOS 14+,
# with its own profile and clipboard. "pictures" runs only that part.
# "live" also asks Google and Apple whether they accept the browser. It signs
# in nowhere. "audio" closes tabs that play a tone and looks for what is left.
# "passkeys" checks the offer of Safari, also on the public OpenAI login origin, in an ad hoc build.
# macos-keystrokes.sh runs its own probe through this.
set -eu
cd "$(dirname "$0")/.."
[ -n "${FLOE_EXE:-}" ] || cargo build --locked
probe=$(mktemp -d)
server=
trap 'kill $server 2>/dev/null || true; wait 2>/dev/null; rm -rf "$probe"' EXIT
clang -dynamiclib -fobjc-arc -framework AppKit -framework WebKit -framework Security \
    "${PROBE:-tools/macos-popups.m}" -o "$probe/popups.dylib"
python3 - "$probe/port" <<'PY' &
import http.server, pathlib, sys
class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        page = pathlib.Path("tools/fixtures") / (self.path[1:].split("?")[0] + ".html")
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        if self.path.startswith("/login/"):
            self.send_header("Set-Cookie", f"user={self.path[7:]}; Path=/; Max-Age=3600")
        self.end_headers()
        self.wfile.write(page.read_bytes() if page.is_file() else b"<title>Plain</title>")
    def log_message(self, *args):
        pass
server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
port = pathlib.Path(sys.argv[1])
port.with_suffix(".tmp").write_text(str(server.server_port))
port.with_suffix(".tmp").rename(port)
server.serve_forever()
PY
server=$!
for _ in 1 2 3 4 5 6 7 8 9 10; do [ -f "$probe/port" ] && break; sleep .2; done
settings="$probe/Library/Application Support/floe"
mkdir -p "$settings"
echo '{"onboarded":true,"sidebar_mode":"push","glass":true}' > "$settings/preferences.json"
HOME="$probe" CFFIXED_USER_HOME="$probe" DYLD_INSERT_LIBRARIES="$probe/popups.dylib" \
    FLOE_PORT="$(cat "$probe/port")" FLOE_LIVE="${1:-}" "${FLOE_EXE:-${CARGO_TARGET_DIR:-target}/debug/floe}"
