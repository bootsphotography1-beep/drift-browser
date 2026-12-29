"""Windows: uv run --with psutil --with websocket-client python tools/rapid_search.py EXE [BASELINE] --runs 3"""

import argparse
import http.server
import json
import sqlite3
import subprocess
import uuid
import tempfile
import threading
import time
from collections import defaultdict
from pathlib import Path

from perf import App, Fixture, key, search_palette, sealed, summary


class Results(Fixture):
    def do_GET(self):
        if not self.path.startswith("/fixture?q="):
            return super().do_GET()
        number = int(self.path.split("=")[1])
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(
            f"<title>Result {number}</title><h1>Result {number}</h1>".encode()
        )


def seed(folder):
    folder.mkdir()
    pages = [
        {
            "value": f"https://research.test/results/{i}/article",
            "title": f"Research paper {i} on rapid search and indexing",
            "visits": i % 30 + 1,
            "last": int(time.time()) - 37 * i,
        }
        for i in range(1500)
    ]
    terms = [
        dict(p, value=f"research paper {i}", title="")
        for i, p in enumerate(pages[:250])
    ]
    (folder / "history.json").write_text(
        json.dumps({"pages": pages, "searches": terms})
    )
    pins = [{"url": p["value"], "title": p["title"]} for p in pages[:200]]
    personal = {"name": "Personal", "color": "indigo", "profile": None, "pins": pins}
    (folder / "pins.json").write_text(json.dumps([personal]))
    db = sqlite3.connect(folder / "imports-personal.sqlite")
    with db:
        db.execute("CREATE TABLE history(url TEXT UNIQUE, title TEXT)")
        db.executemany(
            "INSERT INTO history VALUES(?,?)",
            ((f"https://archive.test/{i}", f"Archive {i}") for i in range(50000)),
        )
    db.close()


# Use real chrome input handlers, IPC and DOM. Measure completion of the last
# edit in each burst separately from the total number of host replies.
TYPE = """
(async () => {
  const field = document.activeElement, times = [], costs = [];
  const receive = window.receiveSuggestions;
  let done;
  window.receiveSuggestions = (id, hits) => {
    const start = performance.now();
    receive(id, hits);
    costs.push(performance.now() - start);
    if (id === revision && rows.length) done();
  };
  const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
  for (let i = 0; i < 10; i++) {
    field.value = "";
    let start;
    for (const ch of "research paper") {
      if (field.value) await pause(12);
      field.value += ch;
      start = performance.now();
      const reply = new Promise(resolve => done = resolve);
      field.dispatchEvent(new Event("input", {bubbles:true}));
      if (field.value === "research paper") {
        await Promise.race([reply, pause(1000)]);
        if (!rows.some(r => r[3]?.startsWith("https://research.test/"))) throw Error("missing hit");
        times.push(performance.now() - start);
      }
    }
    await pause(60);
  }
  window.receiveSuggestions = receive;
  return {times, costs};
})()
"""


def typing(app, name, samples):
    data = app.js(TYPE)
    samples[f"{name} last input to results ms"].extend(data["times"])
    samples[f"{name} reply handler ms"].extend(data["costs"])


def run(exe, root, url, samples):
    seed(root / "floe")
    app = App(exe, root, url)
    try:
        app.attach()
        app.check(
            "active().title==='Local fixture' && !active().loading && floeCurve.resting"
        )
        app.check("state.tabs.filter(t=>t.pinned).length===200")
        app.js('openBar("url")')
        typing(app, "address", samples)
        replies = app.js("""(async () => {
          const receive = window.receiveSuggestions;
          let count = 0;
          window.receiveSuggestions = (...args) => { count++; receive(...args); };
          for (let i = 0; i < 32; i++) {
            address.value = "research paper " + i;
            address.dispatchEvent(new Event("input", {bubbles:true}));
          }
          await new Promise(resolve => setTimeout(resolve, 350));
          window.receiveSuggestions = receive;
          if (rows.at(-1)?.[1].go !== "research paper 31") throw Error("stale reply");
          return count;
        })()""")
        samples["replies to 32 synchronous edits"].append(replies)
        app.js("dismiss()")
        with search_palette(app):
            app.ws.settimeout(40)
            typing(app, "palette", samples)
            app.check("rows.length > 200 && index === 0")
            key(app, "ArrowUp", 38)
            app.check(
                "index === rows.length - 1 && $('result-' + index)?.ariaSelected === 'true'"
            )
            key(app, "ArrowDown", 40)
            app.check("index === 0 && $('result-0')?.ariaSelected === 'true'")
            app.js("address.select()")
            app.rpc("Input.insertText", text="archive 49999")
            app.check("rows.some(r=>r[1].go==='https://archive.test/49999')")
            app.js("finish()")
        time.sleep(0.4)
        app.js("""const renderCosts = [], originalRender = window.render;
          window.render = s => {
            const start = performance.now();
            originalRender(s);
            renderCosts.push(performance.now() - start);
          }""")
        loads = []
        for i in range(20):
            dest = json.dumps(f"{url}?q={i}")
            start = time.perf_counter()
            app.js(f"send({{go:{dest}}})")
            app.check(
                f"active().url==={dest} && active().title==='Result {i}' && !active().loading"
            )
            loads.append(1000 * (time.perf_counter() - start))
        samples["local navigation ms"].extend(loads)
        samples["full render ms"].extend(app.js("renderCosts"))
        assert not app.errors, app.errors[:1]
        app.close()
        if (root / "floe/profile.key-id").exists():
            for name in ("session.json", "history.json", "pins.json", "imports-personal.sqlite"):
                sealed(root / "floe" / name, url, "archive.test", "research.test")
            app = App(exe, root, None, keep=True)
            app.attach()
            app.check(f"active().url==={dest} && active().title==='Result 19'")
            app.close()
            return
        # A comparison build from before profile encryption uses plain JSON.
        session = json.loads((root / "floe/session.json").read_text())
        ws = next(w for w in session["workspaces"] if w["id"] == session["current"])
        assert (
            next(t for t in ws["tabs"] if t["id"] == ws["active"])["url"]
            == f"{url}?q=19"
        )
        saved = json.loads((root / "floe/history.json").read_text())
        assert saved["pages"][0]["value"] == f"{url}?q=19"
    finally:
        app.cleanup()
        marker = root / "floe/profile.key-id"
        if marker.exists():
            account = uuid.UUID(bytes=marker.read_bytes()[:16])
            subprocess.run(["cmdkey", f"/delete:{account}.org.floe.browser.local-profile.v1"],
                           stdout=subprocess.DEVNULL, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("builds", nargs="+", type=Path)
    parser.add_argument("--runs", type=int, default=1)
    args = parser.parse_args()
    metrics = {exe.resolve(): defaultdict(list) for exe in args.builds}
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Results) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            url = f"http://127.0.0.1:{server.server_port}/fixture"
            for i in range(args.runs):
                for exe in reversed(metrics) if i % 2 else metrics:
                    print(i + 1, exe, flush=True)
                    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
                        run(exe, Path(tmp), url, metrics[exe])
        finally:
            server.shutdown()
    for exe, samples in metrics.items():
        print(exe)
        for metric, values in samples.items():
            print(metric, summary(values))
