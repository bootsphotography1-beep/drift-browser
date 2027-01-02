<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/floe-logo-dark.png">
    <img src="assets/floe-logo.png" width="176" alt="floe">
  </picture>
</h1>

An experimental desktop browser built in Rust with [Tao](https://github.com/tauri-apps/tao) and [Wry](https://github.com/tauri-apps/wry). floe uses WKWebView on macOS and WebView2 on Windows. It ships no bundled browser engine.

**floe 0.2.0 is an early release for testing.** Install this version manually on Mac to receive future signed updates. Windows self-update is disabled.

The main window restores containers, pins, folders, splits and open URLs from a local session file. Sleeping tabs reload their URLs and may lose unsaved state. Files go to the system's Downloads folder. There are no extensions. See the [architecture and limits](docs/architecture.md).

floe encrypts its own saved tabs, pins, settings and history files on your device. **Do not open the upgraded profile with an older build.** Keep the folder and its matching Keychain or Windows Credential Manager entry together. A folder copy alone cannot restore your encrypted data. A full backup can include readable engine history, cookies, caches and site data. Protect the device with FileVault or BitLocker and encrypt backups separately. See [what floe protects](docs/security.md).

### If the local profile won't open

- Quit other copies of floe. If your credential store is locked or access was denied, unlock it and retry. A locally signed Mac build may ask for access again after an update.
- If floe cannot open a file or find its key, choose **Try Again** to recheck the originals in place, or quit to restore a backup. Only **Set Aside** on Mac or **Continue** on Windows moves files. For individual files, floe opens the rest of your profile. For a missing key or damaged key file, it sets aside the old profile and starts a new encrypted one. Starting fresh cannot decrypt old files or sign you out of websites.
- Before restoring, quit floe and preserve the entire folder, including `profile.key-id` and `quarantine`. Look in `~/Library/Application Support/floe` on Mac or `%LOCALAPPDATA%\floe` on Windows. Quarantine keeps the original bytes, so older files may contain readable data. Keep them private. Restore matching files and system credentials together. OS backup and device transfer have not been verified. A permanently lost key cannot be recreated.
- Open **Settings → Passwords & Cards** in each container. Add a vault passphrase, move earlier logins and keep an encrypted `.floevault` backup. [Recovery and device tests](docs/security/vault-recovery.md) explain how to restore and retry interrupted moves.

## Run

Install [stable Rust](https://rustup.rs/) and the native build tools for your platform.

- **macOS** requires the Xcode command line tools. WebKit ships with macOS.
- **Windows** requires the WebView2 Evergreen Runtime. Use the MSVC Rust toolchain with Visual Studio C++ Build Tools, or the x86-64 GNU toolchain with matching binutils. The GNU build needs an assembler, dlltool, windres and its C preprocessor on PATH. Use a matching linker for your Rust toolchain. For standalone GNU launches, copy the matching `WebView2Loader.dll` from the webview2-com-sys build output alongside the executable. Cargo supplies the native search path for `cargo run`.

```sh
cargo check --locked
cargo test --locked
cargo run --locked
```

On macOS, run `sh tools/macos-app.sh debug` and then `open target/debug/floe.app` to launch the locally signed bundle with its Dock icon. Omit `debug` for a release build under `target/release`. Set `FLOE_IDENTITY` to sign with a certificate of yours. On Windows, Cargo embeds both icon variants in `floe.exe`.

To install and register a release build, quit floe and run `sh tools/macos-app.sh release --install`. Open `/Applications/floe.app` and choose Settings → General → Default browser → Set as default, or select floe in macOS System Settings → Desktop & Dock → Default web browser. Links from other apps open in new tabs in the active workspace. Remote HTTP links upgrade to HTTPS. Local files and non-web schemes are ignored.

`sh tools/macos-dmg.sh` packs the bundle into a disk image with a drag-to-Applications window. It needs `dmgbuild` from pip and doesn't sign or notarize.

### macOS vault development

The vault uses the data protection Keychain. For a development profile, install full Xcode and sign in under Xcode → Settings → Accounts. Choose your existing development team and make sure your Apple Development certificate and private key are available in the login keychain.

From the repository root, run this once and fill in `DEVELOPMENT_TEAM` in the local copy. Keep the copy, certificates, profiles and build logs private.

```sh
cd packaging/macos
cp -n Signing.local.xcconfig.example Signing.local.xcconfig
open -e Signing.local.xcconfig
cd ../..
```

Build from Terminal on the Mac with the login keychain unlocked.

```sh
xcodebuild -project packaging/macos/floe.xcodeproj -scheme floe \
  -configuration Debug -destination 'platform=macOS' \
  -derivedDataPath "$PWD/target/xcode" -allowProvisioningUpdates build
app=target/xcode/Build/Products/Debug/floe.app
test -s "$app/Contents/embedded.provisionprofile" && codesign --verify --strict "$app"
codesign -d --entitlements :- "$app"
```

If Xcode reports an unregistered Mac, get the team's approval before adding `-allowProvisioningDeviceRegistration` to the build command. If the bundle ID belongs to another team, set a unique `PRODUCT_BUNDLE_IDENTIFIER` locally by passing it on the xcodebuild command line.

Check that the application identifier and sole Keychain group match the profile's app prefix and bundle ID. The vault requests user presence on the item itself. Touch ID needs no separate entitlement. This Debug target does not request browser passkeys. The automated vault unit tests use a synthetic store. Live checks require a signed probe with a disposable service and verified cleanup.

### Windows installer

Install [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`winget install --id JRSoftware.InnoSetup --scope user`), then run:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/release-windows.ps1 -Arch x64
```

Use `-Arch arm64` or `-Arch all` when building with MSVC Build Tools and the `aarch64-pc-windows-msvc` target (`rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc`). MSVC builds link `WebView2LoaderStatic.lib` statically; GNU builds (`x86_64-pc-windows-gnu`, selected automatically when MSVC is absent) bundle the matching `WebView2Loader.dll` beside `floe.exe`. To build both MSVC installers on native GitHub runners without local VS Build Tools, run `gh workflow run windows-release.yml --ref staging` (uploads artifacts only; never creates a release).

Installers are written to `dist/floe-<version>-windows-<arch>-setup.exe` alongside `dist/SHA256SUMS.txt`. They default to per-user install (no admin required) with a dialog option for all users, check for the Microsoft Edge WebView2 Evergreen Runtime (offering to download and run Microsoft's bootstrapper if missing), preserve `%LOCALAPPDATA%\floe` and Windows Credential Manager entries on upgrade, and ask before deleting local browsing data on uninstall (default: keep; Credential Manager entries are never removed).

Release installers are **unsigned** by default. To enable Azure Trusted Signing later, set `FLOE_AZURE_SIGNING_ENDPOINT`, `FLOE_AZURE_SIGNING_ACCOUNT`, `FLOE_AZURE_SIGNING_CERT_PROFILE`, and `FLOE_TRUSTED_SIGNING_DLIB` (plus optional `FLOE_SIGNTOOL_PATH`), or supply a custom command template containing `$f` via `FLOE_SIGN_COMMAND`.

`python tools/ink.py` paints the pictures of the wizard and of the disk image with the brush of the tour. See [packaging/windows/assets/README.md](packaging/windows/assets/README.md) for their sizes.

An optional HTTP(S) URL opens in the active tab. HTTPS is tried first, and a site without it opens over HTTP with "Not secure" in the address field. For example, run `cargo run --locked -- https://example.org/`. Set `FLOE_DIAGNOSTICS=1` to log startup, filter installation and page-load milestones without logging addresses.

### Updates

Mac builds with an update key check GitHub after startup and every four hours. **Update floe** asks for confirmation in a system dialog before downloading a signed release and installing it on exit. Windows builds use manual updates by default. See [how updates work](docs/updates.md) and [how to make a release](docs/releasing.md).

## Controls

Use ⌘ on macOS or Ctrl on Windows.

| Shortcut | Action |
| --- | --- |
| ⌘/Ctrl + K | Search commands, tabs and imported history in the centered palette |
| ⌘/Ctrl + L | Edit the address or search. Google is the default |
| ⌘/Ctrl + T / W | Open / close a tab |
| ⇧⌘T | Reopen the tab that was closed last (macOS; on Windows it is in the palette) |
| ⌘/Ctrl + R | Reload |
| ⌘/Ctrl + [ or ] | Go back or forward |
| ⌘/Ctrl + plus, minus or 0 | Zoom in, zoom out or reset the current page |
| ⌘/Ctrl + J | Open Downloads |
| ⌘/Ctrl + D | Open or exit Split View |
| ⌘/Ctrl + S | Hide or dock the sidebar. Point at the left edge to float it over the page |
| ⌘/Ctrl + , | Open Settings |
| ⌥⌘I | Open or close the inspector of the current page (macOS) |
| ↑ / ↓, Enter, Esc | Select, run or dismiss a command |

Start typing in the sidebar, New Tab or the command palette to find visited pages, previous searches and open tabs in this container. Use ↑ and ↓ to select, Tab to fill the field, Enter to open and Esc to dismiss. You can also click a result. Searches and visited addresses are saved locally, and autocomplete works offline.

On macOS the menu bar has the same actions, next to their shortcuts.

**Settings → Commands** lists keyboard shortcuts and where to find actions that use a menu. Search by name, key combination or function.

**Settings → Security** shows how a request travels from a click to a website and back, what floe does at each step and what it cannot hide. Click a step or use the arrow keys.

### Bring data into a container

In the tour, pick a detected profile and choose **Import** to bring over its available bookmarks and history, or start fresh. For individual choices, switch to the destination container and open **Settings → Import**. Select a profile, choose bookmarks or history, then choose **Import selected**.

floe checks Chrome (including Beta and Canary), Chromium, Safari, Arc, Brave, Edge, Firefox, Zen, Vivaldi, Opera and Opera GX. It also checks Orion and Dia for Chromium-format profiles. Arc’s saved sidebar appears separately when available. floe reads SQLite data from bounded copies in memory. If the source keeps changing or denies access, close it and scan again. For Safari on macOS, allow floe under **System Settings → Privacy & Security → Full Disk Access** and reopen floe, or choose an exported bookmarks HTML file.

Bookmarks become sleeping tabs in a collapsed **Imported bookmarks** folder. The command palette searches imported titles and URLs in the current container. Before import, counts show readable entries. After import, counts reflect new, distinct web addresses. Local files, scripts and URLs containing credentials are skipped.

**Passwords CSV** accepts an explicit export with URL, username and password columns. Set up the vault first. floe imports valid HTTPS logins into the encrypted vault for this container and skips existing accounts. Verify skipped rows before deleting the plaintext export.

**Settings → Passwords & Cards** lets you manage saved logins. Device verification applies to each use. A passphrase adds protection if another program can access your Windows device key. Password entry and reveal use native dialogs. Copy clears after a minute if the clipboard is unchanged. Autofill requires the exact HTTPS origin. See [how to back up and restore](docs/security/vault-recovery.md).

### The tour and browsing

Every window opens with a brief sweep of petals. Close twice to skip the closing animation. Reduced motion uses a short fade. On the first launch, a tour of five short steps leads into the browser. To skip it, type an address or a search in the field at the top. Take it again from **Replay the tour** in Settings.

One brushstroke runs through the whole tour, and each step is a part of the same painting. It starts heavy and wet. Three other lines join it where you can bring bookmarks and history from another browser. It parts into the colors of your containers, and the line of the container in front thickens as you swipe the small window. It turns dry and warm where you pick light, dark or system appearance, and the painting goes from dawn to sunset with it. At the end it closes around the sun, once you have tried the sign-in demo on Windows, or brought your sign-ins over from Safari on a Mac. The demo says that it is one, signs nothing in and never asks for a face, a finger or a PIN. Nothing is imported or created unless you pick it, and **Skip the tour** leaves at once.

Everything else is in Settings: the four places below, six Japanese inks, Side or Top tabs, the font (the system's own, Work Sans, Literata or Klee One), frosted glass or solid paper, how clear the glass is, and the search engine (Google, Bing, DuckDuckGo or Brave). With side tabs, the sidebar can float over the page, which keeps the viewport still, or make room for itself. The answer to “Heard about floe” is optional and stays on this device.

A new tab looks out on one of four places that follow the time of day: Sakura, Bamboo Mist, Alpine Snow or Coastal Tide. The scenery leans a little with the pointer, and rests when the window is hidden or loses the focus, or when the system asks for reduced motion. Choose a place in Settings, or add a picture of your own, which stays on this device. The mark in front of “New tab” follows the place, and can be set by itself or hidden.

Every tab shows the icon of its site, or a globe when the site has none. Start opens alongside Google, Wikipedia and YouTube. Those three tabs stay asleep until selected. With side tabs, click the container's name above the tab list to switch, create or edit containers. With top tabs, containers sit at the left of the strip: click one, press ← or → on it, or swipe sideways with two fingers over the strip. Click the current one for its menu. Each container has its own tabs, pins, splits and sign-ins. Personal keeps the existing profile. Additional profiles require macOS 14+ or a compatible WebView2 runtime. The menu and Settings both let you rename and recolor containers or delete an added container and its site data.

Right-click a tab to pin it as an icon or choose **Move to Saved** to keep a full-width row. Drag rows between Saved, folders and regular tabs. When Saved is empty, its heading appears above New Tab while you drag. Use Cmd+K on Mac or Ctrl+K on Windows to search for the same moves, or Shift+F10 on a focused row to open its menu.

The × closes a saved or pinned page and takes it off the list, also in a folder. **Undo** or Cmd+Shift+T on Mac puts it back in its place. On Windows, use **Reopen closed tab** in the command palette. Cmd/Ctrl+W or a middle click only unloads the page. Its row stays in place with a sleep indicator and goes back to the address where you pinned it, wherever its page went in the meantime. Select it to open that address. To pin it somewhere else, unpin it, go there and pin it again. Choose **Move to regular tabs** to keep browsing without saving the row. Icon pins can be unpinned from their menu. Deleting a pinned folder moves its tabs to Saved and offers **Undo**.

Right-click a tab, a folder or empty space in the list to create a folder. **Pin Folder** makes one that stays at the top, even with no tabs in it, and comes back after a restart. Click a folder to open or close it, and drag tabs in and out. To transfer a tab, choose **Move to … and reload**. The next visit uses the destination’s sign-ins. Drag a tab along the sidebar or the top bar to put it somewhere else, and press Esc to put it back. Drag an empty part of the navigation row to move the window.

Split View tiles pages side by side inside the floe window. Press ⌘/Ctrl + D, use the split button, choose **Split with …** in the palette, press the split button on a tab’s row, or drag a tab onto the page. A third tab splits the right side, and a fourth forms a grid. A ring marks the page that has the keyboard, and the tabs of a split sit together on one card. A new tab opens by itself. Select any tab of the split to bring it back. Drag the three dots above a page to a side of the window or onto another page to move or swap it, or click them to swap, stack, unsplit or close. The arrow keys do the same while the dots have focus. Drag the grip between pages to resize them, focus it with Tab and use the arrow keys, or double-click to center it. To leave, press ⌘/Ctrl + D again. The split button on a tab’s row takes out only that page. Its tab stays open. Closing a tab gives its place to the pages that are left.

floe keeps up to four recently hidden pages ready for five minutes when memory allows. It unloads older pages first. Loaded pins, visible panes and pages playing media stay awake. You can still close a pin to unload it. The command palette labels sleeping tabs. The [built-in blocker](assets/blocklist.txt) checks third-party ads and trackers locally. No filter updates or remote lookups are needed. The address-bar shield shows this session's blocked requests. Click it to pause or resume on the exact host. Reload to retry content already blocked. **Settings → Security** turns blocking on or off across sites. Common sign-in services are exempt. Pausing changes nothing about cleartext: an HTTPS page never loads anything over HTTP.

Passkeys use Windows Hello on Windows. On macOS they need [Apple's browser entitlement](docs/architecture.md#edit-keys-and-passkeys-on-macos), which floe does not have yet. When a page asks for a passkey, floe offers **Sign in with Safari** right under the sign-in field, which opens the page in a small Safari window in front of floe. If your default browser is another one that takes such windows itself, Safari opens instead. When you are signed in, press **Bring sign-in back to floe** on the small card. You are back in the same tab. floe takes the sign-in of that site and of no other. A sign-in that ends with the browser session cannot come back, so use a password or a code there. Passwords, your password manager and other two-factor methods work in floe as usual. A key in the address bar brings the offer back on sign-in pages, and ⌘K finds **Passkey help** on any website.

On a Mac, **Import from Safari** brings over all your sign-ins at once. It is the last question of the tour, and later **Import again** under **Settings → General → Bring sign-ins from Safari**. The first time, macOS asks you to turn on the floe switch under **Full Disk Access**. floe opens that page for you and finishes by itself once the switch is on. The sign-ins stay on your Mac. [What floe reads and why](docs/architecture.md#import-from-safari) is written down, and so is [what the switch means](docs/security.md).

## Artwork

The [official source](assets/floe-logo-source.png) supplies the brush mark, wave and lettering. The app icons follow the system appearance. The repository includes the generated files. To regenerate the original PNGs and native icons after an artwork change, install Pillow and NumPy in a Python environment and run `python3 tools/brand.py`.

Tabs, menus, the address bar and Settings use the system's typeface: SF Pro on macOS, Segoe UI on Windows. floe does not ship SF Pro, whose license does not allow that. The offline interface includes Latin subsets of Junicode (the tour and headings), a Shippori Mincho subset for the kanji, and Latin subsets of Work Sans, Literata and Klee One for the Font setting. The icons of the three starter sites in `assets/sites/` belong to their owners. The [font folder](assets/fonts/) contains their SIL Open Font Licenses.

## License

[MIT](LICENSE). Fonts, icons and Rust crates keep their own licenses, listed in [Third-party notices](THIRD-PARTY-NOTICES.md).

The sidebar uses the proportions and 15 Lucide outlines from Laris Lite by Thestudios (Figma node 1:5513, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)), adapted for browser controls. The split, maximize, menu and folder outlines come from the same [Lucide set](https://lucide.dev/). See [the icon license](assets/LUCIDE-LICENSE.txt) and [Prototype C verification](proof.md).
