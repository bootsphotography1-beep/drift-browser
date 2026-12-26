# floe v0.2 architecture

floe runs one Tao event loop. Rust owns tab identity, workspace selection, geometry, filtering, and the lifetime of native views. Wry calls WebView2 on Windows and WKWebView on macOS. The operating system supplies and updates the rendering engine. The app ships no Electron, Chromium or Firefox distribution. Extensions are out of scope for v1.

## Composition and trust

Each window has a local chrome view, zero to four visible page views, and a temporary command view. Blank tabs use the local view. The palette is a separate native child so it can appear above all native pages without resizing them. Dismissing it drops that handle. Local HTML, CSS and JavaScript compile into the executable. No front-end server or JavaScript package manager is required.

- The local document allows one initial navigation. WebView2 reports its in-memory HTML as a data URL. The local content security policy forbids network assets, frames, forms and base URL changes. Tab titles and labels go into text nodes. Only local documents can submit browser commands.
- Native callbacks post events to Tao. A page can report only document readiness, focus, scroll, media activity and possible edits. Treat these as untrusted hints. A report is scoped to its source tab. A hidden view cannot take focus. Remote documents never receive the local command handler.
- Navigation accepts HTTP and HTTPS without embedded credentials. Explicit searches use DuckDuckGo. floe sends no suggestions while typing. Page-initiated pop-ups and downloads are disabled in this scaffold. The engine owns certificates, site storage, process isolation and web compatibility. Workspaces share site data.
- The library contains deterministic state and policy modules. A workspace always has a tab. Each workspace owns one to four distinct visible tab IDs including the active tab. Selecting another visible pane preserves their order. Selecting a hidden tab replaces the focused pane. Closing the last tab creates a fresh blank tab. Pins affect presentation within a workspace.

## Chrome and window layout

Slate follows the system through the live CSS media query for preferred color scheme. The navigation row carries the brush mark and a drag area. The first-run screen pairs the mark with its original lowercase lettering. The build embeds transparent PNGs in the local document. The same media query chooses the window and Dock icons. macOS keeps the traffic lights on a transparent title bar with full-size content. Windows uses a frameless Tao window with chrome buttons for native minimize, maximize, restore and close commands and resize targets along the edges.

The first-run dialog and Sidebar settings share a preview. Saving replaces a single JSON file at `%LOCALAPPDATA%/floe/preferences.json` or `~/Library/Application Support/floe/preferences.json` and updates other open windows. Missing or invalid preferences reopen setup. The file stores only the sidebar behavior. Push narrows the native page while Overlay clips its left edge with a Windows region or a containing NSView. The page keeps its viewport width in Overlay.

Rust supplies the occupied cells on a 2 × 2 grid. The first split bisects the window vertically. The third pane goes below the second and the fourth below the first. A fifth drop leaves the set unchanged. Pointer capture keeps the drag with the sidebar when it crosses native page bounds. The local view reports animated rectangles through ResizeObserver. Rust places the corresponding native children, leaving an eight-pixel gap for each accessible separator.

On a Mac drag, floe checks the Wield app bundle, the current user's running executable excluding the calculator worker, and the explicit `windowManagementEnabled` flag. floe only reads Wield state. Missing or ambiguous evidence uses in-window splitting, as does Windows. With Wield active, floe creates a real window, moves the WKWebView container and its callback route or sleeping snapshot, and closes the source tab. Native window creation failure falls back to splitting. The app caps these windows at four. Wield decides the layout. The flag is a proxy for automatic tiling, so a standalone window remains usable if Wield declines it. The minimum Mac window is 360 × 320 points.

## Upgrades

The floe sidebar setting takes precedence. When it is absent or invalid, the app reads the previous installation’s preference, saves a copy to the current location and leaves the old file intact. A read-only destination still permits loading the old setting.

New Windows profiles use `%LOCALAPPDATA%/floe/WebView2`. When the previous executable’s WebView2 directory exists beside the new binary, the browser continues using it in place. On macOS the packaged app uses `org.floe.browser` and the command-line executable uses `floe`. Before creating a view, the Mac host copies the matching prior WebKit website data and HTTP storage into a new profile once, preferring the latest bundle when multiple earlier bundles exist. Existing profiles stay separate. Quit older versions before upgrading to avoid copying data during a write. The runtime may require a new sign-in for credentials tied to a particular application identity.

## Memory policy

The **20–40 MB** goal applies to the idle release host process. Measure the entire process tree separately, including the OS browser, GPU, networking and renderer processes. A lightweight host does not guarantee a particular system footprint.

1. Keep native handles out of the durable tab model. Create a content view only for a visible nonblank page. Windows views share the WebView2 environment. WebKit uses its default website data store.
2. On switching, hide inactive views. Reconcile on state transitions and every five seconds. Drop eligible views hidden for two minutes or longer, then the oldest excess over two hidden views. Visible panes, views awaiting rule installation, pages reporting active media and pages with possible unsaved edits are protected. Protected views count toward the limit and can exceed it. Pinning alone never protects a renderer.
3. Sleep retains a URL, title, workspace, pin state and a four-byte vertical scroll snapshot. No screenshot, page DOM or JavaScript heap is retained by floe. Dropping the view releases its native controller. The runtime can keep caches and pooled processes alive. The target is near-zero incremental renderer cost per sleeping tab.
4. Waking creates a fresh filtered view, reloads the URL and attempts to restore the scroll offset after load. Back/forward history, POST bodies, form values, media state and app state are lost. Main-frame edit and media detection is best effort. A site can suppress or spoof hints. Closing tabs or quitting can still lose work. Session metadata is memory-only.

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

## Design status

The working direction is Slate, with a system-colored rail that expands on hover and a centered command palette. Keep the query anchored as results change, soften the scroll edge and show immediate press feedback. These choices draw on Sean Galt's [search study](https://x.com/seanaiux/status/2135861004319744284), Michael Nowak's [quiet control details](https://x.com/mnowakdesign/status/2131418498484375829) and Emil Kowalski's interaction guidance. Transitions use `cubic-bezier(0.65, 0, 0.35, 1)`. The split handle tracks the pointer directly and accepts arrow keys. Reduced motion disables transitions. The grip appears on hover, keyboard focus or an active drag.
