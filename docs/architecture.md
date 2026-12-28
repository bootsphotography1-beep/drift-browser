# floe v0.2 architecture

floe runs one Tao event loop. Rust owns tab identity, workspace selection, geometry, filtering, and the lifetime of native views. Wry calls WebView2 on Windows and WKWebView on macOS. The operating system supplies and updates the rendering engine. The app ships no Electron, Chromium or Firefox distribution. Extensions are out of scope for v1.

## Composition and trust

Each window has a local chrome view, zero to four visible page views, and one optional command view. Blank tabs use the local view. The palette is a separate native child so it can appear above all native pages without resizing them. Dismissing it hides the view. The host releases it on the first five-second idle tick after 30 seconds hidden. Local HTML, CSS and JavaScript compile into the executable. No front-end server or JavaScript package manager is required.

- The local document allows one initial navigation. WebView2 reports its in-memory HTML as a data URL. The local content security policy forbids network assets, frames, forms and base URL changes. Tab titles and labels go into text nodes. Only local documents can submit browser commands.
- Native callbacks post events to Tao. A page can report only document readiness, focus, scroll, media activity and possible edits. Treat these as untrusted hints. A report is scoped to its source tab. A hidden view cannot take focus. Remote documents never receive the local command handler.
- Navigation accepts HTTP and HTTPS without embedded credentials. Explicit searches use Google unless Settings names Bing, DuckDuckGo or Brave. floe sends no suggestions while typing. A page can open a window only for a click or a key press. The engine owns certificates, site storage, process isolation and web compatibility. Each container has a dedicated persistent profile.
- The library contains state and policy modules. A workspace always has a tab. Each workspace owns one to four distinct visible tab IDs including the active tab. Selecting another visible pane preserves their order. Selecting a hidden tab replaces the focused pane. Closing the last tab creates a fresh blank tab. Pins affect presentation within a workspace.

### Windows opened by a page

`popup.rs` handles `window.open()`, which "Sign in with Google" and "Sign in with Apple" depend on. A popup is a small native window attached to the main one. It shares the store of its container, the browser identity, the request filter and `window.opener` with its tab. It has no address bar, so its title starts with the host. It closes on `window.close()`, with its tab, and before its container is erased. A tab that waits for a popup is not put to sleep.

- **macOS** asks for the view inside `createWebViewWithConfiguration`. `Host` is the UI delegate of every page and popup. It builds the view from the configuration WebKit passes and replaces only the content controller, whose scripts report to the tab. It passes every other delegate call on to wry, which has no `webViewDidClose:`.
- **Windows** defers `NewWindowRequested`. The event loop then builds the window in the environment and profile of the tab and hands it over with `SetNewWindow`.
- A link with `target=_blank` opens a tab. A `window.open()` without a size opens a tab that keeps its opener on Windows, and a larger popup on macOS.

`tools/perf.py --popups` and `tools/macos-popups.sh` press the buttons of `tools/fixtures/site.html` in the real app on each system.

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

Rust supplies the occupied cells on a 2 × 2 grid. The first split bisects the window vertically. The third pane goes below the second and the fourth below the first. A fifth drop leaves the set unchanged. Pointer capture keeps the drag with the sidebar when it crosses native page bounds. The local view reports every page on screen by tab id, with its rectangle and four clip distances. Rust applies position, size, clip and visibility from that one message, so a page never shows at an old place. On Windows the backing viewport covers both dimensions during a transition, a window region clips the excess, and the new size is committed at rest. On macOS a containing NSView clips the page. The message also names the page's final size and the strength of a picture of the old layout (`goal`). The page takes its final size once, at the start, under that picture, and the local view fades the picture on the same curve as the slide. Overlay keeps the viewport fixed.

On macOS a single web page reaches the edges of the window. Split View, Settings and blank tabs keep an eight-pixel margin, as every pane does on Windows. Rust places the corresponding native children, leaving an eight-pixel gap for each accessible separator.

Splitting always happens inside the window, on both systems. Dropping a tab, the shortcut, the palette and the tab’s own button all end in the same model calls: `split_tab`, `unsplit` and `toggle_split`. The minimum Mac window is 360 × 320 points.

## Sessions and containers

The primary window writes `session.json` beside preferences by renaming a completed temporary file. The file contains URLs (including query strings), page titles, pins, pane membership, container names, colors and profile identifiers in plain text. It carries no cookie jar or renderer state. A separate `pins.json` stores pinned URLs, titles and container identities for recovery. Closing all unpinned tabs leaves these entries in place. Pins load when their container first opens. Invalid models are set aside for recovery. First launch creates one Start page and three dormant tabs. Replaying setup never seeds them again. `icons.json` keeps the last icon of each open tab with its host name, so a restored tab has its icon before it loads.

Personal uses the existing default profile. Added containers use random UUIDs, independent of the visible names. WebView2 uses a separate user-data folder under `floe/Containers/floe-<uuid>` and a matching named profile for each added container. Existing named profiles in the old shared environment are left intact. Upgrading those Windows containers may require signing in again. WebKit selects a persistent identifier on macOS 14 and newer. Unsupported hosts cannot create secondary profiles. Waking a tab uses the owning container’s store. Moving a tab discards its old view and creates a new identity so callbacks from its previous profile cannot reach it. The destination loads the URL on demand. Deletion requires explicit confirmation, drops the affected views and requests native profile removal.

## Upgrades

The floe sidebar setting takes precedence. When the current preferences file is absent, the app reads the previous installation’s preference, saves a copy to the current location and leaves the old file intact. A read-only destination still permits loading the old setting.

New Windows profiles use `%LOCALAPPDATA%/floe/WebView2`. When the previous executable’s WebView2 directory exists beside the new binary, the browser continues using it in place. On macOS the packaged app uses `org.floe.browser` and the command-line executable uses `floe`. Before creating a view, the Mac host copies the matching prior WebKit website data and HTTP storage into a new profile once, preferring the latest bundle when multiple earlier bundles exist. Existing profiles stay separate. Quit older versions before upgrading to avoid copying data during a write. The runtime may require a new sign-in for credentials tied to a particular application identity.

## Memory policy

The **20–40 MB** goal applies to the idle release host process. Measure the entire process tree separately, including the OS browser, GPU, networking and renderer processes. A lightweight host does not guarantee a particular system footprint.

1. Keep native handles out of the durable tab model. Create content views for visible nonblank pages and restored pins. Windows shares a user-data folder only within a container. WebKit shares a website data store within each container.
2. On switching, hide inactive views. Reconcile on state transitions and every five seconds. Drop eligible views hidden for two minutes or longer, then the oldest excess over two hidden views. Visible panes, views awaiting rule installation, pages reporting active media and pages with possible unsaved edits are protected. Protected views count toward the limit and can exceed it. Pinning alone never protects a renderer.
3. Sleep retains a URL, title, workspace, pin state and a four-byte vertical scroll snapshot. No screenshot, page DOM or JavaScript heap is retained by floe. Dropping the view releases its native controller. The runtime can keep caches and pooled processes alive. The target is near-zero incremental renderer cost per sleeping tab.
4. Waking creates a fresh filtered view, reloads the URL and attempts to restore the scroll offset after load. Back/forward history, POST bodies, form values, media state and app state are lost. Main-frame edit and media detection is best effort. A site can suppress or spoof hints. Closing tabs or quitting can still lose work. Scroll snapshots live in memory until wake or exit.

## Request filtering

The embedded original starter list supports `||host^` and `@@||host^`. Matching is case-insensitive on DNS boundaries, with exceptions winning. The parser ignores unsupported syntax. There are no remote list updates, cosmetic rules, scriptlets or third-party classification.

- **Windows** installs WebResourceRequested on each page before loading its first URL. It checks all resource contexts and uses all request-source kinds when the runtime supports them. Matching requests receive a local 403 with no-store.
- **macOS** compiles the same list as ordered WKContentRuleList rules. The completion block attaches the result to the page's user content controller before Rust starts navigation. A compilation failure leaves the page paused.
- Filters can break sites. The list is deliberately small and the adapters depend on which requests the OS exposes. **30–50% page RAM savings** is a hypothesis to test on ad-heavy pages. No such savings are claimed for the current list.

## Verification plan

Use release builds on each machine with the same display size, idle period and fresh profile. Record OS, runtime, host private bytes and process-tree private bytes or physical footprint. Do not sum shared working sets as if every page were private.

1. Measure a blank window after 30 seconds. Open one static page, then a second pane. Compare with the palette visible and after dismissal.
2. Open 20 deterministic fixture pages. Record live views, memory and request counts at peak and after 130 seconds. Repeat with an edited form, playing media and split view. Wake the oldest unloaded tab and check the restored offset.
3. Replay identical fixtures with the starter list and a locally built empty-list control. Compare page-process memory and actual requests at the same load milestone. Repeat cold and warm runs, report medians and variability, and count broken pages.
4. Check high DPI, narrow windows, increased contrast, reduced motion, keyboard navigation, macOS VoiceOver and Windows Narrator. Verify the address display across redirects and same-document navigation before relying on the browser for sensitive work.

## Site icons

WebView2 reports a page's icon through `FaviconChanged` and hands over the decoded PNG. On macOS a script lists the page's icon links after each load and an ephemeral `NSURLSession`, without cookies, downloads the first that works, ending with `/favicon.ico`. `icons.rs` accepts up to 256 KB of a recognized picture format and sends each picture to the chrome once. A tab uses its own icon while it stays on that host, then one from another tab on the same host, then a bundled starter icon. The chrome draws a globe otherwise. Dark icons at night and white icons by day get a plate behind them.

The outermost pixel of an undecorated Windows window belongs to DWM. `Material::edge` paints it in the canvas color of the current ink, because removing the border lets the gray backdrop through.

## Edit keys and passkeys on macOS

tao starts without a menu bar, and WebKit only learns of ⌘C and the others from the actions of an Edit menu. `menu` in `macos.rs` adds one. A page sees an edit key first (`offer`), because editors with a history of their own handle ⌘Z themselves. When the page has no use for the key, WebKit gives it back and the menu acts. That takes a change to tao's content view, which swallows the question WebKit asks on the way (`answer`).

WebKit offers passkeys to every page, but a browser may only use them with the entitlement `com.apple.developer.web-browser.public-key-credential`. [Apple grants it](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.web-browser.public-key-credential) after the Account Holder of an organization's developer account fills in [a form](https://developer.apple.com/contact/request/macos-browsers-passkeys/), and it needs a matching provisioning profile in the bundle. A Developer ID signature alone is not enough, and an ad-hoc signed build cannot have it. Without it every request fails. Google's second step believed the offer, tried a phone over Bluetooth and stopped with an error. `passkeys.js` therefore tells pages and popups that there are no passkeys, so a site can offer a code, a prompt or a text message instead. A build signed with the entitlement leaves the script out by itself.

`tools/macos-popups.sh` checks both with real key events, in a page, a password field, a popup and the search field of floe. It uses a pasteboard of its own.

## Motion

`src/desktop/floe-motion.js` and `motion.css` provide the shared spring tokens. `curve.js` drives the drawer, the page offset, the tiles and the dividers with an interruptible cubic-bezier(.65, 0, .35, 1). A tile takes 300 ms. A change of mind therefore continues from the current place and speed.

- `motion.js` owns the frame batching, style cache, entry and exit fades and the floe / 流氷 wash. `reword` changes a label by fading between the old and new words. Only their opacity changes. The copy of the old words is measured and laid exactly over the new ones, and a full stop behind them glides to their new end. On macOS nothing animates a blur per frame: WebKit leaves a magenta strip along the edge of the blurred area, which was the pink line on closing tabs.
- `screens.js` owns Start, the ink swatches and the wipe that spreads a new ink from the control that was used (a view transition, or a plain color fade without one). A choice shows at once and carries a number (`choose`). `newest` leaves out the host's preferences until they include that choice, so a quick second one never flips back. `letter.js` holds the setup: the ink, the tab bar, the glass and the last field, with a blossom that counts the pages. `leaves.js` is the wind that turns those pages.
- `settings.js` owns Settings: a section list that stays put and rows on three columns that open in place.
- `containers.js` owns the container menu, its form (the name travels between the label and its row, so it is never there twice), and the switcher and swipe in the top bar. One spring counts containers in thousandths. The strips, the highlight and the labels are all drawn from it, so fingers, clicks and arrow keys share one motion. Rust sends the tabs of the other containers only while tabs are on top.
- `glass.js` lays a slab of ice under anything that floats: a lens, a frost that stops before the rim, and the light on the edge, which leans towards the pointer. The lens is an SVG displacement filter on the backdrop. WebKit does not draw one there, and a page's backdrop filter cannot reach native pages or the desktop. The Mac therefore puts a native glass view under the palette, the container menu and the peeking sidebar. The local view sends its rectangle, radius and opacity with every frame (`slab`). The browser decodes the displacement map for every frame, so a large slab uses a small map that is stretched. An ancestor with an opacity, filter, mask or clip hides the backdrop, so a slab is faded with `--on` and never through its parent.
- Borders use the `--stroke` tokens in `glass.css`. `--solid` follows the clarity slider from 0 (as clear as the glass) to 1 (opaque and one pixel wide) at Frosted and on solid paper.
- `src/daylight.rs` turns a minute of the local day into a phase (dawn, morning, afternoon, golden hour, dusk, night), its colors, the place of the sun or moon and the two pictures to mix. Everything between two hours is eased. `daylight.js` asks for it and offers `daylight.preview(minute)` for tests; nothing in the interface shows it.
- `sky.js` puts that hour behind a new tab: stars, sun or moon, three strips of cloud, the land and two trees, each a layer that only moves, plus one canvas for petals, fireflies, birds and light on the water. One clock at 30 frames per second drives them all. It stops when no blank tab is visible, behind Settings, in a hidden window and under reduced motion, and the layers are released once a page covers them.
- `scene.js` paints the landscape from the chosen ink and the hour. `intro.js` directs the opening film over it. The pictures in `assets/sky` are that same landscape, painted ahead by `tools/skies.py`.
- `tabs.js` keeps one element per tab and glides it between rail, list, pinned grid and top bar. A new tab shows a skeleton for its icon and name until they are known, for 12 seconds at most. A closed row fades before the gap closes. The tabs of a split are listed together on one `card`, a pinned one included. While a tab is dragged, `placeNear` finds its place and the other rows make room. Dropping it sends the whole order (`arrange`), and `Browser::arrange` refuses one that does not hold exactly the same tabs.
- `layout.js` turns the curves into geometry, clips the pages and handles dragging. It also lays a skeleton where a page that has never been shown will be. While a divider or a tab is dragged, `hold.js` keeps the visible pages from marking text. On macOS a single page fills its place to the edges, and tiles begin below the traffic lights when no sidebar is there.

A hidden sidebar leaves an eight-pixel target. On macOS a page covers that target, so a native mouse monitor reports the left edge (`rim`). Hovering changes the visible clip without resizing the page. During a peek a clipped chrome view and the native glass sit above WebKit. On Windows, WebView2 supplies an in-memory JPEG preview of each intersecting page. The local document blurs a downsampled strip and bends the outer 20 pixels. Scroll observations refresh samples at most every 125 ms. Epoch and visibility checks discard late results, and leaving the peek drops the canvases.

Every window gets a short native opening transition. Tao owns the deadline and returns to its event loop between updates. A click-through layered window on Windows or Core Animation layers on macOS draw 22 petals and leaves above the page. Close requests and Ctrl/Cmd+Q start a 380 ms sweep. A repeated request immediately drops the window. Reduced motion uses a plain 130 ms fade. The film remains a separate first-run and replay experience.

On Windows a page keeps the larger of its old and new sizes while anything moves and is resized once, at rest. On macOS it is resized once, at the start. Switching containers there fades the old page out over the new one. After a slow frame the springs carry on from where they were instead of jumping ahead.

Reduced motion settles geometry immediately and stops the loops. Dividers accept keyboard changes as well as direct dragging.

On Windows the shared WebView2 environment turns off the SkiaGraphite renderer. It compiles GPU programs the first time each is drawn, which froze first-run motion for 150 to 1300 ms on the test PC. The renderer it replaces rarely passes 100 ms, and both hold every frame once warm. WebView2 requires the same browser arguments from every process that shares a profile, so quit an older floe before starting a build with different ones.

### The opening film

First run and **Replay setup** in Settings play the same film. "Welcome to floe" is written on paper, a gust of cherry blossom covers it and leaves 流氷 behind, and the camera flies through a stroke of 氷 to the landscape at the present hour. It uses no pictures, video or sound.

- The landscape is seven canvases, painted once in small steps while the paper hides them. After that they only move, each by its own depth. A new ink, appearance or window size paints a fresh set and fades it in.
- One canvas on top draws the paper, the ink and the petals. The kanji is cut out of nine sheets placed one behind the other, and a single `dive` spring carries the camera through all of them.
- The gust is one `gust` spring moving about a thousand small pictures across a canvas of its own: handfuls of petals packed until nothing shows between them, loose ones at the edges and single ones ahead and behind. The words change at the halfway point, when the middle of the gust hides them completely. No other petal passes in front of the paper.
- Setup sits over the same landscape. About ninety petals and leaves on one canvas cross the window in 900 ms on the sidebar's curve, and a soft mask changes the page along their thickest part. The canvas is hidden between turns and released afterwards. Before the first page comes in, all of them are drawn once at 0.5% opacity, which keeps shader compilation out of the turns. The film has an opaque ground of its own, so the surface of the window never shows at an edge. The field on the last page becomes the search field of the first new tab, while the painted landscape fades into the picture behind it. Then the film canvases are released.
- Skip, Escape, Enter or Space ends the film from any moment. Before the light comes through, the paper dissolves. After that, the camera finishes its flight faster.
- Graphics drivers compile a program the first time each kind of drawing is used. The film draws three unseen frames of the flight and one wash of the wordmark, and shows the gust almost transparent, while the page is still blank, so those pauses happen before it starts.
- Under reduced motion there is no film and nothing loops. Setup appears over a still landscape and its pages fade.
