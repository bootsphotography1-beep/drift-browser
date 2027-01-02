# floe v0.2 architecture

floe runs one Tao event loop. Rust owns tab identity, workspace selection, geometry, filtering, and the lifetime of native views. Wry calls WebView2 on Windows and WKWebView on macOS. The operating system supplies and updates the rendering engine. The app ships no Electron, Chromium or Firefox distribution. Extensions are out of scope for v1.

## Composition and trust

Each window has a local chrome view, zero to four visible page views, and one optional command view. Blank tabs use the local view. The palette is a separate native child so it can appear above all native pages without resizing them. Dismissing it hides the view. The host releases it on the first five-second idle tick after 30 seconds hidden. Local HTML, CSS and JavaScript compile into the executable. No front-end server or JavaScript package manager is required.

- The local document allows one initial navigation. WebView2 reports its in-memory HTML as a data URL. The local content security policy forbids network assets, frames, forms and base URL changes. Tab titles and labels go into text nodes. Only local documents can submit browser commands.
- Native callbacks post events to Tao. A page can report only document readiness, its arrival on screen, focus, scroll, media activity and possible edits. Treat these as untrusted hints. A report is scoped to its source tab. A hidden view cannot take focus. Remote documents never receive the local command handler.
- A shortcut that opens a field moves the keyboard within its own key event (`keyboard.rs`), and not when the posted command runs. Otherwise the next letters go to the page. The chrome keeps what is typed in a hidden field (`ahead`) until the real one is there. The palette is another view, often one that still has to load. On a Mac the host keeps the key events until the palette has the keyboard and then sends them in order. On Windows the chrome passes its text on. WebKit sends a key that a page declined through the application a second time, and the key monitor drops it if another view has the keyboard by then. If the page still has it, the key goes on to tao's content view, which would type it into the page again. Editors such as the one on X cancel the letter and write it themselves, and WebKit counts that as declined. So `host` in `macos.rs` ends the way of a key there. `tests/keystrokes.py` (Windows) and `tools/macos-keystrokes.sh` type with real key events. `tools/fixtures/composer.html` has the kinds of editors that sites use (`macos-keystrokes.sh editors`). Tests that insert text through the debugger cannot see any of this.
- Navigation accepts HTTP and HTTPS without embedded credentials, and [asks for HTTPS first](#sites-without-https). On macOS a frame inside a page may also show what that page made itself (`srcdoc`, `data:` and `blob:`), as WebView2 allows. A page of its own may not, since nothing would say who made it. Explicit searches use Google unless Settings names Bing, DuckDuckGo or Brave. Typing queries only the local Rust host. Search engines receive terms on submission. A page can open a window only for a click or a key press. The engine owns certificates, site storage, process isolation and web compatibility. Each container has a dedicated persistent profile.
- The library contains state and policy modules. A workspace always has a tab. Each workspace owns one to four distinct visible tab IDs including the active tab, and any number of splits. A tab is in one split at most. Selecting a tab of a split shows the whole split, and any other tab has the window to itself. A new tab therefore opens alone and the split stays in the list as it was. Closing a tab of a split leaves the rest of it, and a split that is down to one tab is none. Closing the last tab creates a fresh blank tab. Pins affect presentation within a workspace.

### Local profile encryption

Before opening a window, floe locks the profile directory for one process and retrieves a random 256-bit master key through the native keyring backend (macOS Keychain or Windows Credential Manager). The public UUID in `profile.key-id` locates the credential. That file also contains an authenticated migration state. A busy lock or denied access offers a retry. Before loaders can apply defaults, floe authenticates each recognized store. After confirmation it moves unreadable stores into a new private `quarantine/<UUID>` folder and keeps healthy stores, including the independent pin backup. If the key is missing or the marker fails authentication, the user can quit or explicitly start fresh. floe moves its stores first and the old marker last, under the same lock. It leaves OS credentials and engine data alone. Quarantine retains original bytes, including any legacy plaintext. An I/O failure stops startup for retry. Recovery requires both the original credential and the matching profile. Do not run an older binary against an upgraded profile.

If floe cannot decode a session, pin backup, preferences or history file, it asks before moving it into `quarantine/`. The same history decoder checks every container before migration and after authentication. A later read error stops the history worker from starting. Pins come back from `pins.json` when only the session is lost, and a profile with a session does not go through the setup again. A file that cannot be reached is left alone and stops startup with a message, because it may be intact. The key marker is authenticated first, so a wrong key never counts as damage.

### A second launch

One process owns a profile. A later launch finds the lock taken, hands its link to that process and ends (`handoff.rs`). On macOS this is a socket in the profile folder with mode 0600 that also checks the user at the other end. On Windows it is a named pipe for the same user, closed to other computers, with a random name for each start in `handoff.id`. A message is one address of at most 64 KiB, or nothing. The receiver checks it like any address from the command line. If nobody answers within five seconds, the launch reports that the profile is in use.

Each binary envelope starts with `FLOE\0`, byte version 1 and a fresh 24-byte OS random nonce. RustCrypto XChaCha20-Poly1305 authenticates the payload with the magic, version and full filename as associated data. HKDF-SHA256 derives a separate key for each filename, including its container identifier. The app zeroizes master and derived key buffers. Legacy extensions stay the same.

- `session.json`, `pins.json` and their invalid-model recovery copies cover tabs, containers, splits, bookmarks and folders.
- `history*.json` contains visits and queries. `imports-*.sqlite` contains imported history. `imports-*.sqlite.logins` contains the account index and never-save list. Each SQLite image runs in memory. The last imported history remains available for cancellable searches. Snapshots of other browsers and their committed WAL frames stay in memory too.
- `preferences.json`, `shield.json`, `downloads.json`, `icons.json`, `background.image`, `canvas.id` and any legacy `canvas.json` are protected. Canvas retires its obsolete file on access. Credentials remain in their separate native entries with the existing per-operation checks.

Profile data is sealed in memory, then published using a synced temporary file in the same directory. Every startup also seals bounded regular files matching older scratch names, including PID, UUID and NamedTempFile variants. These copies never replace the active stores. Migration authenticates previously converted files on retry. SQLite first recovers pending transactions, then the new login index is published before replacing the original combined database. Once migration finishes, normal reads require authentication. Session and history writes are coalesced on the existing worker.

This protects copied profile files. It does not prevent deletion, replay of older valid files or access by someone who can use the unlocked account. File sizes, timestamps and opaque container IDs remain visible. WebView2 and WebKit manage site storage, cookies, caches and their own browsing records. Downloaded files, other browsers, CSV exports, legacy Drift preferences, OS snapshots, swap and prior disk blocks are outside this layer. Use full-disk encryption for those risks. Atomic replacement cannot guarantee forensic erasure on SSDs or backups.

### The address of a page

The address in the bar, the tab and the session is always that of the document that can be seen. A typed address does not replace it until the engine has committed the new document. Until then the bar says "Opening…" and the tab shows that it loads. If the load fails, is called off, turns into a download or brings no content, nothing has to be put back. A tab that has shown no page yet may name the address it was sent to.

`platform::shown` is the one place that reads the address, also for saved logins, popup titles, icons and the shield. On macOS it asks for the committed address, because `WKWebView.URL` already names the next page while that is on its way. A page could otherwise start a load that never ends and have its own document shown under that address. WebView2 changes `Source` with the document, and shows its own error page under the address that failed. `Event::Stopped` only ends the loading state and names a site that could not be reached.

`tests/plain_http.py`, run the same way as the next one, opens sites without HTTPS in the real app: refused, broken off, never answered, with a wrong certificate, from a link, a redirect, a form and a new tab.

`python3 tests/navigation.py` on macOS, or after `cargo build` `uv run --with websocket-client --with psutil python tests/navigation.py` on Windows, checks failed, dropped, redirected, replaced, canceled and unanswered loads in the real app.

### Local autocomplete

The sidebar, New Tab and command palette share a listbox. The host checks the active workspace and tab for each request. The field discards replies from previous edits or sessions. Results match titles and URLs by exact text, prefix, substring or ordered abbreviation. Frequency and recency break ties. An open page can be selected directly from its history row.

Completed HTTP(S) visits and submitted searches are stored in encrypted JSON beside preferences. Personal uses `history.json` and isolated containers use `history-<profile UUID>.json`. Each keeps the latest 1,500 distinct URLs and 250 distinct queries. Removing a container deletes its history file.

On Windows, floe requests selective WebView2 clearing of browsing history, download history and disk cache after navigation, at startup and on exit. Startup includes sleeping containers so a crash or an older build can be recovered from without revisiting a page. The close loop keeps the cleanup controllers alive for up to five seconds after the requests start. Errors and timeouts are logged without URLs. A live, interrupted or failed cleanup can leave readable engine records.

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

The tour and Settings write each choice to `%LOCALAPPDATA%/floe/preferences.json` or `~/Library/Application Support/floe/preferences.json`. The optional referral answer stays local. The tour asks only what to import, which containers to add and the appearance. The palette and top container menu share one native view that sits above pages. The first request creates the view on demand. Each opening raises it above newer pages and dismissing it returns the keyboard to the page. With side tabs the same menu grows out of the container's name inside the rail.

Rust supplies the occupied cells on a 2 × 2 grid (`layout.rs`). A `Shape` names the side of the window that the one long pane of three takes. Two panes lie beside each other or on top of each other, and four have one shape. The first split bisects the window vertically. The third pane goes below the second and the fourth halves the long one, so no other pane moves. A fifth drop leaves the set unchanged. Pointer capture keeps the drag with the sidebar when it crosses native page bounds. The local view reports every page on screen by tab id, with its rectangle and four clip distances. Rust applies position, size, clip and visibility from that one message, so a page never shows at an old place. On Windows the backing viewport covers both dimensions during a transition, a window region clips the excess, and the new size is committed at rest. On macOS a containing NSView clips the page. The message also names the page's final size and the strength of a picture of the old layout (`goal`). The page takes its final size once, at the start, under that picture, and the local view fades the picture on the same curve as the slide. Overlay keeps the viewport fixed.

On macOS a single web page reaches the edges of the window. Split View, Settings and blank tabs keep an eight-pixel margin, as every pane does on Windows. Rust places the corresponding native children, leaving an eight-pixel gap for each accessible separator.

Splitting always happens inside the window, on both systems. Dropping a tab, the shortcut, the palette and the tab’s own button all end in the same model calls: `split_tab`, `unsplit` and `toggle_split`. The minimum Mac window is 360 × 320 points.

### The dots of a pane

Three dots lie in the gap above every pane of a split, at 26% opacity until the pointer comes near. `tiles.js` owns them. Dragging them folds the page up into a sheet of glass that lies wherever the pane would go, while the other pages make room on the S-curve. A side of the window takes the pane, and the middle of another pane swaps the two. Escape puts it back. The arrow keys move the pane too. The chrome gets every place a pane can take from Rust at startup (`TILES`), and the model hears of a move once, on release (`tile`), which accepts nothing but the same panes. A click opens a menu that grows out of the dots: swap, turn, unsplit or close.

`menus.js` draws the menus of panes, tabs, folders and empty space. Beside the list the local view draws them. Over a page the same code runs in the floating view, because a local menu would lie under the native page.

### Folders

A right-click in the list creates a folder, pinned or not. A folder belongs to one container and a tab refers to it by id. A split moves into and out of a folder as one. A pinned folder pins its contents. Saved is a separate group of full-width pins above New Tab. A pin has a `home`: the URL and title it had when it was pinned. `url` is where its page is now. Links, redirects, scripts, the address bar and tabs opened from it change `url` at most. `Tab::pin` alone sets the home, and moving a pin between the grid, Saved, folders and containers keeps it. One thing about a home can change: once its exact address has loaded over HTTPS, `http` becomes `https`, so that no later visit asks for less. The × of a pin sends `removePin`, which closes it and takes it off the list. `close` (the shortcut, a middle click and the menu) keeps the row: it takes the pin home, clears its scroll snapshot and releases its page. The URL is sanitized as on restart. Closing a background Saved or pinned-folder row preserves focus. Removing a pin records its position for Undo and **Reopen closed tab**. The context menu, keyboard palette and drag handler use the same destinations. Right-click and choose **Unpin tab** to move the pin back to the regular list. Deleting a folder keeps its tabs, in their order, and offers Undo. Those of a pinned folder become Saved rows at the top of Saved, right below the pinned folders. One whose address is already an icon pin or a Saved row stays open as a regular tab, so nothing is pinned twice. A closed folder keeps its tabs out of the list, and selecting one of them opens it.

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

The primary window writes `session.json` beside preferences by renaming a completed temporary file. The file contains URLs (including query strings), page titles, pins, pane membership, container names, colors and profile identifiers inside the encrypted envelope. It carries no cookie jar or renderer state. For recognized credential-bearing URLs, the session, pins and reopened tabs retain only the origin and discard the page title. This lets a site see its existing cookies without replaying a one-time code. Splits, folders and which folder is open are in it as well. A restored session brings a pin back where its page was, with its home beside it. A separate encrypted `pins.json` stores the homes, titles, folders and container identities of pins for recovery. Pins from a version without homes take the URL that is stored for them. In both stores, `saved` marks full-width standalone pins and defaults to false for existing data. A session from a version with one split per container is taken over as it was. Closing all unpinned tabs leaves these entries in place. Pins start asleep in every container. If the saved panes include a pin, New Tab takes focus until the user selects a tab. Saved splits remain intact. Floe asks before setting invalid models or damaged files aside for recovery. First launch creates one Start page and three dormant tabs. Replaying setup never seeds them again. `icons.json` keeps the last icon of each open tab, the icon from home for a pin that is elsewhere, and the last 256 sites with the container they were open in, so a restored tab, a pin or a page in the history has its icon before it loads.

Personal uses the existing persistent default profile. The engine manages cookies, localStorage and IndexedDB. Tabs in the same container share that data, including after unload and restart, subject to expiration and engine policy. A new view does not restore sessionStorage or session-only credentials from disk.

Web pages and popups use the engine's referrer policy (normally `strict-origin-when-cross-origin`). A site can set its own policy. Same-origin requests may include the full path and query. WebView2 also trims recognized sensitive referrers to their origin, including for preloads. The bundled interface keeps `no-referrer`. Native navigation decisions allow or reject a request in place, leaving POST bodies, redirects and cookies to the engine.

### Sites without HTTPS

floe works like the HTTPS-First mode of Chrome. `src/desktop/plain.rs` keeps the state and `src/address.rs` the rules.

- An `http://` address, or one without a scheme, is asked for over HTTPS. The original is remembered for that attempt, whether somebody typed it, another app sent it, a page linked to it or it was in a saved tab.
- If HTTPS is refused, broken off or not answered within 5 seconds, or if the handshake or the certificate fails, floe loads the original address: the same host, port, path and query, and nothing else. A site that answers HTTPS by sending the browser back to its own `http://` address gets that as well. Only a redirect of its own counts as its answer. Another page that asks for the address twice changes nothing. If the HTTPS page of the site itself goes back to `http://` with a script, the third time within 10 seconds is let through.
- An attempt ends when somebody goes elsewhere, to another page of the same site too, and when its tab closes. A load that is called off or becomes a download says nothing about HTTPS.
- An address with `https://` in it never loses it, and nor does a search. A name that cannot be found or a computer that is offline leads to no attempt over HTTP. A bare address with a code or a token in it has none either.
- A form is never sent again. Only a page that came over `http://` itself may post to an `http://` site, and only to one that is known to have no HTTPS. If a server sends a form on to an `http://` address, that is refused.
- Which sites have no HTTPS is known until floe quits until browsing data is cleared or until one of their pages does come over HTTPS, and is not written down. Saved tabs and history keep the `http://` address, and the next launch asks for HTTPS again.
- The address field says "Not secure" for as long as such a page is open. A press says what that means. There is no page in between.
- Only a page of such a site may load its own files over `http://`. Every HTTPS page, and every page of this computer, still gets nothing in cleartext from elsewhere. The WebKit rules say so with `if-top-url` and `unless-top-url`, and WebView2 looks at the page that asks.
- Passwords, favicons and the way to Safari still need HTTPS (`permitted`, not `viewable`). A sign-in window of a page never shows an `http://` site. That opens in a tab.
- On a Mac the bundle sets `NSAllowsArbitraryLoadsInWebContent`. It covers web pages only. Without it macOS refuses every `http://` site.

`uv run --with playwright python tests/chrome_ui.py` checks the local document in Chromium and WebKit, including where a dragged tab lands and how long that takes with 1,000 tabs. `uv run --with playwright python tests/site_icons.py` checks in both engines what `favicon.js` reads from a page. `cargo test --test mac_pages` checks frames, dialogs and clearing in WebKit without showing a window. `python3 tests/mac_icons.py` serves pages with every kind of icon on a Mac and checks what that WebKit makes of them and that no request for an icon carries a cookie or referrer. `uv run --with websocket-client --with psutil python tests/startup.py` damages files, starts floe twice and clears Personal in the real Windows app.

Run `python3 tests/login_flow.py` after `cargo build` for a local two-origin POST, redirect, callback and restart probe on macOS or x64 Windows. On macOS, `sh tools/macos-popups.sh` also exercises back/forward navigation, pin unload, tab restoration and popup handoffs in Personal and a named container.

Added containers use random UUIDs, independent of the visible names. WebView2 uses a separate user-data folder under `floe/Containers/floe-<uuid>` and a matching named profile for each added container. Existing named profiles in the old shared environment are left intact. Upgrading those Windows containers may require signing in again. WebKit selects a persistent identifier on macOS 14 and newer. Unsupported hosts cannot create secondary profiles. Waking a tab uses the owning container’s store. Moving a tab discards its old view and creates a new identity so callbacks from its previous profile cannot reach it. The destination loads the URL on demand. Deletion requires explicit confirmation, drops the affected views and requests native profile removal.

## Updates

[updates.md](updates.md) has the rules and [releasing.md](releasing.md) the way of a release. In the code, `src/update/` knows what is trusted and has no window: `manifest.rs` opens the signed list, `fetch.rs` talks to GitHub, and `flow.rs` is the state machine of the button. `src/desktop/update/` has the threads, the two ways to exchange the app, and `ui.js`.

- The chrome sends one word, such as `{"update":"press"}`. It names no version, file or address, and pages cannot send it at all.
- A press of **Restart to update** is a Quit. The exchange comes in `LoopDestroyed`, after the last window is gone and the profile is closed.
- On Windows `floe.exe --finish-update` is not a browser. It runs before a profile is opened, and only ever runs a setup whose list is signed and newer.
- The button and the card are drawn in the sidebar, because pages are native views above the chrome. Nothing of an update lies over a page.
- `dither.js` shades the download and the vault.

## Upgrades

The floe sidebar setting takes precedence. When the current preferences file is absent, the app reads the previous installation’s preference, saves a copy to the current location and leaves the old file intact. A read-only destination still permits loading the old setting.

New Windows profiles use `%LOCALAPPDATA%/floe/WebView2`. When the previous executable’s WebView2 directory exists beside the new binary, the browser continues using it in place. On macOS the packaged app uses `org.floe.browser` and the command-line executable uses `floe`. Before creating a view, the Mac host copies the matching prior WebKit website data and HTTP storage into a new profile once, preferring the latest bundle when multiple earlier bundles exist. Existing profiles stay separate. Quit older versions before upgrading to avoid copying data during a write. The runtime may require a new sign-in for credentials tied to a particular application identity.

## Memory policy

The **20–40 MB** goal applies to the idle release host process. Measure the entire process tree separately, including the OS browser, GPU, networking and renderer processes. A lightweight host does not guarantee a particular system footprint.

1. Keep native handles out of the durable tab model. Create content views for visible nonblank pages. Windows shares a user-data folder only within a container. WebKit shares a website data store within each container.
2. On switching, hide inactive views. Reconcile on state transitions and every five seconds. Drop eligible views hidden for five minutes or longer, then the oldest excess over the current window budget. Allow 75 MiB per hidden view up to 300 MiB (four views), based on lightweight fixture pages. Actual renderer sizes vary. On macOS allow up to 1/32 of physical RAM, reducing to one hidden view on a memory pressure warning and zero on critical pressure until the signal changes. On Windows allow up to 1/8 of available physical RAM, zero below 1 GiB available, or two views if the query fails. Refresh the allowance every five seconds. Recovery never opens sleeping pages. Visible panes, loading views, views awaiting rule installation, active opener pairs, recognized callback URLs, pages reporting active media and pages with possible unsaved edits or sessionStorage when hidden are protected. Protected views count toward the limit and can exceed it. Loaded pins are also protected. Explicit close and session restore still leave pins asleep.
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
2. Open 20 deterministic fixture pages. Record live views, memory and request counts at peak and after 310 seconds. Repeat with an edited form, playing media and split view. Wake the oldest unloaded tab and check the restored offset.
3. Replay identical fixtures with the bundled list and a locally built empty-list control. Compare page-process memory and actual requests at the same load milestone. Repeat cold and warm runs, report medians and variability, and count broken pages.
4. Check high DPI, narrow windows, increased contrast, reduced motion, keyboard navigation, macOS VoiceOver and Windows Narrator. Verify the address display across redirects and same-document navigation before relying on the browser for sensitive work.

## Site icons

WebView2 reports a page's icon through `FaviconChanged` and hands over the decoded PNG. WebKit has no word for icons. On macOS `favicon.js` reads the icon links when the document is there and again whenever they change, at most once a second. It runs in a script world of its own (`macos_icons.rs`), so a page can choose its links but cannot reach the script or speak for it. The site comes from `WKFrameInfo`, never from a script, and only the main frame counts.

`favicon.rs` then looks for the icon outside the page, where its content policy does not apply: first a drawing, then the smallest picture of at least 32 pixels, one of unknown size, the icon for a home screen, smaller ones, and `/favicon.ico` last. Other sites are only asked over https and under a public name, and every redirect is checked the same way, so a page cannot send floe into a private network. A site on loopback may use http for its own icon. Requests carry no cookies, credentials or referrer, and each search has a client of its own, so nothing connects two containers. What the content blocker blocks is not asked. Searches wait in a queue of six at a time and none is dropped. Only a real answer (404, or something that is no picture) says that a site has no icon. After an error or without a connection the search is repeated once, and then what is known stays.

The bytes of a site never reach the chrome. `favicon::picture` decodes PNG, ICO, GIF, JPEG, WebP and BMP up to 1 MB and 4096 pixels a side, draws an SVG of up to 256 KB without scripts, text, files or links, and makes a PNG of at most 64 pixels, which is sharp at 16 points on every display. A drawing gets three seconds. On Windows the picture from WebView2 goes the same way.

`icons.rs` stores the result. A tab uses its own icon while it stays on that origin, then the last icon of the site in the same container, then a bundled starter icon. The chrome draws a globe otherwise, and a clock for a page in the history. A container never uses what another one knows. Clearing browsing data or deleting a container also removes its sites. Each picture is sent to the chrome once. Suggestions bring theirs along (`hitIcon`), because the command view is a separate document. Dark icons at night and white icons by day get a plate behind them.

The outermost pixel of an undecorated Windows window belongs to DWM. `Material::edge` paints it in the canvas color of the current ink, because removing the border lets the gray backdrop through.

## The menu bar on macOS

tao starts without a menu bar. `menubar.rs` is the table of what is in floe's: each item runs a `Command` that the window has anyway, or an action of AppKit. `macos_menu.rs` builds the menus from it. The table has no AppKit in it, so its tests run on Windows as well. They compare it with `shortcut`, which both systems use for the plain ⌘/Ctrl keys, so a new shortcut without a menu item fails, and so does an item whose key does something else.

- The key monitor in `macos.rs` takes a plain ⌘ key before the menu can. The menu acts for the pointer and for ⇧⌘T, ⌥⌘I and the keys of AppKit. No key acts twice.
- `allowed` decides what can be picked, and AppKit asks it for the shortcut as well. In a popup, the inspector or About, only Close Tab is on, and it closes that window. During the tour only Open Location is on. Behind a dialog nothing is.
- **Developer Tools** opens WebKit's own inspector for the page in front, in a window of its own. It is allowed for that page when somebody picks the item, and for no other. Picking it again closes it and ends that. If it is closed with its own button or ⌘W instead, the page keeps Inspect Element in its context menu until the menu bar closes the inspector or the tab goes. `isInspectable` stays off in a release, so Safari and other processes cannot attach. The views of floe itself are never offered, and `Command::Inspect` cannot be sent by a document. The switches are private to WebKit and are checked before use.
- floe has one window. A second one would write the same session and history files, so there is no New Window. Imported bookmarks become a folder of tabs, so there is no Bookmarks menu either.

`sh tools/macos-menu.sh` picks the items in the real app and presses their keys.

## Edit keys and passkeys on macOS

WebKit only learns of ⌘C and the others from the actions of the Edit menu. A page sees an edit key first (`offer`), because editors with a history of their own handle ⌘Z themselves. When the page has no use for the key, WebKit gives it back and the menu acts. That takes a change to tao's content view, which swallows the question WebKit asks on the way (`answer`).

WebKit handles WebAuthn in tabs, frames and sign-in popups. floe leaves `PublicKeyCredential` and `navigator.credentials.get/create` intact, including when the app is signed ad hoc. The presence of the API does not guarantee an available authenticator. Sites can query platform and conditional availability. WebKit enforces the secure context, frame policy, caller origin and relying party (RP) ID, and macOS presents the verification options (such as Touch ID or a system password) when available. The browser never receives the challenge, credential or assertion over IPC. The local password vault's device-owner check cannot sign a WebAuthn challenge.

Apple's `com.apple.developer.web-browser.public-key-credential` entitlement covers registration and assertion for arbitrary sites, including security keys. This restriction applies before any question of iCloud Keychain sync. A Developer ID signature alone is insufficient. macOS can stop a build claiming the restricted entitlement without a matching provisioning profile (exit 137 observed on macOS 27). For a provisioned build, `ask_for_passkeys` requests platform access once if macOS has no decision. `ASAuthorizationWebBrowserPublicKeyCredentialManager` reports that permission independently of whether the user has a matching credential.

[Associated domains for a WKWebView](https://developer.apple.com/documentation/authenticationservices/supporting-passkeys) require cooperation from the RP. A general browser cannot claim another organization's website. Routing page requests through `ASAuthorizationController` with the platform or security-key provider would still require authorization. `ASWebAuthenticationSession` is for a service with an agreed callback. It cannot return a website's WebAuthn assertion or transfer a signed-in Safari session to a floe container. It also opens the default browser, which need not be Safari.

So a build without the entitlement offers Safari instead:

- `ceremony.js` hears that a page called `navigator.credentials.get` or `create` for a passkey, in tabs, frames and sign-in popups. It passes the call on untouched, returns WebKit's own promise and sends the host one fixed word (`Observation::Passkey`), never the options, the site or the outcome. A page that only fills passkeys into a field (`mediation: "conditional"`) is left alone, because it does so without being asked. A page can send the word by itself. All that does is open the offer, once per document. After the offer was put away, the page gets it back only with a trusted press in the page.
- `macos_offer.rs` draws the offer as a card of AppKit views in the page's frame, right above the web view, and nothing of it is in the page. A page cannot draw, read, style, cover or press it, and clicks on it never reach the page. It hangs under the field that asked, like the saved passwords of macOS, grows out of it on the curve of everything else, and follows while the page scrolls and the window is resized. Escape, a click anywhere else and its own button put it away. With reduced motion it only fades.
- `anchor.js` says where that field is. It runs in the main frame, in a `WKContentWorld` of its own with the only message handler it can reach, so a page can neither call it nor change what it reads. A page can still move its field, so the numbers are a hint: `floe::anchor` refuses what is no field and keeps the card whole and inside the part of the page that can be seen. Safari's button takes no click within half a second after the card came or moved. If the page takes the pressed button away, the card goes to the one that took its place. A field in a cross-origin frame, a sign-in popup and a page without a field get the card under the address field.
- `passkeys.js` shows a quiet key in the address field, on common HTTPS sign-in pages, including `auth.openai.com`, and on a page that asked. It opens the card and makes room while that is there. The command palette has it on any website. Those checks only control visibility.
- **Sign in with Safari** is a press on the native card (`Event::Offer`). No page has a command for it, and neither has floe's own interface. It names a tab, not an address. The host reads the address of the active tab from its web view, never that of a frame, and passes it through `address::handoff`: https, or http on this computer, without a user name or password. An address that carries a code, token or state, itself or inside a parameter, is reduced to the front page of its site, and the card says so before. macOS then opens it with the app whose bundle ID is `com.apple.Safari`. Only the address goes along: no cookies, form data, referrer or container. The button takes nothing for half a second after a press, so a double click cannot answer what the card says next.
- **Where Safari opens.** If macOS would give it to Safari, the page opens in the small window of an `ASWebAuthenticationSession` in front of floe (`macos_sheet.rs`), so nobody leaves floe. It is a window of Safari and macOS. floe draws nothing that looks like Touch ID. macOS gives the window to the default browser if that browser declares `ASWebAuthenticationSessionWebBrowserSupportCapabilities`, and to Safari otherwise; an app cannot choose. So floe uses it when Safari is the default browser or the default browser does not declare it, which includes floe itself. With Zen as the default, for example, the window would be Zen's and its cookies would not be in Safari. Then Safari itself opens, as before. The window closes when the returned `Sheet` is dropped.
- **Bring sign-in back to floe** (`macos_return.rs`) is what the card says while Safari has the page. The same card also floats over Safari in a small panel that does not take the keyboard. A press brings floe and that tab to the front first. floe then copies the cookies of that one site from Safari into the store of the tab's container and loads the page again. The trip ends with its close button, its tab, a move to another site, another tab of that window that goes to Safari, or after 15 minutes.

### Bringing a sign-in back from Safari

macOS has no interface that hands a website's session from Safari to another browser:

| Way | Why it does not do |
| --- | --- |
| [`ASWebAuthenticationSession`](https://developer.apple.com/documentation/authenticationservices/aswebauthenticationsession) | It returns a callback address that the site has agreed on, and no cookies. An ordinary website never sends anybody to an address of floe. floe uses only its window, ignores any address that comes back, and closes it on the press that brings the sign-in back. |
| A `floe://` scheme or universal links | Websites do not send people to an address of floe, and any page could open one. Universal links need the website's cooperation. floe registers no scheme of its own. |
| A Safari web extension | Apple engineers have said that its cookie API [does not return HttpOnly cookies](https://developer.apple.com/forums/thread/657931), and those are the sign-in. |
| [BrowserKit's data transfer](https://developer.apple.com/documentation/browserkit/transferring-browsing-data-to-another-browser) | It covers bookmarks, history and the like. Its documentation names no cookies. |
| Reading Safari's cookie file | It works for cookies that Safari saves, if the person turns on Full Disk Access for floe. |

So floe reads the file, under these rules:

- macOS keeps the file closed. Since macOS 27 it [denies access without asking](https://developer.apple.com/documentation/macos-release-notes/macos-27-release-notes). The only way in is the floe switch under Privacy & Security → Full Disk Access, which the person turns on. floe tries nothing else to get in and tries nothing before a press.
- The file holds the cookies of every site. For one site, `floe::jar` compares the domain first and copies nothing of a cookie that does not belong to the registrable domain of the page (Public Suffix List). A site of its own below that domain, such as `a.pro.typeform.com`, is left out. Hosts such as `alice.github.io` stand alone, and a public suffix is never a site. The buffer and the values are erased from memory afterwards, except for the copies that Foundation and WebKit make.
- The file itself may not be a link, and has to be a regular file of this user below 32 MB. The folders above it are not checked for links: only the person's own account can put one there, and macOS guards them. The format is undocumented, so the parser checks every offset, and leaves out what does not fit, what has run out and what is partitioned to another site.
- Secure, HttpOnly, SameSite Lax and Strict, host-only and expiry are kept. A cookie that would lose one of these on the way is not imported. Safari's file also tells `SameSite=None` from no rule at all, but Apple's `NSHTTPCookie` only has names for Lax and Strict. Such a cookie goes in without a rule, and WebKit decides what that means.
- Cookies are never logged, never written by floe and never sent to a web view of floe's interface. Events that carry them print as `Event(redacted)`.

**What does not come back:** WebKit does not write session cookies to its file, so a sign-in that ends with the browser stays in Safari. The same goes for sign-ins in local storage, in a private window or in a named Safari profile. floe cannot tell whether a site accepts the cookies. It says that it copied them, and if the site asks for a passkey again within two minutes the card says that the sign-in stayed in Safari.

#### Import from Safari

The tour and **Settings → General → Bring sign-ins from Safari** have one button. It brings over what Safari is signed in to, all at once (`macos_safari.rs`).

| What | How |
| --- | --- |
| What is read | One file: `~/Library/Containers/com.apple.Safari/Data/Library/Cookies/Cookies.binarycookies`. It is opened read-only, once per import, and parsed in memory. The raw file is never copied or changed. |
| Why | A sign-in is a cookie, and macOS has no interface that hands it to another browser (see above). |
| When | Only after a press on **Import from Safari** or **Import again**, or on the card for one site. Web pages cannot send `Command::FromSafari`, and it carries no path, site or container. |
| What comes over | Every site with at least one unexpired HttpOnly cookie, which is what a session has, with all its cookies. Those that bot guards and load balancers set for everybody do not count (`NO_SESSION` in `jar.rs`). The number of sites is a good guess: floe cannot know whether a site still accepts them, and counts what it handed to WebKit, which reports no failures. |
| What stays behind | Sites that only count visits or keep a language, hosts on floe's blocklist (not on the card, which is asked for one site by name), expired and partitioned cookies, public suffixes, and any cookie that would lose Secure, HttpOnly, SameSite Lax or Strict, or its host on the way. |
| Where it goes | The WebKit store of the container that was in front at the press, and nowhere else. A cookie that is there already is replaced. |
| What the interface hears | One word, the number of sites and at most three names. No cookie, no value. |
| What is kept | `safari.json`, sealed like the rest of the profile: that there was an import, and while floe waits, when that began, which container it is for and, for the card, which site (`floe::waiting`). |
| What is logged | Nothing about sites or cookies. |

If macOS keeps the file closed, one screen says why. Its button opens System Settings at Full Disk Access. From then on floe tries once a second to *open* the file, for at most 15 minutes, and reads it as soon as it can. The time is taken from the clock on the wall and looked at before every try, so a Mac that slept for hours imports nothing when it wakes up. The same goes for a copy that began more than two minutes ago. Going back, closing the screen, leaving the tour or closing the window ends that. macOS may close floe and open it again when the switch is turned on. `safari.json` lets floe go on at the same screen then. It goes on in the same way after **Quit floe**, which macOS does not tell apart. A `safari.json` that floe did not seal itself is set aside, also in a profile that is just being encrypted. If an older one can neither be replaced nor removed, it runs out by itself. The 15 minutes do not start again, and one site never turns into all of them (`waiting.rs` tests both).

**What the switch means for safety.** Full Disk Access is wider than this import needs, and macOS offers nothing narrower. While it is on, a compromised floe could read any file of the person. The screen says that the switch opens more than Safari, and that it can be turned off again after. Sign-ins that are already over stay.

The card in a page keeps its promise of one site. If the file is closed, it opens the same screen, and only that site comes over (`allow_for`).

#### What Apple asks of a browser

[The documentation of the entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.web-browser.public-key-credential) names three things:

| Criterion | floe |
| --- | --- |
| `http` and `https` in `CFBundleURLTypes` | Yes, in the `Info.plist` that `tools/macos-app.sh` writes. |
| A URL field, a search field or bookmarks at launch | Yes, on the very first launch as well. The tour has an address and search field from its first frame to its last, with the caret in it. An address or a search ends the tour and opens at once. |
| Opens http and https addresses directly, without a redirect to somewhere unexpected | Yes. Links from other apps open in a tab, also before the tour. An `http://` address is tried over HTTPS first. If the site has none, exactly that address opens, with "Not secure" in the address field. |

**What is missing is Apple's approval.** [Apple's documentation](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.web-browser.public-key-credential) says that to request it "you must hold the Account Holder role for an organization's Apple Developer account". No code or certificate replaces that. The steps:

1. The developer account has to belong to an organization. [Apple converts an individual account](https://developer.apple.com/help/account/membership/program-enrollment) on request. An organization needs to be a legal entity with a D-U-N-S number, a website and a work email address.
2. The Account Holder fills in [the request form](https://developer.apple.com/contact/request/macos-browsers-passkeys/). Apple reviews it and, if it agrees, adds the capability to the account. What the documentation asks of the app is in [the list below](#what-apple-asks-of-a-browser).
3. In [Certificates, Identifiers & Profiles](https://developer.apple.com/account/resources), under Identifiers, register the explicit App ID `org.floe.browser` if it is not there, edit it and enable the new capability.
4. Under Profiles, create a Developer ID profile for that App ID and the Developer ID Application certificate, and download it. If the website asks for additional entitlements, choose the passkey one.
5. On the Mac, with the keychain unlocked:

```sh
FLOE_IDENTITY="Developer ID Application: NAME (TEAMID)" \
FLOE_PROFILE=/path/to/floe.provisionprofile \
sh tools/macos-app.sh
```

The script checks that the profile fits, embeds it and claims the entitlement. It has not been run with a real profile yet.

On a Mac, `sh tools/macos-popups.sh` checks the native methods and refusal of unrelated RP IDs in a tab and a popup. It also presses a passkey button and checks the offer of Safari with real clicks and keys: its place under the field, scrolling, resizing and every way to put it away. `passkeys` runs only that part, and checks the public OpenAI origin as well, without signing in or opening Safari. `tests/navigation.py` checks on a Mac what a hostile page can do to the card, and the way back from Safari and the whole import with a folder and a cookie file of its own. `tests/mac_pages.rs` carries a session between real WebKit stores. No test opens Safari, its folder or System Settings. The probes answer floe's Keychain calls themselves, with a test key in their temporary home, so they never open the login Keychain.

WebView2 hands WebAuthn to Windows. `tools/perf.py --passkeys-virtual` checks native functions, registration and sign-in with a virtual authenticator, the origin in both responses and rejection of unrelated RP IDs. `--passkeys` also requests and aborts a Windows Security prompt. Run the latter on an interactive desktop where you can cancel the test dialog if Windows keeps it open.

`tools/macos-popups.sh` checks both with real key events, in a page, a password field, a popup and the search field of floe. It also checks the arrival of a page, the dots, a split and a folder. It uses a pasteboard of its own.

### Pictures on macOS

WebKit has VisionKit read every picture under the pointer and lays invisible text over it (Live Text), so a click or a drag on a thumbnail marked the words in it. WebKit offers no setting for this, public or private. `plain_pictures` in `macos.rs` turns off the system's Live Text setting inside floe's process, before the first web view, without saving anything. Text of the page is marked as before. Show Text and Copy Text for pictures go with it. The name of that setting is not documented: if a later macOS ignores it, Live Text comes back and nothing else breaks. `tools/macos-popups.sh pictures` would fail then.

## Motion

`src/desktop/floe-motion.js` and `motion.css` provide the shared spring tokens. `curve.js` drives the drawer, the page offset, the tiles and the dividers with an interruptible cubic-bezier(.65, 0, .35, 1). A tile takes 300 ms. A change of mind therefore continues from the current place and speed.

- `motion.js` owns the frame batching, style cache, entry and exit fades and the floe / 流氷 wash. `reword` changes a label by fading between the old and new words. Only their opacity changes. The copy of the old words is measured and laid exactly over the new ones, and a full stop behind them glides to their new end. On macOS nothing animates a blur per frame: WebKit leaves a magenta strip along the edge of the blurred area, which was the pink line on closing tabs.
- `screens.js` owns Start, the ink swatches and the wipe that spreads a new ink from the control that was used (a view transition, or a plain color fade without one). A choice shows at once and carries a number (`choose`). `newest` leaves out the host's preferences until they include that choice, so a quick second one never flips back. `tour.js` holds the tour, described below.
- `settings.js` owns Settings: a section list that stays put and rows on three columns that open in place.
- `widgets.js` and `canvas.js` are the widgets of New Tab. They and `widgets.css` are only in the document of a build with the Cargo feature `widgets`, which is off by default. `WIDGETS` tells the other scripts. Without it the host ignores Canvas requests, and `preferences.json` keeps an earlier layout as it is. `tools/perf.py --widgets` checks either build.
- `security.js` owns **Settings → Security**, the way of a request in four steps. It runs on the compositor, waits while the pointer or the keyboard is on it, and stops when it is out of sight. Choosing a step ends the automatic play. Under reduced motion nothing moves and the parcel lies at its step. Its text makes promises, so it changes together with the code behind them: `address.rs`, `plain.rs` and `filter.rs` (HTTPS first, loopback exempt), `chrome.html` and `windows.rs` (referrer), `session.rs` and native profile checks (site data), `canvas.rs`, `icons.rs` and `update/fetch.rs` (floe's own TLS clients and the credential store), `vault/` and `desktop/locker/` (passwords), `mod.rs` (page messages) and the WebView2 flags in `windows.rs` (SmartScreen).
- `containers.js` owns the container menu, its form (the name travels between the label and its row, so it is never there twice), and the switcher and swipe in the top bar. One spring counts containers in thousandths. The strips, the highlight and the labels are all drawn from it, so fingers, clicks and arrow keys share one motion. A step from rest follows the curve in `curve.js`. A stroke that is let go carries its speed on in a spring, which may not arrive fast enough to pass its goal. Rust sends the tabs of the other containers only while tabs are on top. At the side, `renderTabs` lifts the old list into a picture when the host has switched and slides both lists on one `reel`.
- `glass.js` lays a slab of ice under anything that floats: a lens, a frost that stops before the rim, and the light on the edge, which leans towards the pointer. The lens is an SVG displacement filter on the backdrop. WebKit does not draw one there, and a page's backdrop filter cannot reach native pages or the desktop. The Mac therefore puts a native glass view under the palette, the container menu and the peeking sidebar. The local view sends its rectangle, radius and opacity with every frame (`slab`). The browser decodes the displacement map for every frame, so a large slab uses a small map that is stretched. An ancestor with an opacity, filter, mask or clip hides the backdrop, so a slab is faded with `--on` and never through its parent.
- Borders use the `--stroke` tokens in `glass.css`. `--solid` follows the clarity slider from 0 (as clear as the glass) to 1 (opaque and one pixel wide) at Frosted and on solid paper.
- `src/daylight.rs` turns a minute of the local day into a phase (dawn, morning, afternoon, golden hour, dusk, night), its colors, the place of the sun or moon and the two pictures to mix. The colors belong to the place that is shown (`Scene` in the preferences), and so does what lives there: fireflies in the bamboo, snow in the mountains. Everything between two hours is eased. `daylight.js` asks for a minute and a place, leaves out answers to an older question, and offers `daylight.preview(minute)` for tests; nothing in the interface shows it.
- `places.js` lists the four places a new tab can look out on (Sakura, Bamboo Mist, Alpine Snow, Coastal Tide): how the two layers in front hang and lean, where the water ends, what comes down and where mist goes by. It also holds the marks for "New tab". `prefs.tab_icon` is `auto` until one is chosen, and then follows the place. A picture of one's own has none, except on a pinned tile, which has no name to show and gets a dot.
- `sky.js` puts that hour behind a new tab: stars, sun or moon with its halo, rays, three strips of cloud, the land, mist and two layers in front, each a layer that only moves, plus one canvas for petals, leaves, snow, fireflies, birds and light on the water. **The picture is never scaled.** Only its opacity has a transition, so the pointer can't start a zoom. The pointer leans every layer by its own depth, 21 pixels at most for the nearest, through a damped follower. The lean sits in `translate`, so it adds to a layer's own drift in `transform`. A soft light follows the pointer, flakes near it are pushed aside, and glints and ripples near it brighten. Settings are blurred by a sheet that fades in on top (`.sky-veil`). Another place fades in over a copy of the last one, which lies under the dimming sheet, so a dark window never flashes. A new ink only recolors its own layer and leaves the land alone. While the window is pulled the finished layers stretch with it, and they are painted once, 150 ms after it holds still.
- One clock at 30 frames per second drives all of that. It stops when no blank tab is visible, behind Settings, in a hidden window, in a window without the focus, under reduced motion and over a picture of one's own. The layers are released once a page covers them.
- `scene.js` paints what the pictures leave to be drawn: clouds from periodic noise, rays, the sun and moon, a fine grain against banding, and the light on the water. All of it is made on a canvas, so nothing is fetched.
- The pictures in `assets/sky/<place>` are rendered by `tools/skies` with Blender's path tracer as a Python module: the land in five lights, what stands in front once, and a small view for Settings. `places.py` builds each place in meters, `common.py` has the camera, the light, the haze and the water, and reads the colors from `src/daylight.rs`. The sky stays transparent, because floe draws it live. After changing a color there, render that place again.
- `src/backdrop.rs` keeps a picture of one's own as `background.image` beside the preferences. The chrome opens it, makes it smaller (2560 pixels at most) and sends it as JPEG. Rust checks the size and the first bytes, writes a new file and then swaps it in. The state only carries its time of change. The picture itself is sent when somebody can see it (`backdrop: "load"`). If it cannot be read, Sakura is shown.
- `tabs.js` keeps one element per tab and glides it between rail, list, pinned grid and top bar. A new tab shows a skeleton for its icon and name until they are known, for 12 seconds at most. A closed row fades before the gap closes. The tabs of a split are listed together on one `card`, a pinned one included. While a tab is dragged, `placeNear` finds its place and the other rows make room. A folder opens and closes on the S-curve, and what is below moves with it. While anything moves, only rows in or near the visible part of the list are drawn. The others wait in `stale` and are put in place at rest, a few at a time, or as soon as they are scrolled into view. Dropping a tab sends the whole order (`arrange`), and `Browser::arrange` refuses one that does not hold exactly the same tabs.
- `layout.js` turns the curves into geometry, clips the pages and handles dragging. It also lays a skeleton where a page that has never been shown will be. `tiles.js` moves panes by their dots, and `menus.js` draws the menus of panes, tabs and folders. While a divider or a tab is dragged, `hold.js` keeps the visible pages from marking text. On macOS a single page fills its place to the edges, and tiles begin below the traffic lights when no sidebar is there.

A hidden sidebar leaves an eight-pixel target. On macOS a page covers that target, so a native mouse monitor reports the left edge (`rim`). Hovering changes the visible clip without resizing the page. During a peek a clipped chrome view and the native glass sit above WebKit. On Windows, WebView2 supplies an in-memory JPEG preview of each intersecting page. The local document blurs a downsampled strip and bends the outer 20 pixels. Scroll observations refresh samples at most every 125 ms. Epoch and visibility checks discard late results, and leaving the peek drops the canvases.

Every window gets a short native opening transition. Tao owns the deadline and returns to its event loop between updates. A click-through layered window on Windows or Core Animation layers on macOS draw 22 petals and leaves above the page. Close requests and Ctrl/Cmd+Q start a 380 ms sweep. A repeated request immediately drops the window. Reduced motion uses a plain 130 ms fade.

On Windows a page keeps the larger of its old and new sizes while anything moves and is resized once, at rest. On macOS it is resized once, at the start. Switching containers there fades the old page out over the new one. After a slow frame the springs carry on from where they were instead of jumping ahead.

When the window itself is resized, `Shell::resized` moves the chrome and the pages in the same step. Every placement the chrome sends says in `span` how far each edge goes along with the window, so the host doesn't have to wait for the chrome's next layout. That one then has the exact numbers.

Reduced motion settles geometry immediately and stops the loops. Dividers accept keyboard changes as well as direct dragging.

On Windows the shared WebView2 environment turns off the SkiaGraphite renderer. It compiles GPU programs the first time each is drawn, which froze first-run motion for 150 to 1300 ms on the test PC. The renderer it replaces rarely passes 100 ms, and both hold every frame once warm. WebView2 requires the same browser arguments from every process that shares a profile, so quit an older floe before starting a build with different ones.

### The tour

First run and **Replay the tour** in Settings show the same five steps: welcome, import, containers, light and sign-in. The step about containers is left out where the web engine has none.

- `stroke.js` is one fragment shader on one WebGL canvas: paper, sky, ridges, sea, drift ice and the stroke. It knows nothing of the tour. It takes the place of the view (`cam`), how far the brush has come (`tip`), the light (`dusk`) and a few more numbers. `tools/ink.py` paints the art of the installers with the same file.
- `tour.js` moves those numbers on the S-curve in `curve.js`. The brush runs ahead (1.4 s) and the view follows (1.75 s). The words don't wait for either: one page fades out in 200 ms and the next is in 420 ms later. A turn can be interrupted and carries on from where it was.
- The heading, the list and the row with Back and Next have the same place on every step. The painting begins where the words end, beside them or above them in a narrow window, and lines are never drawn under words.
- The ice drifts at 30 frames per second, and only in a window that has the focus. On a computer that misses frames the canvas gets fewer pixels. The scenery under the tour isn't drawn. The WebGL context is given back when the tour ends.
- Without WebGL, a plain stroke lies on plain paper and everything else is the same. Under reduced motion every change is a 160 ms fade and nothing drifts.
- The address field over the painting ends the tour like **Skip the tour** and opens what was typed. The caret is in it at first, any letter typed later goes there, and so does Ctrl or Cmd+L. While it is empty, Enter still begins the tour. A link from another app comes before the tour: it opens at once, and the tour is there on the next launch.
- `tour.js` is a modal dialog: Tab stays inside, everything under it is inert, and Enter goes on from an answer. The containers picked are sent once, at the end (`SeedContainers`), and skip names that exist. On a Mac they are sent before System Settings opens, because macOS may close floe then. floe stays in the container that was open.
- On a Mac the last question is one button, [Import from Safari](#import-from-safari). The stroke closes around the sun once the sign-ins are over. The picture of the switch plays a few seconds again and again. Under reduced motion it stands still with the switch on.
- The sign-in demo on Windows is a sheet of floe with the word Demo on it. It has no picture of a face, a finger or a PIN field and does not call Windows Hello.

## Passwords and device verification

Each container uses one encrypted vault for all new logins, including CSV imports. `vault-<scope>.bin` has a random device key in Credential Manager or the device-only data protection Keychain. The ordinary profile key and the old encrypted login journal are independent. Earlier entries remain available for explicit [migration with rollback](security/vault-recovery.md). There is no per-login OS writer in production.

The host starts desktop UserConsentVerifier for each Windows use. Only absent hardware or missing enrollment permits a Windows Security fallback. The secure desktop prompt is checked with LogonUser and a comparison against the process SID. Cancellation, exhausted retries, policy restrictions and errors deny access. Mac uses fresh user presence. A configured local passphrase is required in addition.

The first save may create the vault after a trusted choice. It keeps the submitting site fixed across redirects. Established vaults use the evidence and review flow in the [native API](security/vault-api.md). Typed names can follow an HTTPS sign-in within one tab and registrable domain for five minutes. They never expand the origins eligible to fill.

The detector exchanges encrypted form messages with the host. Each view has a native ephemeral key, each document a fresh peer key. NaCl boxes use direction-specific random nonces and carry the origin and document token. The engine supplies the sender URL, the native host checks the committed active view, and the document checks its current form and all destinations again. A redirect invalidates a fill. A site can read fields filled on its own page. See [security limits](security/vault-threat-model.md).

### The vault for passwords and cards

- `src/vault/` is the core: encryption, the system check, exact-origin rules and the detection of a finished sign-in. See [its API](security/vault-api.md) and [threat model](security/vault-threat-model.md).
- `src/desktop/locker/` is the host. It alone holds the vault, ties each request to the tab, address and document it came from, and asks the system for the check.
- `src/desktop/vault/` is what people see: the save prompt under the address field, the menu at a field, the locked screen and the list. [The vault's chrome](security/vault-ui.md) says what those views may know and for how long.
- The save prompt, the menu, the locked screen and the list are one clear glass without a color of its own, in every ink. [How it stays readable](security/vault-ui.md#the-glass). Its light and its shade end in an ordered dither, which stays at the edge and never runs under the words. The glass opens, grows and closes on springs from `floe-motion.js`. It may go a little too far, and the words never do. With reduced motion it only fades.
- A page reaches none of this. `detect.js` reports that a field has the focus and where it is. It does not learn that anything is saved until somebody chooses to fill it.

`tests/vault_prompt_ui.py`, `tests/vault_menu_ui.py`, `tests/vault_screen_ui.py`, `tests/vault_glass_ui.py` and `tests/vault_forms.py` run in Chromium and WebKit with made-up data and a made-up host.
