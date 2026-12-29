"""Write THIRD-PARTY-NOTICES.md from Cargo.lock: python tools/notices.py [--check]

It lists the crates that `cargo metadata` resolves for the systems floe is made
for, with one copy of each license text. Run it after a change to Cargo.lock.
"""
import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-gnu", "x86_64-pc-windows-msvc")
FILE = re.compile(r"(?i)^(licen[cs]e|copying|unlicense|notice|copyright)")
# Where a crate leaves the choice, the first of these that it offers is used.
ORDER = ("MIT", "ISC", "BSD-3-Clause", "Zlib", "Apache-2.0")
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""
HEAD = """# Third-party notices

floe is [MIT licensed](LICENSE). It is built with the work of others, which keeps its own licenses.

## Artwork, fonts and icons

- **Icons:** [Lucide](https://lucide.dev/), ISC, with parts from Feather, MIT. See [assets/LUCIDE-LICENSE.txt](assets/LUCIDE-LICENSE.txt).
- **Sidebar proportions and icon selection:** adapted from Laris Lite by Thestudios (Figma node 1:5513), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
- **Fonts:** Latin subsets of Junicode, Work Sans, Literata and Klee One, and a Shippori Mincho subset, all under the SIL Open Font License 1.1. Each license is in [assets/fonts](assets/fonts/).
- **Starter site icons** in `assets/sites` are trademarks of their owners (Google, Wikimedia Foundation and YouTube). They only identify those sites and are not covered by floe's license.

## Components inside the crates

- **SQLite**, bundled by `libsqlite3-sys`, is in the [public domain](https://www.sqlite.org/copyright.html).
- **WebView2Loader**, bundled by `webview2-com-sys` for Windows, is © Microsoft Corporation and comes from the [WebView2 SDK](https://www.nuget.org/packages/Microsoft.Web.WebView2) under its license.

WKWebView and the WebView2 Runtime belong to the operating system. floe does not ship them.

## Rust crates

{count} crates from [crates.io](https://crates.io/), as locked in `Cargo.lock`, for macOS and Windows. Some only take part in the build. Where a crate offers a choice, the text below is the one floe uses. The source of every crate, including those under the MPL 2.0, is at `https://crates.io/crates/NAME/VERSION`.
"""


def crates():
    found = {}
    for target in TARGETS:
        data = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target], cwd=ROOT))
        used = {node["id"] for node in data["resolve"]["nodes"]}
        found |= {p["id"]: p for p in data["packages"] if p["source"] and p["id"] in used}
    return sorted(found.values(), key=lambda p: (p["name"], [int(n) if n.isdigit() else 0 for n in re.split(r"\D", p["version"])]))


def texts(crate):
    """The license files that apply to this crate."""
    folder = Path(crate["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and FILE.match(f.name))
    offer = crate["license"] or ""
    if " AND " not in offer and len(files) > 1:
        for name in ORDER:
            key = name.split("-")[0].lower()
            if name in offer and (picked := [f for f in files if key in f.name.lower()]):
                files = picked + [f for f in files if f.name.lower().startswith("notice")]
                break
    found = [f.read_text(encoding="utf-8", errors="replace") for f in files]
    if not found and "MIT" in offer:
        by = ", ".join(re.sub(r"\s*<.*?>", "", a) for a in crate["authors"]) or f"the {crate['name']} contributors"
        found = [f"MIT License\n\nCopyright (c) {by}\n\n{MIT}"]
    return ["\n".join(line.rstrip() for line in t.replace("\r\n", "\n").strip("\ufeff\n ").split("\n")) for t in found]


def main():
    listed, shared, bare = [], defaultdict(list), []
    everything = crates()
    for crate in everything:
        name = f"{crate['name']} {crate['version']}"
        listed.append(f"| {crate['name']} | {crate['version']} | {crate['license']} |")
        found = texts(crate)
        for text in found:
            shared[text].append(name)
        if not found:
            bare.append(f"{name} ({crate['license']})")
    out = [HEAD.format(count=len(everything)), "| Crate | Version | License |\n| --- | --- | --- |\n" + "\n".join(listed) + "\n"]
    if bare:
        out.append("These crates name their license without a copy of it: " + ", ".join(bare)
                   + ". The text is the same as for the other crates under that license.\n")
    out.append("## License texts\n")
    for text, names in sorted(shared.items(), key=lambda item: (-len(item[1]), item[1])):
        fence = "~~~~"
        out.append(f"<details><summary>{', '.join(names)}</summary>\n\n{fence}text\n{text}\n{fence}\n\n</details>\n")
    result = "\n".join(out)
    target = ROOT / "THIRD-PARTY-NOTICES.md"
    if "--check" in sys.argv:
        raise SystemExit(target.read_text(encoding="utf-8") != result and "Run python tools/notices.py")
    target.write_text(result, encoding="utf-8", newline="\n")
    print(f"{len(everything)} crates, {len(shared)} texts, {len(bare)} without one: {bare}")


main()
