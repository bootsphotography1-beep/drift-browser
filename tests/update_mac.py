"""One floe becomes the next one, in the real Mac app. tools/macos-update-test.sh builds
what this needs and runs it. Everything happens in the folder that it is given.

The apps are signed with a certificate that the script has made for this run, because
the key of a developer is in a Keychain that a test has no business with. The script
says which checks of Apple are played for that, and the real ones are asked about a
notarized app by `a_notarized_floe_goes_in_and_a_changed_one_does_not`.
"""
import json
import os
import plistlib
import shutil
import signal
import subprocess
import sys
import time
import traceback
from pathlib import Path

ROOT = Path(__file__).parent.parent
sys.path.insert(0, str(ROOT / "tests"))
from update_hub import RELEASES, GitHub, Signer

ID = "org.floe.update-test"
GO = "document.querySelector('#update .does button')"


def wait_for(met, seconds=30):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        found = met()
        if found:
            return found
        time.sleep(.05)
    raise AssertionError(f"timed out after {seconds} s")


def bundle(work, app, version, identity="ours", change=None):
    """A floe.app that starts by way of `start`, signed by `identity`."""
    inside = app / "Contents"
    (inside / "MacOS").mkdir(parents=True)
    (inside / "Resources").mkdir()
    shutil.copy(work / f"floe-{version}", inside / "MacOS/floe")
    shutil.copy(work / "start", inside / "MacOS/start")
    shutil.copy(ROOT / "assets/icons/floe.icns", inside / "Resources/floe.icns")
    info = {"CFBundleName": "floe", "CFBundleDisplayName": "floe", "CFBundleIdentifier": ID, "CFBundleExecutable": "start",
            "CFBundleIconFile": "floe.icns", "CFBundlePackageType": "APPL", "CFBundleVersion": version,
            "CFBundleShortVersionString": version, "NSHighResolutionCapable": True,
            "NSAppTransportSecurity": {"NSAllowsArbitraryLoadsInWebContent": True}}
    info.update(change or {})
    (inside / "Info.plist").write_bytes(plistlib.dumps(info))
    for part in (inside / "MacOS/floe", app):
        key = ["--sign", "-"] if identity == "nobody" else ["--sign", (work / f"{identity}.hash").read_text().strip(), "--keychain", str(work / "test.keychain")]
        subprocess.run(["codesign", "--force", "--timestamp=none", *key, str(part)], check=True, capture_output=True)


def archive(work, base, version="0.2.0", identity="ours", change=None):
    app, packed = base / "release/floe.app", base / "floe.zip"
    bundle(work, app, version, identity, change)
    subprocess.run(["ditto", "-c", "-k", "--keepParent", str(app), str(packed)], check=True)
    shutil.rmtree(app.parent)
    return packed.read_bytes()


def hub_for(signer, packed, **more):
    return GitHub(signer, packed, target="macos-arm64", end=".zip", **more)


class Floe:
    """One installed app with a home of its own."""

    def __init__(self, work, base, hub, signer, notarized=True):
        self.base, self.app, self.ask, self.seq = base, base / "Applications/floe.app", base / "ask", 0
        self.folder = base / "home/Library/Application Support/floe"
        self.folder.mkdir(parents=True)
        self.ask.mkdir()
        (self.folder / "preferences.json").write_text(json.dumps({"onboarded": True, "sidebar_mode": "push", "glass": True}))
        shutil.copy(work / "probe.dylib", base / "probe.dylib")
        around = {"FLOE_TEST_UPDATES": hub.base, "FLOE_TEST_UPDATE_KEY": signer.public, "FLOE_ASK": self.ask, "FLOE_DIAGNOSTICS": 1}
        if notarized:
            around["FLOE_STUB_NOTARIZATION"] = 1
        (base / "surroundings").write_text("".join(f"{k}={v}\n" for k, v in around.items()))
        bundle(work, self.app, "0.1.1")
        self.pid = None

    def running(self):
        listed = subprocess.run(["ps", "-axo", "pid=,comm="], capture_output=True, text=True).stdout
        return [int(line.split(None, 1)[0]) for line in listed.splitlines() if str(self.base) in line]

    def open(self):
        # In the background, out of the way of whoever uses this Mac.
        subprocess.run(["open", "-n", "-g", str(self.app)], check=True)
        self.again()

    def again(self, seconds=60):
        """The floe that is there now, started by whoever."""
        before = self.pid
        up = wait_for(lambda: [p for p in self.ask.glob("*.up") if int(p.stem) != before], seconds)
        self.pid = int(up[0].stem)
        up[0].unlink()

    def gone(self, seconds=40):
        wait_for(lambda: self.pid not in self.running(), seconds)

    def say(self, words):
        self.seq += 1
        answer = self.ask / f"{self.seq}.json"
        waiting = self.ask / f"{self.seq}.tmp"
        waiting.write_text(words, encoding="utf8")
        waiting.rename(self.ask / f"{self.seq}.ask")
        wait_for(answer.exists, 20)
        return json.loads(answer.read_text(encoding="utf8"))[0]

    js = say

    def check(self, what, seconds=40):
        wait_for(lambda: self.say(f"!!({what})"), seconds)

    def phase(self, name, seconds=60):
        self.check(f"state.update.phase === '{name}' && floeCurve.resting", seconds)

    def press(self):
        self.say(f"{GO}.click(); 0")

    def still(self, folder, name):
        time.sleep(.6)
        assert self.say(f"picture {folder / name}.png"), "no picture"

    def version(self):
        return plistlib.loads((self.app / "Contents/Info.plist").read_bytes())["CFBundleShortVersionString"]

    def whole(self):
        """Every byte of the app, and what `codesign` says to it."""
        subprocess.run(["codesign", "--verify", "--deep", "--strict", str(self.app)], check=True, capture_output=True)
        return {str(p.relative_to(self.app)): p.read_bytes() for p in self.app.rglob("*") if p.is_file()}

    def left(self):
        folder = self.folder / "updates"
        return list(folder.iterdir()) if folder.exists() else []

    def close(self):
        for pid in self.running():
            os.kill(pid, signal.SIGKILL)


def refused(work, base, hub, signer, why, still=None, **more):
    """The button fails for the reason `why`, and nothing has changed after that."""
    floe = Floe(work, base, hub, signer, **more)
    try:
        before = floe.whole()
        floe.open()
        floe.phase("available")
        floe.press()
        floe.phase("failed")
        assert floe.js("state.update.reason") == why, floe.js("state.update.reason")
        if still:
            floe.still(work / "stills", still)
        assert not floe.left(), "something is still in the folder"
        floe.say("send('quit'); 0")
        floe.gone()
        time.sleep(1.5)
        assert floe.whole() == before and not floe.running()
    finally:
        floe.close()


def an_update_goes_in_and_the_tabs_come_back(work, base):
    signer, stills = Signer(), work / "stills"
    hub = hub_for(signer, archive(work, base), slow=8)
    pages = [hub.base + "one", hub.base + "two"]
    floe = Floe(work, base, hub, signer)
    try:
        before = floe.whole()
        floe.open()
        for url in pages:
            floe.say("send('new'); 0")
            time.sleep(.5)
            floe.say(f"send({{go: {json.dumps(url)}}}); 0")
            floe.check(f"state.tabs.some(t => t.url === {json.dumps(url)})")
        floe.say("send('new'); 0")
        floe.check("state.tabs.find(t => t.id === state.active).url === 'about:blank'")
        tabs = floe.js("state.tabs.map(t => t.url)")
        floe.phase("available")
        floe.check("document.querySelector('.update-card') && state.update.prompt && floeCurve.resting")
        floe.still(stills, "popup")
        for path, sent in hub.asked:
            if path.startswith(RELEASES):
                assert sent["User-Agent"] == "floe" and not {"Cookie", "Referer", "Authorization"} & set(sent), sent
                assert "0.1.1" not in str(sent), sent
        floe.say("document.querySelector('.update-card .no').click(); 0")
        floe.check("!document.querySelector('.update-card') && floeCurve.resting")
        floe.still(stills, "available")
        print("   menu:", [t for t in floe.say("menu") if "pdate" in t])
        floe.press()
        floe.check("state.update.phase === 'downloading' && state.update.part > .4")
        floe.still(stills, "downloading")
        floe.phase("ready")
        floe.still(stills, "ready")
        print("   menu:", [t for t in floe.say("menu") if "pdate" in t])
        assert floe.whole() == before, "it was changed while it ran"
        floe.press()
        floe.gone()
        floe.again()
        assert floe.version() == "0.2.0"
        floe.whole()
        after = floe.js("state.tabs.map(t => t.url)")
        assert after == tabs, (tabs, after)
        floe.check("document.querySelector('.update-card.note') && floeCurve.resting")
        assert "Updated to v0.2.0" in floe.js("document.querySelector('.note').innerText")
        floe.still(stills, "updated")
        wait_for(lambda: not floe.left())
        assert floe.js("state.update.phase") == "idle" and len(floe.running()) == 1
    finally:
        floe.close()


def the_next_launch_has_it_without_a_restart(work, base):
    signer = Signer()
    floe = Floe(work, base, hub_for(signer, archive(work, base)), signer)
    try:
        floe.open()
        floe.phase("available")
        floe.say("send({update: 'nextLaunch'}); 0")
        floe.phase("ready")
        assert floe.js("state.update.later") and floe.version() == "0.1.1"
        floe.say("send('quit'); 0")
        floe.gone()
        wait_for(lambda: floe.version() == "0.2.0")
        time.sleep(3)
        assert not floe.running(), "it opened by itself"
        floe.open()
        floe.check("document.querySelector('.update-card.note')")
    finally:
        floe.close()


def a_changed_download_is_refused(work, base):
    signer = Signer()
    packed = archive(work, base)
    hub = hub_for(signer, packed)
    hub.files[hub.setup] = packed[:-1] + bytes([packed[-1] ^ 1])
    refused(work, base, hub, signer, "mismatch", "error")


def an_app_of_another_team_is_refused(work, base):
    """The list and the checksum are right, and the app is from someone else."""
    signer = Signer()
    refused(work, base, hub_for(signer, archive(work, base, identity="theirs")), signer, "publisher")


def an_app_that_nobody_signed_is_refused(work, base):
    signer = Signer()
    refused(work, base, hub_for(signer, archive(work, base, identity="nobody")), signer, "publisher")


def an_app_in_another_version_than_promised_is_refused(work, base):
    """An old app under a new, signed version number."""
    signer = Signer()
    refused(work, base, hub_for(signer, archive(work, base, version="0.1.1")), signer, "mismatch")


def an_app_that_apple_has_not_notarized_is_refused(work, base):
    """The only one that asks Apple's check and gets its real answer."""
    signer = Signer()
    refused(work, base, hub_for(signer, archive(work, base)), signer, "notarization", notarized=False)


def a_release_that_is_older_or_from_someone_else_is_not_offered(work, base):
    signer = Signer()
    hub = hub_for(Signer(), b"evil")
    floe = Floe(work, base, hub, signer)
    try:
        floe.open()
        wait_for(lambda: any(path.endswith("minisig") for path, _ in hub.asked), 40)
        time.sleep(1)
        assert floe.js("state.update.phase") == "idle"
        floe.say("pick Check for Updates…")
        floe.check("document.getElementById('message').textContent.includes('signed')")
        hub.files.update(hub_for(signer, b"old", version="0.1.0").files)
        floe.say("send({update: 'menu'}); 0")
        floe.check("document.getElementById('message').textContent.includes('No newer eligible release')")
        assert floe.js("state.update.phase") == "idle"
        assert not any(path.endswith(".zip") for path, _ in hub.asked)
    finally:
        floe.close()


def a_new_app_that_does_not_open_is_taken_back(work, base):
    signer = Signer()
    packed = archive(work, base, change={"LSMinimumSystemVersion": "99.0"})
    floe = Floe(work, base, hub_for(signer, packed), signer)
    try:
        before = floe.whole()
        floe.open()
        floe.phase("available")
        floe.press()
        floe.phase("ready")
        floe.press()
        floe.gone()
        floe.again()
        assert floe.whole() == before
        # The consumed version is never offered again, even after rollback.
        wait_for(lambda: not floe.left())
        assert floe.js("state.update.phase") == "idle"
    finally:
        floe.close()


def changed_installation_is_refused(work, base):
    signer = Signer()
    floe = Floe(work, base, hub_for(signer, archive(work, base)), signer)
    try:
        floe.open()
        floe.phase("available")
        floe.press()
        floe.phase("ready")
        changed = floe.app / "Contents/Resources/changed"
        changed.write_text("changed")
        floe.press()
        floe.gone()
        time.sleep(2)
        assert changed.exists() and floe.version() == "0.1.1" and not floe.running()
    finally:
        floe.close()


def same_team_and_version_with_different_code_is_refused(work, base):
    signer = Signer()
    floe = Floe(work, base, hub_for(signer, archive(work, base)), signer)
    try:
        before = floe.whole()
        floe.open()
        floe.phase("available")
        floe.press()
        floe.phase("ready")
        staged = floe.folder / "updates/new/floe.app"
        shutil.rmtree(staged)
        bundle(work, staged, "0.2.0", change={"CFBundleDisplayName": "Other build"})
        floe.say("send('quit'); 0")
        floe.gone()
        assert floe.whole() == before
    finally:
        floe.close()


def native_cancel_does_not_arm_or_download(work, base):
    signer = Signer()
    hub = hub_for(signer, archive(work, base))
    floe = Floe(work, base, hub, signer)
    try:
        before = floe.whole()
        (floe.ask / "cancel").touch()
        floe.open()
        floe.phase("available")
        floe.press()
        wait_for((floe.ask / "confirmed").exists)
        floe.phase("available")
        floe.say("send('quit'); 0")
        floe.gone()
        assert floe.whole() == before
        assert not any(path.endswith(".zip") for path, _ in hub.asked)
        floe.open()
        wait_for(lambda: sum(path.endswith("minisig") for path, _ in hub.asked) >= 4)
        time.sleep(1)
        assert floe.js("state.update.phase") == "idle"
    finally:
        floe.close()


TESTS = [changed_installation_is_refused, same_team_and_version_with_different_code_is_refused,
         native_cancel_does_not_arm_or_download, an_update_goes_in_and_the_tabs_come_back, the_next_launch_has_it_without_a_restart, a_changed_download_is_refused,
         an_app_of_another_team_is_refused, an_app_that_nobody_signed_is_refused, an_app_in_another_version_than_promised_is_refused,
         an_app_that_apple_has_not_notarized_is_refused, a_release_that_is_older_or_from_someone_else_is_not_offered,
         a_new_app_that_does_not_open_is_taken_back]

if __name__ == "__main__":
    work, names, failed = Path(sys.argv[1]).resolve(), sys.argv[2:], 0
    (work / "stills").mkdir(exist_ok=True)
    for test in TESTS:
        if names and not any(n in test.__name__ for n in names):
            continue
        base, start = work / test.__name__[:24], time.monotonic()
        shutil.rmtree(base, ignore_errors=True)
        base.mkdir()
        try:
            test(work, base)
            print(f"PASS {test.__name__} ({time.monotonic() - start:.0f} s)", flush=True)
        except Exception:
            failed += 1
            log = base / "floe.log"
            print(f"FAIL {test.__name__}\n{traceback.format_exc()[-1500:]}\n{log.read_text()[-800:] if log.exists() else ''}", flush=True)
    sys.exit(min(1, failed))
