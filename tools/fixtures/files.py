"""Files for the download checks. Slow ones stop half way until /gate/open."""

import http.server
import io
import pathlib
import sys
import threading
import zipfile

GATE = threading.Event()
HALF = 512 * 1024


def archive():
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as z:
        z.writestr("inside.txt", "floe")
    return data.getvalue()


REPORT = b"%PDF-1.4 " + b"floe " * 4000
ZIP = archive()


def serve(handler):
    """Answer a download request. False when the path is none of ours."""
    path = handler.path
    if path.startswith("/gate/"):
        (GATE.set if path == "/gate/open" else GATE.clear)()
        reply(handler, b"", None)
    elif path == "/files":
        page = pathlib.Path(__file__).with_name("files.html").read_bytes()
        reply(handler, page, None, "text/html")
    elif path == "/get/plain":
        reply(handler, b"plain words", None, "text/plain")
    elif path == "/get/report.pdf":
        reply(handler, REPORT, "report.pdf", "application/pdf")
    elif path.endswith(".zip"):
        reply(handler, ZIP, path.split("/")[-1], "application/zip")
    elif path == "/get/sly":
        reply(handler, b"sly", "..\\..\\CON.txt")
    elif path.startswith("/get/"):
        parts(handler, path.split("/")[-1])
    else:
        return False
    return True


def headers(handler, name, kind, length):
    handler.send_response(200)
    handler.send_header("Content-Type", kind)
    handler.send_header("Cache-Control", "no-store")
    if length is not None:
        handler.send_header("Content-Length", str(length))
    if name:
        handler.send_header("Content-Disposition", f'attachment; filename="{name}"')
    handler.end_headers()


def reply(handler, data, name, kind="application/octet-stream"):
    headers(handler, name, kind, len(data))
    handler.wfile.write(data)


def parts(handler, name):
    length = None if name == "endless.bin" else 2 * HALF
    headers(handler, name, "application/octet-stream", length)
    try:
        handler.wfile.write(b"a" * HALF)
        handler.wfile.flush()
        if name != "broken.bin" and GATE.wait(60):
            handler.wfile.write(b"b" * HALF)
    except OSError:
        pass  # canceled


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if not serve(self):
            self.send_error(404)

    def log_message(self, *args):
        pass


if __name__ == "__main__":
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    port = pathlib.Path(sys.argv[1])
    port.with_suffix(".tmp").write_text(str(server.server_port))
    port.with_suffix(".tmp").rename(port)
    server.serve_forever()
