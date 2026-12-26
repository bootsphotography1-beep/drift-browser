# Drift

An experimental desktop browser built in Rust with [Tao](https://github.com/tauri-apps/tao) and [Wry](https://github.com/tauri-apps/wry). Drift uses WKWebView on macOS and WebView2 on Windows. It ships no bundled browser engine.

**v0 is a development build.** Use it for testing. Workspaces and pins last for one session. Sleeping tabs reload their URLs and may lose unsaved state. Pop-ups and downloads are disabled. There are no extensions. See the [architecture and limits](docs/architecture.md).

## Run

Install [stable Rust](https://rustup.rs/) and the native build tools for your platform.

- **macOS** requires the Xcode command line tools. WebKit ships with macOS.
- **Windows** requires the WebView2 Evergreen Runtime. Use the MSVC Rust toolchain with Visual Studio C++ Build Tools, or the x86-64 GNU toolchain with matching binutils. The GNU build needs `as.exe` and `dlltool.exe` on PATH. You can use those two utilities with Rust's bundled linker. For standalone GNU launches, copy the matching `WebView2Loader.dll` from the webview2-com-sys build output alongside the executable. Cargo supplies the native search path for `cargo run`.

```sh
cargo check --locked
cargo test --locked
cargo run --locked
```

An optional HTTP(S) URL opens in the first tab. For example, run `cargo run --locked -- https://example.org/`. Set `DRIFT_DIAGNOSTICS=1` to log startup, filter installation and page-load milestones without logging addresses.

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

Hover over the rail to reveal titles. Open the workspace button to create or switch spaces. Pin the current tab to Essentials with the pin button. Split View pairs it with a neighbor or creates a second blank tab. Drag the divider, use the arrow keys when focused, or double-click to center it.

Drift unloads eligible hidden tabs after two minutes or when more than two are hidden. A moon marks a sleeping tab. The built-in [starter list](assets/blocklist.txt) blocks a small set of advertising and tracking hosts.

## License

[MIT](LICENSE)
