<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/floe-logo-dark.png">
    <img src="assets/floe-logo.png" width="176" alt="floe">
  </picture>
</h1>

An experimental desktop browser built in Rust with [Tao](https://github.com/tauri-apps/tao) and [Wry](https://github.com/tauri-apps/wry). floe uses WKWebView on macOS and WebView2 on Windows. It ships no bundled browser engine.

**v0.2 is a development build.** Use it for testing. Workspaces and pins last for one session. Sleeping tabs reload their URLs and may lose unsaved state. Pop-ups and downloads are disabled. There are no extensions. See the [architecture and limits](docs/architecture.md).

## Run

Install [stable Rust](https://rustup.rs/) and the native build tools for your platform.

- **macOS** requires the Xcode command line tools. WebKit ships with macOS.
- **Windows** requires the WebView2 Evergreen Runtime. Use the MSVC Rust toolchain with Visual Studio C++ Build Tools, or the x86-64 GNU toolchain with matching binutils. The GNU build needs an assembler, dlltool, windres and its C preprocessor on PATH. Use a matching linker for your Rust toolchain. For standalone GNU launches, copy the matching `WebView2Loader.dll` from the webview2-com-sys build output alongside the executable. Cargo supplies the native search path for `cargo run`.

```sh
cargo check --locked
cargo test --locked
cargo run --locked
```

On macOS, run `sh tools/macos-app.sh debug` and then `open target/debug/floe.app` to launch the locally signed bundle with its Dock icon. Omit `debug` for a release build under `target/release`. On Windows, Cargo embeds both icon variants in `floe.exe`.

An optional HTTP(S) URL opens in the first tab. For example, run `cargo run --locked -- https://example.org/`. Set `FLOE_DIAGNOSTICS=1` to log startup, filter installation and page-load milestones without logging addresses.

## Controls

Use ⌘ on macOS or Ctrl on Windows.

| Shortcut | Action |
| --- | --- |
| ⌘/Ctrl + K | Search commands and tabs in the centered palette |
| ⌘/Ctrl + L | Edit the address or submit a DuckDuckGo search |
| ⌘/Ctrl + T / W | Open / close a tab |
| ⌘/Ctrl + R | Reload |
| ⌘/Ctrl + S | Cycle expanded, compact and hover-expand modes |
| ↑ / ↓, Enter, Esc | Select, run or dismiss a command |

On first launch, try the interactive preview. **Overlay** keeps the page the same size under the expanding sidebar. **Push** resizes the page to fit. Revisit **Sidebar settings** from the bottom of the rail or the command palette. The choice persists across launches. The chrome follows system appearance.

Hover over the rail to reveal titles. Use the workspace button to create or switch spaces and the pin button to keep a tab in Essentials. Drag an empty part of the navigation row to move the window.

Drag a tab from the sidebar onto the page to split the view. Two tabs sit side by side. A third splits the right side, and a fourth forms a grid. Close a pane to make room for another. Hover over the gap or focus it with Tab to reveal the grip. Drag to resize, use the arrow keys or double-click to center. The command palette also opens or exits Split View.

On macOS with Wield running and window management enabled, a drag detaches the tab into a new native window. Wield chooses its position. The palette still opens an in-window split. floe can open up to four native windows this way.

floe unloads eligible hidden tabs after two minutes or when more than two are hidden. A moon marks a sleeping tab. The built-in [starter list](assets/blocklist.txt) blocks a small set of advertising and tracking hosts.

## Artwork

The [official source](assets/floe-logo-source.png) supplies the brush mark, wave and lettering. The chrome, onboarding and running app icons follow the system appearance. The repository includes the generated files. To regenerate them after an artwork change, install Pillow and NumPy in a Python environment and run `python3 tools/brand.py`.

## License

[MIT](LICENSE)
