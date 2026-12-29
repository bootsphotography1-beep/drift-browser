# floe v0.2 architecture

floe runs one Tao event loop. Rust owns tab identity, workspace selection, geometry, filtering, and the lifetime of native views. Wry calls WebView2 on Windows and WKWebView on macOS. The operating system supplies and updates the rendering engine. The app ships no Electron, Chromium or Firefox distribution. Extensions are out of scope for v1.

## Composition and trust

Each window has a local chrome view, zero to four visible page views, and one optional command view. Blank tabs use the local view. The palette is a separate native child so it can appear above all native pages without resizing them. Dismissing it hides the view. The host releases it on the first five-second idle tick after 30 seconds hidden. Local HTML, CSS and JavaScript compile into the executable. No front-end server or JavaScript package manager is required.

- The local document allows one initial navigation. WebView2 reports its in-memory HTML as a data URL. The local content security policy forbids network assets, frames, forms and base URL changes. Tab titles and labels go into text nodes. Only local documents can submit browser commands.
- Native callbacks post events to Tao. A page can report only document readiness, its arrival on screen, focus, scroll, media activity and possible edits. Treat these as untrusted hints. A report is scoped to its source tab. A hidden view cannot take focus. Remote documents never receive the local command handler.
- Navigation accepts HTTP and HTTPS without embedded credentials. On macOS a frame inside a page may also show what that page made itself (`srcdoc`, `data:` and `blob:`), as WebView2 allows. A page of its own may not, since nothing would say who made it. Explicit searches use Google unless Settings names Bing, DuckDuckGo or Brave. Typing queries only the local Rust host. Search engines receive terms on submission. A page can open a window only for a click or a key press. The engine owns certificates, site storage, process isolation and web compatibility. Each container has a dedicated persistent profile.
- The library contains state and policy modules. A workspace always has a tab. Each workspace owns one to four distinct visible tab IDs including the active tab, and any number of splits. A tab is in one split at most. Selecting a tab of a split shows the whole split, and any other tab has the window to itself. A new tab therefore opens alone and the split stays in the list as it was. Closing a tab of a split leaves the rest of it, and a split that is down to one tab is none. Closing the last tab creates a fresh blank tab. Pins affect presentation within a workspace.

### Local profile encryption

Before opening a window, floe locks the profile directory for one process and retrieves a random 256-bit master key through the native keyring backend (macOS Keychain or Windows Credential Manager). The public UUID in `profile.key-id` locates the credential. That file also contains an authenticated migration state. A busy lock or denied access offers a retry. Before loaders can apply defaults, floe authenticates each recognized store. After confirmation it moves unreadable stores into a new private `quarantine/<UUID>` folder and keeps healthy stores, including the independent pin backup. If the key is missing or the marker fails authentication, the user can quit or explicitly start fresh. floe moves its stores first and the old marker last, under the same lock. It leaves OS credentials and engine data alone. Quarantine retains original bytes, including any legacy plaintext. An I/O failure stops startup for retry. Recovery requires both the original credential and the matching profile. Do not run an older binary against an upgraded profile.

If `session.json`, `pins.json` or `preferences.json` is damaged, floe moves the file as it is into `quarantine/` beside it, starts without it and says so once. Pins come back from `pins.json` when only the session is lost, and a profile with a session does not go through the setup again. A file that cannot be reached is left alone and stops startup with a message, because it may be intact. The key marker is authenticated first, so a wrong key never counts as damage.

### A second launch

One process owns a profile. A later launch finds the lock taken, hands its link to that process and ends (`handoff.rs`). On macOS this is a socket in the profile folder with mode 0600 that also checks the user at the other end. On Windows it is a named pipe for the same user, closed to other computers, with a random name for each start in `handoff.id`. A message is one address of at most 64 KiB, or nothing. The receiver checks it like any address from the command line. If nobody answers within five seconds, the launch reports that the profile is in use.

Each binary envelope starts with `FLOE\0`, byte version 1 and a fresh 24-byte OS random nonce. RustCrypto XChaCha20-Poly1305 authenticates the payload with the magic, version and full filename as associated data. HKDF-SHA256 derives a separate key for each filename, including its container identifier. The app zeroizes master and derived key buffers. Legacy extensions stay the same.

- `session.json`, `pins.json` and their invalid-model recovery copies cover tabs, containers, splits, bookmarks and folders.
- `history*.json` contains visits and queries. `imports-*.sqlite` contains imported history. `imports-*.sqlite.logins` contains the account index and never-save list. Each SQLite image runs in memory. The last imported history remains available for cancellable searches. Snapshots of other browsers and their committed WAL frames stay in memory too.
- `preferences.json`, `shield.json`, `downloads.json`, `icons.json`, `background.image`, `canvas.id` and any legacy `canvas.json` are protected. Canvas retires its obsolete file on access. Credentials remain in their separate native entries with the existing per-operation checks.

On upgrade each file is replaced in place using a synced temporary file in the same directory. Migration authenticates previously converted files on retry. SQLite first recovers pending transactions, then the new login index is published before replacing the original combined database. Once migration finishes, normal reads require authentication. Session and history writes are coalesced on the existing worker.

This protects copied profile files. It does not prevent deletion, replay of older valid files or access by someone who can use the unlocked account. File sizes, timestamps and opaque container IDs remain visible. WebView2 and WebKit manage site storage, cookies, caches and their own browsing records. Downloaded files, other browsers, CSV exports, legacy Drift preferences, OS snapshots, swap and prior disk blocks are outside this layer. Use full-disk encryption for those risks. Atomic replacement cannot guarantee forensic erasure on SSDs or backups.

### The address of a page

The address in the bar, the tab and the session is always that of the document that can be seen. A typed address does not replace it until the engine has committed the new document. Until then the bar says "Opening…" and the tab shows that it loads. If the load fails, is called off, turns into a download or brings no content, nothing has to be put back. A tab that has shown no page yet may name the address it was sent to.

`platform::shown` is the one place that reads the address, also for saved logins, popup titles, icons and the shield. On macOS it asks for the committed address, because `WKWebView.URL` already names the next page while that is on its way. A page could otherwise start a load that never ends and have its own document shown under that address. WebView2 changes `Source` with the document, and shows its own error page under the address that failed. `Event::Stopped` only ends the loading state and names a site that could not be reached.

`python3 tests/navigation.py` on macOS, or after `cargo build` `uv run --with websocket-client --with psutil python tests/navigation.py` on Windows, checks failed, dropped, redirected, replaced, canceled and unanswered loads in the real app.

### Local autocomplete

The sidebar, New Tab and command palette share a listbox. The host checks the active workspace and tab for each request. The field discards replies from previous edits or sessions. Results match titles and URLs by exact text, prefix, substring or ordered abbreviation. Frequency and recency break ties. An open page can be selected directly from its history row.

Completed HTTP(S) visits and submitted searches are stored in encrypted JSON beside preferences. Personal uses `history.json` and isolated containers use `history-<profile UUID>.json`. Each keeps the latest 1,500 distinct URLs and 250 distinct queries. Removing a container deletes its history file.

**Clear browsing data** in Settings works on the open container, Personal included. It deletes the history, searches and imported history of floe and has the engine erase cookies, site data and cache (`ClearBrowsingDataAll`, `removeDataOfTypes`). The pages of that container are dropped first, so none can write anything back, and load again when the engine has finished or after 20 seconds. Saved passwords, tabs and other containers stay.

For Windows coverage run `uv run --with psutil --with websocket-client python tools/perf.py --autocomplete` after a release build.

### Windows opened by a page

`popup.rs` handles `window.open()`, which "Sign in with Google" and "Sign in with Apple" depend on. A popup is a small native window attached to the main one. It shares the store of its container, the browser identity, the request filter and `window.opener` with its tab. It has no address bar, so its title starts with the host. It closes on `window.close()`, with its tab, and before its container is erased. A tab that waits for a popup is not put to sleep.

- **macOS** asks for the view inside `createWebViewWithConfiguration`. `Host` is the UI delegate of every page and popup. It builds the view from the configuration WebKit passes and replaces only the content controller, whose scripts report to the tab. It passes every other delegate call on to wry, which has no `webViewDidClose:`.
- **Windows** defers `NewWindowRequested`. The event loop then builds the window in the environment and profile of the tab and hands it over with `SetNewWindow`.
- **Popup or tab.** `Features::window` decides for both systems. A window of its own is for `window.open()` with a width, a height or other popup features, as the engine reads them, and for the step of a sign-in at Google, Apple, Microsoft or GitHub that answers its opener. Everything else is a tab in the same container. Other pages of those hosts, such as Google's list of accounts, are tabs too, since they lead on to a site. WebKit handles links with `target=_blank` in the supplied configuration so the original request and the site's opener policy survive.
- **Opened tabs** keep `window.opener` when the engine permits it, so a sign-in that asks for no size still works, and `window.close()` leads back to the tab that opened them. WebKit wants the view at once and otherwise tells the page that its window was blocked. `Host` therefore makes it with an id reserved by the shell, and `Event::Opened` gives it a place on the next turn.
- **A tab without an address** (`open("")`) is shown as it is, because the page may write into it. It stays `about:blank` in the session, is not put to sleep, and takes an address when a document of its own begins to load. WebKit reports the address of the writing page for it, which is ignored.
- **`alert`, `confirm` and `prompt`** have dialogs of their own in WebView2. WebKit asks its delegate, so `dialogs.rs` shows a sheet that names the site. A question waits until its tab can be seen, one is shown at a time, and a page that asks again can be told to stop. Closing the page answers no.
- WebKit's public `WKWindowFeatures` say nothing about `popup` without a size. `_wantsPopup` does, and is only asked if it exists.

`tools/perf.py --popups` and `tools/macos-popups.sh` press the buttons of `tools/fixtures/site.html` in the real app on each system.

### Closed tabs and the mini player

Closing a tab silences its page before anything else happens: media pauses, full screen and picture in picture end, and the view is muted. The view then glides away with its card. The chrome says when it has gone, but a covered window draws no frames, so the host drops the view after 600 ms (`GLIDE`) whether or not the chrome has answered. Dropping a `Page` silences it again and loads `about:blank`, because the engine may hold on to the view.

`src/sound.rs` keeps the tabs that can be heard, in the order they began. The last one is in the mini player at the foot of the sidebar, also when its container is not shown, and it does not go to sleep. WebView2 reports sound itself. WebKit does so only through `_isPlayingAudio` and mutes only through `_setPageMuted:`, both private, so each is looked up before use. Without them the page's own events and a script stand in.

Play, pause and next go to `observe.js` as a `floe:media` event. It uses the site's own Media Session handler, then YouTube's next button, then the media element. On Windows the frames of other sites are asked as well. On macOS a script cannot reach those frames: they can be paused and muted, but not resumed or skipped. The player is not shown with tabs on top.

`tools/perf.py --sound` and `tools/macos-popups.sh audio` close playing tabs in every way and press each button.

### Downloads

`downloads.rs` in the library holds the list: safe names, free paths, states and history. `desktop/downloads.rs` holds the running native downloads and the part of each system. Links to files, the `download` attribute, `Content-Disposition: attachment`, `blob:` and `data:` all arrive there, from tabs and from popups.

- **Windows** handles `DownloadStarting`, chooses the path and hides the list of WebView2. WebView2 marks each file as one from the internet.
- **macOS** puts `FloeDownloadGate` in front of wry's navigation delegate. It takes both `didBecomeDownload` calls and forwards everything else. `FloeDownload` is the delegate of one `WKDownload`. WebKit writes to the final path, so floe removes what a canceled or failed download leaves, and sets the quarantine mark on a finished one.
- A name never leaves the folder. Separators, control characters, reserved Windows names and overlong names are changed, and a taken name gets a number, as in `file (1).pdf`.
- A download ends with its view on Windows. A closed tab or popup that still downloads is therefore kept, hidden and blank, until the file is there. Such a tab is not put to sleep. A tab that only started a download closes again.
- One page can run ten downloads at once. Deleting a container cancels its downloads. Closing floe ends all that are running, and they are listed as not finished.
- The last 50 are kept in `downloads.json` beside the preferences. The chrome asks to open, show or cancel by number. It never receives a path, and pages cannot send these commands.

The list is one slab of glass that grows out of the button in the sidebar. With tabs on top it uses the floating view of the container menu. `FLOE_DOWNLOADS` names another folder for tests. `tools/perf.py --downloads` and `tools/macos-downloads.sh` download the files of `tools/fixtures/files.py` in the real app on each system.

## Chrome and window layout

The six inks in `tokens.css` follow the saved light, dark or system appearance. The transparent chrome exposes Liquid Glass (`NSGlassEffectView`, macOS 26 and newer) or an AppKit vibrancy material on older systems, or the Windows 11 transient backdrop. On macOS `--veil` tints that glass and `--cover` tints whatever floats on it. Both follow the clarity slider. Solid paper takes over when requested, on unsupported systems, or when reduced transparency, additional contrast or forced colors are active. The OS still owns traffic lights on macOS. Windows uses Tao window controls. The build assembles the local document and embeds the setup's typefaces, Lucide outlines and a small letter preview. Only a blank pane requests the light or dark landscape from Rust. A 480 ms fade clears the background and releases its image when the last blank pane leaves. With glass on, Settings stand in front of the same picture, out of focus.

Setup writes each choice to `%LOCALAPPDATA%/floe/preferences.json` or `~/Library/Application Support/floe/preferences.json`. The optional referral answer stays local. The setup pages and Settings update the same preferences. Setup asks only for the ink and the tab bar. The palette and top container menu share one native view that sits above pages. The first request creates the view on demand. Each opening raises it above newer pages and dismissing it returns the keyboard to the page. With side tabs the same menu grows out of the container's name inside the rail.

Rust supplies the occupied cells on a 2 × 2 grid (`layout.rs`). A `Shape` names the side of the window that the one long pane of three takes. Two panes lie beside each other or on top of each other, and four have one shape. The first split bisects the window vertically. The third pane goes below the second and the fourth halves the long one, so no other pane moves. A fifth drop leaves the set unchanged. Pointer capture keeps the drag with the sidebar when it crosses native page bounds. The local view reports every page on screen by tab id, with its rectangle and four clip distances. Rust applies position, size, clip and visibility from that one message, so a page never shows at an old place. On Windows the backing viewport covers both dimensions during a transition, a window region clips the excess, and the new size is committed at rest. On macOS a containing NSView clips the page. The message also names the page's final size and the strength of a picture of the old layout (`goal`). The page takes its final size once, at the start, under that picture, and the local view fades the picture on the same curve as the slide. Overlay keeps the viewport fixed.

On macOS a single web page reaches the edges of the window. Split View, Settings and blank tabs keep an eight-pixel margin, as every pane does on Windows. Rust places the corresponding native children, leaving an eight-pixel gap for each accessible separator.

Splitting always happens inside the window, on both systems. Dropping a tab, the shortcut, the palette and the tab’s own button all end in the same model calls: `split_tab`, `unsplit` and `toggle_split`. The minimum Mac window is 360 × 320 points.

### The dots of a pane

Three dots lie in the gap above every pane of a split, at 26% opacity until the pointer comes near. `tiles.js` owns them. Dragging them folds the page up into a sheet of glass that lies wherever the pane would go, while the other pages make room on the S-curve. A side of the window takes the pane, and the middle of another pane swaps the two. Escape puts it back. The arrow keys move the pane too. The chrome gets every place a pane can take from Rust at startup (`TILES`), and the model hears of a move once, on release (`tile`), which accepts nothing but the same panes. A click opens a menu that grows out of the dots: swap, turn, unsplit or close.

`menus.js` draws the menus of panes, tabs, folders and empty space. Beside the list the local view draws them. Over a page the same code runs in the floating view, because a local menu would lie under the native page.

### Folders

A right-click in the list creates a folder, pinned or not. A folder belongs to one container and a tab refers to it by id. A split moves into and out of a folder as one. A pinned folder pins the tabs in it and stays in the pinned section when they are closed. Closing a tab inside a pinned folder removes that tab. Closing an individually pinned tab returns it to the pinned grid, clears its scroll snapshot and drops its page immediately. The window focuses a standalone New Tab. Right-click and choose **Unpin tab** to move the pin back to the regular list. Deleting a folder leaves its tabs in the list. A closed folder keeps its tabs out of the list, and selecting one of them opens it.

### How a page arrives

A page is never shown half drawn. The native view stays hidden until there is a document, and `arrive.js` waits two frames in it before the page fades in over its skeleton. The skeleton shows its lines only after 220 ms, one after the other, so a fast page goes straight from the scenery to its own content. Lines that have not come by the time the page arrives stay away. The skeleton is removed when the page reports `settled`, or after three seconds if its scripts never ran.

- **Windows** makes the view transparent, so the skeleton shows through. Over such a view Chromium leaves the background of a page out of the opacity of its root, which made dark pages flash white for a frame. The background therefore fades by its color and the rest by opacity and blur.
- **macOS** fades the native view itself.

### How floe opens

An address given on the command line, or a link that starts floe on macOS, does not wait for the interface. `Shell::launch` reuses a selected New Tab or opens a new tab in the current profile, leaving any restored split intact. It estimates the initial page bounds from the tab position and platform insets. The interface confirms the layout before reveal. Nothing loads until the ad and tracker rules are on the view. On macOS they start compiling before AppKit does, and the completion handler sends the first page off itself, because its `Event::Ready` waits for AppKit to finish launching. If the rules fail, the page is not loaded. Setup and session restoration without an explicit address still wait for `Init`.

In a new profile the graphics process compiles a program for everything in a frame, one after the other and for all views, before it shows the next frame. Drawing the sidebar takes about 300 ms of that. So the order counts more than the amount:

- **With a page on its way on Windows** the chrome document carries `data-early` and is inert while transparent. The first render starts a 120 ms fallback. If the page arrives first, the chrome waits for `settled` or a further 400 ms. Its controls fade into their reserved space over 120 ms unless reduced motion is enabled. The native page stays in place. macOS releases the chrome on the first render.
- **The page** has no fade of its own while the Windows window is still fading in. A fade from zero counts as nothing painted, and its blur is one more set of programs.
- **A new tab** draws the field and the tabs first. The scenery fades in right after (`data-dawn`). Its layers are painted one per frame, so they don't hold up the tab, and they stay painted for three minutes after the last new tab is gone.

A canvas that is read back at once is made with `willReadFrequently`. From the graphics card the reading waits for everything it has to do. `FLOE_DIAGNOSTICS=1` prints each step with the time of day in milliseconds.

### A minimized window

WebView2 is not told that its window was minimized, so pages would go on drawing. `Shell::minimize` hides the chrome and the pages on screen from the renderer and brings them back on restore. The native windows, keyboard focus and sound stay as they are, and pages see `visibilitychange`. `tools/perf.py --minimized` checks it.

## Sessions and containers

The primary window writes `session.json` beside preferences by renaming a completed temporary file. The file contains URLs (including query strings), page titles, pins, pane membership, container names, colors and profile identifiers inside the encrypted envelope. It carries no cookie jar or renderer state. For recognized credential-bearing URLs, the session, pins and reopened tabs retain only the origin and discard the page title. This lets a site see its existing cookies without replaying a one-time code. Splits, folders and which folder is open are in it as well. A separate `pins.json` stores pinned URLs, titles, folders and container identities for recovery. A session from a version with one split per container is taken over as it was. Closing all unpinned tabs leaves these entries in place. Pins start asleep in every container. If the saved panes include a pin, New Tab takes focus until the user selects a tab. Saved splits remain intact. Invalid models and damaged files are set aside for recovery. First launch creates one Start page and three dormant tabs. Replaying setup never seeds them again. `icons.json` keeps the last icon of each open tab with its host name, so a restored tab has its icon before it loads.

Personal uses the existing persistent default profile. The engine manages cookies, localStorage and IndexedDB. Tabs in the same container share that data, including after unload and restart, subject to expiration and engine policy. A new view does not restore sessionStorage or session-only credentials from disk.

Web pages and popups use the engine's referrer policy (normally `strict-origin-when-cross-origin`). A site can set its own policy. Same-origin requests may include the full path and query. WebView2 also trims recognized sensitive referrers to their origin, including for preloads. The bundled interface keeps `no-referrer`. Native navigation decisions allow or reject a request in place, leaving POST bodies, redirects and cookies to the engine.

`uv run --with playwright python tests/chrome_ui.py` checks the local document in Chromium and WebKit, including where a dragged tab lands and how long that takes with 1,000 tabs. `cargo test --test mac_pages` checks frames, dialogs and clearing in WebKit without showing a window. `uv run --with websocket-client --with psutil python tests/startup.py` damages files, starts floe twice and clears Personal in the real Windows app.

Run `python3 tests/login_flow.py` after `cargo build` for a local two-origin POST, redirect, callback and restart probe on macOS or x64 Windows. On macOS, `sh tools/macos-popups.sh` also exercises back/forward navigation, pin unload, tab restoration and popup handoffs in Personal and a named container.

Added containers use random UUIDs, independent of the visible names. WebView2 uses a separate user-data folder under `floe/Containers/floe-<uuid>` and a matching named profile for each added container. Existing named profiles in the old shared environment are left intact. Upgrading those Windows containers may require signing in again. WebKit selects a persistent identifier on macOS 14 and newer. Unsupported hosts cannot create secondary profiles. Waking a tab uses the owning container’s store. Moving a tab discards its old view and creates a new identity so callbacks from its previous profile cannot reach it. The destination loads the URL on demand. Deletion requires explicit confirmation, drops the affected views and requests native profile removal.

## Upgrades

The floe sidebar setting takes precedence. When the current preferences file is absent, the app reads the previous installation’s preference, saves a copy to the current location and leaves the old file intact. A read-only destination still permits loading the old setting.

New Windows profiles use `%LOCALAPPDATA%/floe/WebView2`. When the previous executable’s WebView2 directory exists beside the new binary, the browser continues using it in place. On macOS the packaged app uses `org.floe.browser` and the command-line executable uses `floe`. Before creating a view, the Mac host copies the matching prior WebKit website data and HTTP storage into a new profile once, preferring the latest bundle when multiple earlier bundles exist. Existing profiles stay separate. Quit older versions before upgrading to avoid copying data during a write. The runtime may require a new sign-in for credentials tied to a particular application identity.

## Memory policy

The **20–40 MB** goal applies to the idle release host process. Measure the entire process tree separately, including the OS browser, GPU, networking and renderer processes. A lightweight host does not guarantee a particular system footprint.

1. Keep native handles out of the durable tab model. Create content views for visible nonblank pages. Windows shares a user-data folder only within a container. WebKit shares a website data store within each container.
2. On switching, hide inactive views. Reconcile on state transitions and every five seconds. Drop eligible views hidden for two minutes or longer, then the oldest excess over two hidden views. Visible panes, loading views, views awaiting rule installation, active opener pairs, recognized callback URLs, pages reporting active media and pages with possible unsaved edits or sessionStorage when hidden are protected. Protected views count toward the limit and can exceed it. Pinning alone never protects a renderer.
3. Sleep retains a URL, title, workspace, pin state and a four-byte vertical scroll snapshot. No screenshot, page DOM or JavaScript heap is retained by floe. Dropping the view releases its native controller. The runtime can keep caches and pooled processes alive. The target is near-zero incremental renderer cost per sleeping tab.
4. Waking creates a fresh filtered view, reloads the URL and attempts to restore the scroll offset after load. Back/forward history, POST bodies, form values, media state and app state are lost. Main-frame edit and media detection is best effort. A site can suppress or spoof hints. Closing tabs or quitting can still lose work. Scroll snapshots live in memory until wake or exit.

## Request filtering

The list in `assets/blocklist.txt` is bundled at build time. There is no remote update or reputation service. `||host^` matches a host and its subdomains. Identity exceptions (`@@||host^`) win for both the destination and the top page. Only third-party HTTP(S) loads qualify. Never list a shared sign-in SDK as a tracker. The narrow cosmetic selectors cover Google ad slots. They never hide generic banners or dialogs.

The address shield and Settings → Security share one policy. `shield.json` contains the global switch and exact canonical paused hosts. It is an encrypted file written atomically alongside preferences. Only trusted chrome can submit a change. Rust checks the tab and native URL again before saving a pause. Changes apply to subsequent requests without replaying a form or redirect. Reload to retry a blocked load or refresh WebKit's cosmetic rules. The session tally stays in memory and includes popups. It counts only native ad or tracker denials, excluding cosmetic matches and transport enforcement.

- **Windows** installs `WebResourceRequested` before loading a page or popup, for all contexts and all available request-source kinds. Suffix lookups use hash sets. Every blocked domain in the curated list has a single-label public suffix. Revisit the owner comparison before adding a multi-label suffix. `NavigationStarting` identifies the top document so an embedded frame can receive a local no-store 403 without cancelling a top-level login. A small stylesheet on tab pages respects site CSP. The shared WebView2 environment requests background networking suppression to avoid Edge configuration lookups on startup. OS services can still connect independently.
- **macOS** compiles the rules once per policy through `WKContentRuleListStore`. Pages wait for the first compilation, which starts before there is a window. Related views share the result. On changes, the current policy remains until compilation and persistence succeed. The optional private navigation-delegate action notification supplies the count. If a WebKit version omits it, the tally can undercount. Blocking uses public WebKit APIs and requires no page script.
- **Limits** include first-party tracking, unlisted services, explicitly exempt sites, cached content and requests the engine does not expose. A web engine may start DNS or speculative connections before returning a local block. Turning off ad blocking never turns off the remote HTTP and WS guard.
- Run `tools/perf.py --shield --security` on Windows with the built executable. A loopback proxy refuses external tunnels while the probe checks local 403s, counts, CSS, persisted pauses and controls. The macOS `webkit_rules` test sends the generated JSON for default, paused and disabled states to the native compiler in a temporary store.

## Verification plan

Use release builds on each machine with the same display size, idle period and fresh profile. Record OS, runtime, host private bytes and process-tree private bytes or physical footprint. Do not sum shared working sets as if every page were private.

1. Measure a blank window after 30 seconds. Open one static page, then a second pane. Compare with the palette visible and after dismissal.
2. Open 20 deterministic fixture pages. Record live views, memory and request counts at peak and after 130 seconds. Repeat with an edited form, playing media and split view. Wake the oldest unloaded tab and check the restored offset.
3. Replay identical fixtures with the bundled list and a locally built empty-list control. Compare page-process memory and actual requests at the same load milestone. Repeat cold and warm runs, report medians and variability, and count broken pages.
4. Check high DPI, narrow windows, increased contrast, reduced motion, keyboard navigation, macOS VoiceOver and Windows Narrator. Verify the address display across redirects and same-document navigation before relying on the browser for sensitive work.

## Site icons

WebView2 reports a page's icon through `FaviconChanged` and hands over the decoded PNG. On macOS a script lists the page's icon links after each load and an ephemeral `NSURLSession`, without cookies, downloads the first that works, ending with `/favicon.ico`. `icons.rs` accepts up to 256 KB of a recognized picture format and sends each picture to the chrome once. A tab uses its own icon while it stays on that host, then one from another tab on the same host, then a bundled starter icon. The chrome draws a globe otherwise. Dark icons at night and white icons by day get a plate behind them.

The outermost pixel of an undecorated Windows window belongs to DWM. `Material::edge` paints it in the canvas color of the current ink, because removing the border lets the gray backdrop through.

## Edit keys and passkeys on macOS

tao starts without a menu bar, and WebKit only learns of ⌘C and the others from the actions of an Edit menu. `menu` in `macos.rs` adds one. A page sees an edit key first (`offer`), because editors with a history of their own handle ⌘Z themselves. When the page has no use for the key, WebKit gives it back and the menu acts. That takes a change to tao's content view, which swallows the question WebKit asks on the way (`answer`).

WebKit handles WebAuthn in tabs, frames and sign-in popups. floe leaves `PublicKeyCredential` and `navigator.credentials.get/create` intact, including when the app is signed ad hoc. The presence of the API does not guarantee an available authenticator. Sites can query platform and conditional availability. WebKit enforces the secure context, frame policy, caller origin and relying party (RP) ID, and macOS presents the verification options (such as Touch ID or a system password) when available. The browser never receives the challenge, credential or assertion over IPC. The local password vault's device-owner check cannot sign a WebAuthn challenge.

Apple's `com.apple.developer.web-browser.public-key-credential` entitlement covers registration and assertion for arbitrary sites, including security keys. This restriction applies before any question of iCloud Keychain sync. A Developer ID signature alone is insufficient. macOS can stop a build claiming the restricted entitlement without a matching provisioning profile (exit 137 observed on macOS 27). For a provisioned build, `ask_for_passkeys` requests platform access once if macOS has no decision. `ASAuthorizationWebBrowserPublicKeyCredentialManager` reports that permission independently of whether the user has a matching credential.

[Associated domains for a WKWebView](https://developer.apple.com/documentation/authenticationservices/supporting-passkeys) require cooperation from the RP. A general browser cannot claim another organization's website. Routing page requests through `ASAuthorizationController` with the platform or security-key provider would still require authorization. `ASWebAuthenticationSession` is for a service with an agreed callback. It cannot return a website's WebAuthn assertion or transfer a signed-in Safari session to a floe container.

So a build without the entitlement offers Safari instead:

- `ceremony.js` hears that a page called `navigator.credentials.get` or `create` for a passkey, in tabs, frames and sign-in popups. It passes the call on untouched, returns WebKit's own promise and sends the host one fixed word (`Observation::Passkey`), never the options, the site or the outcome. A page that only fills passkeys into a field (`mediation: "conditional"`) is left alone, because it does so without being asked. A page can send the word by itself. All that does is open the offer, once per document. After **Not now** only the person can open it again.
- `passkeys.js` draws the offer. The **Passkey help** chip grows into it in the address bar, on the same curve as everything else. The chip also shows on common HTTPS sign-in pages, including `auth.openai.com`, and the command palette has it on any website. Those checks only control visibility.
- **Sign in with Safari** (`Command::Safari`) is confined to trusted chrome and names a tab, not an address. The host reads the address of the active tab from its web view and passes it through `address::handoff`: https, or http on this computer, without a user name or password. An address that carries a code, token or state, itself or inside a parameter, is reduced to the front page of its site. macOS then opens it with the app whose bundle ID is `com.apple.Safari`. Only the address goes along: no cookies, form data, referrer or container.
- Nothing comes back. The offer says that the sign-in stays in Safari. As described above, `ASWebAuthenticationSession` cannot return it for a site floe has no agreement with, and floe does not copy cookies out of Safari.

Setup has a page about this on a Mac (`letter.js`). With the entitlement and the person's permission, setup skips that page and no offer opens by itself.

**What is missing is Apple's approval.** [Apple's documentation](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.web-browser.public-key-credential) says that to request it "you must hold the Account Holder role for an organization's Apple Developer account". No code or certificate replaces that. The steps:

1. The developer account has to belong to an organization. [Apple converts an individual account](https://developer.apple.com/help/account/membership/program-enrollment) on request. An organization needs to be a legal entity with a D-U-N-S number, a website and a work email address.
2. The Account Holder fills in [the request form](https://developer.apple.com/contact/request/macos-browsers-passkeys/). Apple reviews it and, if it agrees, adds the capability to the account. floe already meets what the documentation asks of the app: it names `http` and `https` in `Info.plist`, opens such links from other apps directly, and starts with an address field.
3. In [Certificates, Identifiers & Profiles](https://developer.apple.com/account/resources), under Identifiers, register the explicit App ID `org.floe.browser` if it is not there, edit it and enable the new capability.
4. Under Profiles, create a Developer ID profile for that App ID and the Developer ID Application certificate, and download it. If the website asks for additional entitlements, choose the passkey one.
5. On the Mac, with the keychain unlocked:

```sh
FLOE_IDENTITY="Developer ID Application: NAME (TEAMID)" \
FLOE_PROFILE=/path/to/floe.provisionprofile \
sh tools/macos-app.sh
```

The script checks that the profile fits, embeds it and claims the entitlement. It has not been run with a real profile yet.

On a Mac, `sh tools/macos-popups.sh` checks the native methods and refusal of unrelated RP IDs in a tab and a popup. With `passkeys` it checks the public OpenAI origin and the offer of Safari in an ad hoc build, without signing in or opening Safari. The probes answer floe's Keychain calls from memory, so they never open the login Keychain.

WebView2 hands WebAuthn to Windows. `tools/perf.py --passkeys-virtual` checks native functions, registration and sign-in with a virtual authenticator, the origin in both responses and rejection of unrelated RP IDs. `--passkeys` also requests and aborts a Windows Security prompt. Run the latter on an interactive desktop where you can cancel the test dialog if Windows keeps it open.

`tools/macos-popups.sh` checks both with real key events, in a page, a password field, a popup and the search field of floe. It also checks the arrival of a page, the dots, a split and a folder. It uses a pasteboard of its own.

### Pictures on macOS

WebKit has VisionKit read every picture under the pointer and lays invisible text over it (Live Text), so a click or a drag on a thumbnail marked the words in it. WebKit offers no setting for this, public or private. `plain_pictures` in `macos.rs` turns off the system's Live Text setting inside floe's process, before the first web view, without saving anything. Text of the page is marked as before. Show Text and Copy Text for pictures go with it. The name of that setting is not documented: if a later macOS ignores it, Live Text comes back and nothing else breaks. `tools/macos-popups.sh pictures` would fail then.

## Motion

`src/desktop/floe-motion.js` and `motion.css` provide the shared spring tokens. `curve.js` drives the drawer, the page offset, the tiles and the dividers with an interruptible cubic-bezier(.65, 0, .35, 1). A tile takes 300 ms. A change of mind therefore continues from the current place and speed.

- `motion.js` owns the frame batching, style cache, entry and exit fades and the floe / 流氷 wash. `reword` changes a label by fading between the old and new words. Only their opacity changes. The copy of the old words is measured and laid exactly over the new ones, and a full stop behind them glides to their new end. On macOS nothing animates a blur per frame: WebKit leaves a magenta strip along the edge of the blurred area, which was the pink line on closing tabs.
- `screens.js` owns Start, the ink swatches and the wipe that spreads a new ink from the control that was used (a view transition, or a plain color fade without one). A choice shows at once and carries a number (`choose`). `newest` leaves out the host's preferences until they include that choice, so a quick second one never flips back. `letter.js` holds the setup: the place, the ink, the tab bar, the glass and the last field, on one card at the left with the live scenery beside it. Every choice is a row, and one slab glides to the chosen one. A page fades out in 460 ms, the card rests for 70 ms and the next page fades in over 640 ms, on the S-curve in `curve.js`. Nothing crosses the window. A turn can be interrupted and carries on from the opacity it had.
- `settings.js` owns Settings: a section list that stays put and rows on three columns that open in place.
- `security.js` owns **Settings → Security**, the way of a request in four steps. It runs on the compositor, waits while the pointer or the keyboard is on it, and stops when it is out of sight. Choosing a step ends the automatic play. Under reduced motion nothing moves and the parcel lies at its step. Its text makes promises, so it changes together with the code behind them: `address.rs` and `filter.rs` (HTTP upgraded or refused, loopback exempt), `chrome.html` and `windows.rs` (referrer), `session.rs` and native profile checks (site data), `canvas.rs` and `icons.rs` (floe's own TLS clients and the credential store), `import/store.rs` (passwords), `mod.rs` (page messages) and the WebView2 flags in `windows.rs` (SmartScreen).
- `containers.js` owns the container menu, its form (the name travels between the label and its row, so it is never there twice), and the switcher and swipe in the top bar. One spring counts containers in thousandths. The strips, the highlight and the labels are all drawn from it, so fingers, clicks and arrow keys share one motion. A step from rest follows the curve in `curve.js`. A stroke that is let go carries its speed on in a spring, which may not arrive fast enough to pass its goal. Rust sends the tabs of the other containers only while tabs are on top. At the side, `renderTabs` lifts the old list into a picture when the host has switched and slides both lists on one `reel`.
- `glass.js` lays a slab of ice under anything that floats: a lens, a frost that stops before the rim, and the light on the edge, which leans towards the pointer. The lens is an SVG displacement filter on the backdrop. WebKit does not draw one there, and a page's backdrop filter cannot reach native pages or the desktop. The Mac therefore puts a native glass view under the palette, the container menu and the peeking sidebar. The local view sends its rectangle, radius and opacity with every frame (`slab`). The browser decodes the displacement map for every frame, so a large slab uses a small map that is stretched. An ancestor with an opacity, filter, mask or clip hides the backdrop, so a slab is faded with `--on` and never through its parent.
- Borders use the `--stroke` tokens in `glass.css`. `--solid` follows the clarity slider from 0 (as clear as the glass) to 1 (opaque and one pixel wide) at Frosted and on solid paper.
- `src/daylight.rs` turns a minute of the local day into a phase (dawn, morning, afternoon, golden hour, dusk, night), its colors, the place of the sun or moon and the two pictures to mix. The colors belong to the place that is shown (`Scene` in the preferences), and so does what lives there: fireflies in the bamboo, snow in the mountains. Everything between two hours is eased. `daylight.js` asks for a minute and a place, leaves out answers to an older question, and offers `daylight.preview(minute)` for tests; nothing in the interface shows it.
- `places.js` lists the four places a new tab can look out on (Sakura, Bamboo Mist, Alpine Snow, Coastal Tide): how the two layers in front hang and lean, where the water ends, what comes down and where mist goes by. It also holds the marks for "New tab". `prefs.tab_icon` is `auto` until one is chosen, and then follows the place. A picture of one's own has none, except on a pinned tile, which has no name to show and gets a dot.
- `sky.js` puts that hour behind a new tab and behind the setup: stars, sun or moon with its halo, rays, three strips of cloud, the land, mist and two layers in front, each a layer that only moves, plus one canvas for petals, leaves, snow, fireflies, birds and light on the water. **The picture is never scaled.** Only its opacity has a transition, so the pointer can't start a zoom. The pointer leans every layer by its own depth, 21 pixels at most for the nearest, through a damped follower. The lean sits in `translate`, so it adds to a layer's own drift in `transform`. A soft light follows the pointer, flakes near it are pushed aside, and glints and ripples near it brighten. Settings are blurred by a sheet that fades in on top (`.sky-veil`). Another place fades in over a copy of the last one, which lies under the dimming sheet, so a dark window never flashes. A new ink only recolors its own layer and leaves the land alone. While the window is pulled the finished layers stretch with it, and they are painted once, 150 ms after it holds still.
- One clock at 30 frames per second drives all of that. It stops when no blank tab is visible, behind Settings, in a hidden window, in a window without the focus, under reduced motion and over a picture of one's own. The layers are released once a page covers them.
- `scene.js` paints what the pictures leave to be drawn: clouds from periodic noise, rays, the sun and moon, a fine grain against banding, and the light on the water. All of it is made on a canvas, so nothing is fetched. `intro.js` directs the opening film, which ends in the chosen place at the present hour.
- The pictures in `assets/sky/<place>` are rendered by `tools/skies` with Blender's path tracer as a Python module: the land in five lights, what stands in front once, and a small view for Settings. `places.py` builds each place in meters, `common.py` has the camera, the light, the haze and the water, and reads the colors from `src/daylight.rs`. The sky stays transparent, because floe draws it live. After changing a color there, render that place again.
- `src/backdrop.rs` keeps a picture of one's own as `background.image` beside the preferences. The chrome opens it, makes it smaller (2560 pixels at most) and sends it as JPEG. Rust checks the size and the first bytes, writes a new file and then swaps it in. The state only carries its time of change. The picture itself is sent when somebody can see it (`backdrop: "load"`). If it cannot be read, Sakura is shown.
- `tabs.js` keeps one element per tab and glides it between rail, list, pinned grid and top bar. A new tab shows a skeleton for its icon and name until they are known, for 12 seconds at most. A closed row fades before the gap closes. The tabs of a split are listed together on one `card`, a pinned one included. While a tab is dragged, `placeNear` finds its place and the other rows make room. A folder opens and closes on the S-curve, and what is below moves with it. While anything moves, only rows in or near the visible part of the list are drawn. The others wait in `stale` and are put in place at rest, a few at a time, or as soon as they are scrolled into view. Dropping a tab sends the whole order (`arrange`), and `Browser::arrange` refuses one that does not hold exactly the same tabs.
- `layout.js` turns the curves into geometry, clips the pages and handles dragging. It also lays a skeleton where a page that has never been shown will be. `tiles.js` moves panes by their dots, and `menus.js` draws the menus of panes, tabs and folders. While a divider or a tab is dragged, `hold.js` keeps the visible pages from marking text. On macOS a single page fills its place to the edges, and tiles begin below the traffic lights when no sidebar is there.

A hidden sidebar leaves an eight-pixel target. On macOS a page covers that target, so a native mouse monitor reports the left edge (`rim`). Hovering changes the visible clip without resizing the page. During a peek a clipped chrome view and the native glass sit above WebKit. On Windows, WebView2 supplies an in-memory JPEG preview of each intersecting page. The local document blurs a downsampled strip and bends the outer 20 pixels. Scroll observations refresh samples at most every 125 ms. Epoch and visibility checks discard late results, and leaving the peek drops the canvases.

Every window gets a short native opening transition. Tao owns the deadline and returns to its event loop between updates. A click-through layered window on Windows or Core Animation layers on macOS draw 22 petals and leaves above the page. Close requests and Ctrl/Cmd+Q start a 380 ms sweep. A repeated request immediately drops the window. Reduced motion uses a plain 130 ms fade. The film remains a separate first-run and replay experience.

On Windows a page keeps the larger of its old and new sizes while anything moves and is resized once, at rest. On macOS it is resized once, at the start. Switching containers there fades the old page out over the new one. After a slow frame the springs carry on from where they were instead of jumping ahead.

When the window itself is resized, `Shell::resized` moves the chrome and the pages in the same step. Every placement the chrome sends says in `span` how far each edge goes along with the window, so the host doesn't have to wait for the chrome's next layout. That one then has the exact numbers.

Reduced motion settles geometry immediately and stops the loops. Dividers accept keyboard changes as well as direct dragging.

On Windows the shared WebView2 environment turns off the SkiaGraphite renderer. It compiles GPU programs the first time each is drawn, which froze first-run motion for 150 to 1300 ms on the test PC. The renderer it replaces rarely passes 100 ms, and both hold every frame once warm. WebView2 requires the same browser arguments from every process that shares a profile, so quit an older floe before starting a build with different ones.

### The opening film

First run and **Replay setup** in Settings play the same film. "welcome to floe" is written on paper with a brush, fades, and 流氷 comes in its place. The ink thins and the camera flies through a stroke of 氷 to the landscape at the present hour. It uses no video or sound, and nothing blows across the window.

- The landscape is the live scenery from `sky.js`, the same one a new tab shows. The film waits up to four seconds for its pictures while the paper covers it.
- One canvas on top draws the paper and the ink. The kanji is cut out of sheets placed one behind the other, and a single `dive` spring carries the camera through them. The canvas is given back once the paper is gone.
- Setup sits over the same scenery, so a place or an ink shows at once at full size. The field on the last page becomes the search field of the first new tab.
- Skip, Escape, Enter or Space ends the film from any moment. If the film can't be drawn, setup begins without it.
- Under reduced motion there is no film and nothing loops. Setup appears over a still landscape and its pages fade in 160 ms.

## Passwords and device verification

The container's separately encrypted login index stores origins, usernames, never-save choices, native IDs and pending operations. Password bytes stay out of SQLite. Each save or CSV batch first publishes new random IDs in the encrypted index, then writes native secrets, publishes the new mappings and finally retires superseded IDs. Explicit deletion publishes a retryable intent before native removal. Each publication syncs a temporary file, replaces the old file atomically and syncs the directory on Unix. A per-container mutex serializes these operations.

Verified manager unlock or import reconciles staged IDs against the native store and retries unfinished deletions. A denied read leaves the operation pending. Reimport can repair accounts whose native password disappeared. Legacy site and username labels remain until the indexed login is used or updated. A verified read attempts to move that login to an opaque ID. floe never guesses ownership of unindexed legacy credentials across profiles. Windows uses current-user Credential Manager with local-machine persistence for new secrets and switches old Canvas entries on use. These changes cannot recall prior roaming copies.

Save and update require confirmation and grant no read capability. The prompt shows a fixed mask and survives focus loss and eligible web redirects for up to five minutes in the same active tab and container. Once accepted from the submitting document, its origin stays fixed for display, save, update and Never. Navigation cancels fill offers and pending fills. The app requires a fresh system check for each CSV import, fill, manager unlock, reveal, copy, edit or deletion, including deletion of a container with saved logins. This is an application check. It cannot protect against other software already able to read the user's credential store or clipboard.

An edit refers to a row in the unlocked list. The host resolves its original site and username. A rename cannot replace another account. Before writing a new native item, the journal records that recovery should discard it if interrupted. One publication switches the username, credential ID and cleanup intent to retire the old item. Leaving the new password blank during a rename reuses the old secret inside the host after verification.

Run `python3 tests/password_redirect.py` on macOS or, after `cargo build`, `uv run --with websocket-client --with psutil python tests/password_redirect.py` on Windows. The fixture posts to the login site and follows two redirects between three local origins. The Mac host uses a disposable home and a mock keyring. Windows tests the Never action and removes the temporary profile key.

Only the main document can propose a login. The detector checks secure context, top frame and form destination. The host compares the engine's sender URL with the active native view and the claimed origin, including scheme and effective port. Only HTTPS and HTTP on localhost or 127.0.0.1 qualify. WebKit uses system trust. On HTTPS, floe also checks for a committed server trust object and secure content. WebView2 cancels certificate errors and disables built-in form saving and filling. Cross-origin forms and embedded sign-ins do not get offers.

The floating view uses the bundled chrome channel. Account selections use a short-lived offer ID. A fresh LAContext permits Touch ID or the Mac account password. Desktop UserConsentVerifier asks Windows Hello for an enrolled method, including PIN. If Hello has no device or enrollment, or retries are exhausted, Windows Security prompts on the secure desktop. Native code briefly unpacks the credential into zeroizing buffers, validates it with Windows and compares the resulting SID to the process account. Failure or cancellation grants no access. The host checks the request ID, tab, container, expiry and destination again before using a credential. Fill also checks the destination inside the executing document and targets a per-document callback. Submitted passwords and authorized fills pass transiently through the engine in memory. A site can read the value filled into its own page.

The manager masks revealed values after 15 seconds or on blur, and locks after one minute or on leaving the section. Copy uses Windows clipboard history and roaming exclusions or macOS concealed and transient pasteboard markers. Other clipboard readers can still retain a copy.
