# floe Prototype C verification

26 December 2026 · local branch `feat/floe-prototype-c-impl-2026-12-26` · parent `e4fdbbbd8203913f6443e2692b9f54038f0a0bec` (origin/staging)

## What changed

The Rust/Tao browser uses the original first-run film and an editable onboarding letter. Ordinary tabs and the address bar use Work Sans. Ctrl/Cmd+K opens a focused 664 × 276 maximum palette. The letter and Settings share saved ink, appearance, material, tab position and sidebar behavior. The referral stays local. New profiles start docked. Existing saved choices take precedence.

The 256 px sidebar gives the page 248 px back when hidden. An 8 px target remains. A peek leaves the viewport at its expanded width. The sidebar uses cubic-bezier(.65,0,.35,1) and keeps the current position on reversal. Blank tabs request just the selected WebP from the host. The CSS background fades for 480 ms and releases its image. A native sibling page can cover that fade as soon as it is ready.

At the time, the local icon table matched the approved Prototype C file byte-for-byte. Icons have been added since. SHA-256 was `4CD606CB6344661B6E895B97950579796EBC82BFA0261B213BE56956BA3E1443`. The supplied reference credits Laris Lite by Thestudios, Figma node 1:5513, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), for 15 Lucide icons and the measurements. The split and maximize outlines are Lucide columns-2 and square. See [license](assets/LUCIDE-LICENSE.txt).

## Windows release results

WebView2 with a loopback page, fresh per-process profiles, 1220 × 800 window, 144 Hz display, RTX 4070 SUPER. The baseline executable was built before editing and retained in the ignored target directory. Both runs used the same GNU toolchain and harness. Startup includes process launch with diagnostics and remote debugging enabled. Native ready records receipt of the chrome init trace. CDP ready requires attached DevTools and populated chrome state. The OS file cache was left alone.

| Measurement | Staging | Prototype C |
| --- | ---: | ---: |
| Release executable, bytes | 2,155,520 | 2,298,368 |
| Fresh processes | 5 | 12 |
| Median native ready, ms | 774.77 | 776.16 |
| Median CDP ready, ms | 867.97 | 926.25 |
| Initial host RSS / private, MiB | 24.71 / 5.34 | 24.52 / 4.84 |
| Initial tree private / summed RSS, MiB | 337.24 / 535.38 | 284.71 / 501.37 |
| First hide to first changed value, ms | 4.4 | 6.9 |
| First hide worst interval, ms | 10.5 | 21.7 |
| First hide completion, ms | 280.7 | 322.7 |
| Hide median / p95 / max, ms | 6.9 / 9.6 / 17.3 | 6.9 / 9.0 / 21.7 |
| Show median / p95 / max, ms | 6.9 / 8.4 / 20.6 | 6.9 / 8.3 / 16.7 |
| Glass hover median / p95 / max, ms | no equivalent | 6.9 / 8.6 / 29.5 |
| Host CPU during motion, % of one core | 34.02 | 34.87 |
| Median close through process exit, ms | 74.53 | 487.81 |

The old compact rail and the new hidden rail have different endpoints and timings. The baseline cycled five times. The new run cycled 25 times and included floating glass. CPU covers the Rust host only. First hide was included without a warm-up toggle. Neither release run reproduced the prototype's 100 ms pause. First response and the worst first-hide interval increased against staging. Hiding now takes a deliberate 320 ms. Frame intervals use the chrome animation clock. The p95 convention is sorted index floor(0.95 × (n − 1)). Neither that clock nor host animation updates measure scanout or guarantee locked 120 fps.

### Optimization pass

- Build-time assembly removes per-window document substitution. Three compressed assets total 235,554 bytes. The executable grew 142,848 bytes (6.63%) over staging and fell 19,968 bytes from the earlier 2,318,336-byte implementation.
- The sidebar moves as a dedicated transform layer. The host coalesces pending placements, caches view bounds and updates clips separately. The native page covers external shadows, so the new rim avoids compiling those effects on the first hover.
- An earlier release with SVG refraction recorded 14.4 / 21.0 / 160.5 ms median / p95 / max over 89 hover intervals. The final 1,641 intervals measured 6.9 / 8.6 / 29.5 ms. The tests have different sample counts. A downsampled strip and a displaced 20 px rim now move on the compositor. On Windows, previews are in memory, refreshed on entry and observed scrolling, and dropped on exit. Video and other continuously changing content can look stale. macOS uses live NSGlassEffectView on 26 and NSVisualEffectView on older systems.
- Each window gets 22 petals and leaves. A single temporary click-through DIB replaces per-sprite Windows surfaces. Core Animation layers cover WKWebView on Mac. No new renderer is needed for petals. A second close skips the remaining animation. The UI test measured 173.47 ms through complete process teardown on double close.

## Stress run

- 25 hide/show pairs (1,178 hide and 1,174 show intervals) and 25 glass enter/leave pairs. Each peek checked that a sample arrived and the page width stayed fixed.
- 10 rounds in 39.57 s. Each opened 16 blank tabs in a burst, closed all 16, loaded three fresh native pages, verified 2, 3 and 4 settled panes with host layout acknowledgements, returned to one pane, and closed the three pages. Total 160 blank and 30 native tabs opened and closed, 30 split additions and 10 collapses. Median / p95 / max for each 32-operation blank burst measured 615.89 / 669.90 / 673.38 ms.
- Peak sampled host RSS / private 24.74 / 4.70 MiB. Peak sampled tree private / summed RSS 707.56 / 795.04 MiB. Samples were taken at checkpoints. Summed working sets can count shared pages repeatedly.
- After 130 s (27 samples), host RSS / private went from 24.69 / 4.67 to 24.67 / 4.61 MiB. Tree private / summed RSS fell from 595.24 / 629.88 to 295.98 / 529.38 MiB. The final tree private value was still 11.27 MiB above the initial reading. No sustained growth was detected in this window. The harness flags growth of 10 MiB host RSS, 5 MiB host private or 32 MiB tree private between the first and last five sample medians. These are regression thresholds chosen for this test.
- All 12 processes logged opening and closing updates and exited successfully. Counts measure native animation updates, including the initial frame. Close timing stops before WebView teardown.

| Gust | Duration ms, min / median / max | Updates, min / median / max | Updates per second, min / median / max |
| --- | ---: | ---: | ---: |
| Open | 1100 / 1100.115 / 1100.999 | 108 / 110 / 112 | 98.164 / 100 / 101.818 |
| Close | 380.001 / 380.001 / 381.758 | 29 / 33 / 44 | 76.316 / 86.62 / 115.789 |

## Commands and outputs

PowerShell, Windows GNU Rust 1.101.0, with w64devkit on PATH. The release loader copy is for standalone execution. The baseline is the saved release of the parent revision. Test logs below omit the individual first-hide intervals, which are summarized above.

```powershell
$env:RUSTFLAGS = "-C link-self-contained=yes"
cargo fmt --check
cargo check --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked
cargo build --release --locked
Copy-Item (Get-ChildItem target/release/build/webview2-com-sys/*/out/x64/WebView2Loader.dll | Select-Object -First 1).FullName target/release/
uvx ruff format --check tools/perf.py
uvx ruff check tools/perf.py
uv run --with psutil --with websocket-client python -u tools/perf.py --ui
uv run --with psutil --with websocket-client python -u tools/perf.py --exe target/release/base.exe --cycles 5
uv run --with psutil --with websocket-client python -u tools/perf.py --stress --loops 25 --rounds 10 --soak 130 --cycles 12
uv run --with psutil --with websocket-client python -u tools/perf.py --lifecycle
git diff --check
git diff --cached --check
```

Windows commands exited 0. Rust results follow. The final strict Clippy check passed after naming the cached viewport type.

```text
$ cargo fmt --check
exit 0
$ cargo check --locked
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1.98s
exit 0
$ cargo test --locked
    Finished `test` profile [unoptimized + debuginfo] target(s) in 4.83s
test result: ok. 73 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.11s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
exit 0
$ cargo clippy --locked --all-targets -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 3.19s
exit 0
$ cargo build --locked
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 9.13s
exit 0
$ cargo build --release --locked
    Finished `release` profile [optimized] target(s) in 56.68s
exit 0
```

macOS used a temporary source archive with no app launch or simulator. The code compiled natively and the temporary build directory was removed. The only later Rust edit was a Windows-only tuple alias.

```sh
cargo check --locked && cargo test --locked --quiet && cargo build --locked
```

```text
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1.61s
test result: ok. 72 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.68s
```

### UI and lifecycle checks

```text
bytes 2298368
PASS intro skip, six letter controls, tab position, solid material, appearance, referral, blank focus
PASS settings glass, 3 pinned tiles, 480 ms CSS fade, real edge hover and page reclaim
PASS compact focused search palette
PASS continuous reversal, instant reduced motion layout
second close press to exit ms 173.47
bytes 2298368
PASS uninterrupted film to interactive letter and new tab
PASS window floe: gust closing=true frames=43 elapsed_us=380001
PASS sidebar 24 dimensions, 17 icons and scenery cleared [256, 8, 14, 12, 232, 36, 38, 8, 10, 16, 10, 14, 20, 12, 16, 10, 16, 6, 16, 36, 12, 32, 40, 8]
PASS sidebar 24 dimensions, 17 icons and scenery cleared [256, 8, 14, 12, 232, 36, 38, 8, 10, 16, 10, 14, 20, 12, 16, 10, 16, 6, 16, 36, 12, 32, 40, 8]
PASS quit floe: gust closing=true frames=44 elapsed_us=380001
PASS sidebar 24 dimensions, 17 icons and scenery cleared [256, 8, 14, 12, 232, 36, 38, 8, 10, 16, 10, 14, 20, 12, 16, 10, 16, 6, 16, 36, 12, 32, 40, 8]
PASS sidebar 24 dimensions, 17 icons and scenery cleared [256, 8, 14, 12, 232, 36, 38, 8, 10, 16, 10, 14, 20, 12, 16, 10, 16, 6, 16, 36, 12, 32, 40, 8]
PASS reduced floe: gust closing=true frames=16 elapsed_us=130000
```

### Staging baseline

```text
bytes 2155520
idle MiB (host RSS/private, tree private/summed RSS) [24.71, 5.34, 337.24, 535.38]
host motion CPU % of one core 34.02
show ms {'n': 250, 'median': 6.9, 'p95': 8.4, 'max': 20.6}
hide ms {'n': 201, 'median': 6.9, 'p95': 9.6, 'max': 17.3}
after motion [24.72, 5.34, 376.99, 575.21]
cycle 1 894.14 136.64 []
cycle 2 916.14 84.71 []
cycle 3 830.74 74.53 []
cycle 4 867.97 71.81 []
cycle 5 833.96 71.93 []
fresh process to native chrome ready ms {'n': 5, 'median': 774.77, 'p95': 816.26, 'max': 865.23}
fresh process to CDP chrome ready ms {'n': 5, 'median': 867.97, 'p95': 894.14, 'max': 916.14}
close to exit ms {'n': 5, 'median': 74.53, 'p95': 84.71, 'max': 136.64}
```

### Release stress output

Memory columns are host RSS, host private, process tree private and summed tree RSS, all in MiB. Cycle columns are process number, CDP-ready time in ms, close-to-exit time in ms, then native transition logs. The run used loopback fixture pages, the bundled chrome and real WebView2 children. Tab operations used chrome IPC. Split checks waited for the layout acknowledgement and settled pane edges. The separate UI run used a pointer event for edge hover.

```text
bytes 2298368
idle MiB (host RSS/private, tree private/summed RSS) [24.52, 4.84, 284.71, 501.37]
PASS sidebar 24 dimensions, 17 icons and scenery cleared [256, 8, 14, 12, 232, 36, 38, 8, 10, 16, 10, 14, 20, 12, 16, 10, 16, 6, 16, 36, 12, 32, 40, 8]
host motion CPU % of one core 34.87
show ms {'n': 1174, 'median': 6.9, 'p95': 8.3, 'max': 16.7}
hide ms {'n': 1178, 'median': 6.9, 'p95': 9, 'max': 21.7}
hover ms {'n': 1641, 'median': 6.9, 'p95': 8.6, 'max': 29.5}
after motion [23.97, 3.85, 402.53, 578.14]
round 1 MiB [24.45, 4.69, 588.55, 618.5]
round 2 MiB [24.45, 4.14, 598.82, 624.82]
round 3 MiB [24.54, 4.7, 593.12, 625.87]
round 4 MiB [24.57, 4.7, 590.13, 625.39]
round 5 MiB [24.71, 4.7, 605.29, 627.8]
round 6 MiB [24.72, 4.7, 605.11, 633.7]
round 7 MiB [24.71, 4.7, 620.46, 637.27]
round 8 MiB [24.68, 4.67, 602.13, 629.57]
round 9 MiB [24.68, 4.66, 591.44, 628.11]
round 10 MiB [24.69, 4.67, 595.24, 629.88]
stress duration s 39.57 16+16 burst ms {'n': 10, 'median': 615.89, 'p95': 669.9, 'max': 673.38}
peak sampled MiB [24.74, 4.7, 707.56, 795.04]
closed 160 blank tabs and 30 native tabs
idle 0 s MiB [24.69, 4.67, 595.24, 629.88]
idle 5 s MiB [24.69, 4.67, 514.79, 602.4]
idle 10 s MiB [24.69, 4.67, 449.61, 537.84]
idle 15 s MiB [24.69, 4.67, 449.69, 537.94]
idle 20 s MiB [24.68, 4.67, 449.32, 537.57]
idle 25 s MiB [24.68, 4.67, 446.09, 536.84]
idle 30 s MiB [24.68, 4.67, 445.96, 536.77]
idle 35 s MiB [24.68, 4.67, 445.96, 536.77]
idle 40 s MiB [24.68, 4.67, 446.26, 537.06]
idle 45 s MiB [24.68, 4.67, 446.02, 536.9]
idle 50 s MiB [24.68, 4.67, 445.97, 537.42]
idle 55 s MiB [24.68, 4.67, 294.25, 527.06]
idle 60 s MiB [24.68, 4.67, 294.28, 527.09]
idle 65 s MiB [24.68, 4.64, 294.24, 527.15]
idle 70 s MiB [24.68, 4.64, 294.14, 527.06]
idle 75 s MiB [24.68, 4.64, 294.15, 527.08]
idle 80 s MiB [24.68, 4.64, 294.15, 527.07]
idle 85 s MiB [24.68, 4.64, 294.11, 527.06]
idle 90 s MiB [24.68, 4.64, 294.25, 527.2]
idle 95 s MiB [24.68, 4.64, 295.92, 528.91]
idle 100 s MiB [24.68, 4.64, 295.92, 528.91]
idle 105 s MiB [24.68, 4.64, 295.92, 528.91]
idle 110 s MiB [24.68, 4.64, 295.08, 528.17]
idle 115 s MiB [24.68, 4.64, 295.08, 528.17]
idle 120 s MiB [24.68, 4.64, 295.08, 528.16]
idle 125 s MiB [24.68, 4.64, 293.79, 526.87]
idle 130 s MiB [24.67, 4.61, 295.98, 529.38]
idle delta MiB [-0.02, -0.06, -299.26, -100.5]
idle last-five minus first-five medians MiB [-0.01, -0.03, -154.61, -9.77]
PASS stress
cycle 1 874.19 499.11 ['floe: gust closing=false frames=111 elapsed_us=1100030', 'floe: gust closing=true frames=44 elapsed_us=380001']
cycle 2 995.55 495.51 ['floe: gust closing=false frames=108 elapsed_us=1100205', 'floe: gust closing=true frames=29 elapsed_us=380001']
cycle 3 946.51 484.54 ['floe: gust closing=false frames=112 elapsed_us=1100001', 'floe: gust closing=true frames=32 elapsed_us=380428']
cycle 4 899.12 489.44 ['floe: gust closing=false frames=111 elapsed_us=1100999', 'floe: gust closing=true frames=32 elapsed_us=380001']
cycle 5 921.95 491.6 ['floe: gust closing=false frames=110 elapsed_us=1100000', 'floe: gust closing=true frames=33 elapsed_us=380001']
cycle 6 970.69 481.5 ['floe: gust closing=false frames=110 elapsed_us=1100207', 'floe: gust closing=true frames=33 elapsed_us=381758']
cycle 7 888.44 500.83 ['floe: gust closing=false frames=112 elapsed_us=1100085', 'floe: gust closing=true frames=32 elapsed_us=380001']
cycle 8 928.49 486.19 ['floe: gust closing=false frames=110 elapsed_us=1100146', 'floe: gust closing=true frames=33 elapsed_us=380001']
cycle 9 933.0 496.53 ['floe: gust closing=false frames=110 elapsed_us=1100001', 'floe: gust closing=true frames=32 elapsed_us=380001']
cycle 10 924.01 485.83 ['floe: gust closing=false frames=110 elapsed_us=1100904', 'floe: gust closing=true frames=33 elapsed_us=380196']
cycle 11 914.59 483.01 ['floe: gust closing=false frames=110 elapsed_us=1100001', 'floe: gust closing=true frames=33 elapsed_us=380001']
cycle 12 934.81 485.96 ['floe: gust closing=false frames=109 elapsed_us=1100457', 'floe: gust closing=true frames=33 elapsed_us=380034']
fresh process to native chrome ready ms {'n': 12, 'median': 776.16, 'p95': 831.11, 'max': 834.95}
fresh process to CDP chrome ready ms {'n': 12, 'median': 926.25, 'p95': 970.69, 'max': 995.55}
close to exit ms {'n': 12, 'median': 487.81, 'p95': 499.11, 'max': 500.83}
```

Not checked: macOS runtime visuals, windowShouldClose and Cmd+Q on a live Mac, Dock or system termination, physical display presentation timing, GPU utilization, disk-cold startup, long-running real-world sites, assistive technologies, touch and multi-day leak behavior.

# Setup, site icons and search

26 December 2026 · on top of `8e4f19f3`

- The poem shows one line at a time with a 900 ms cross-fade. Six pages follow, one at a time: ink and light, font, material, tabs, where you heard about floe, and "take me to ____". Petals and leaves cross the window on cubic-bezier(.65,0,.35,1) at every change of page, and the other way for Back.
- The fonts are Work Sans, Literata and Klee One. Literata and Klee One leave the host the first time they are shown.
- Tabs show real site icons and keep them across a restart. Google is the default search engine, with Bing, DuckDuckGo and Brave in Settings.
- The start page had a 1 px outline around the whole viewport (`.pane.empty`). It is gone. The 1 px DWM frame now has floe's canvas color.

### Compared with 8e4f19f3

Two alternating runs per build of `tools/perf.py --cycles 4 --loops 6`, same PC as above, nothing else running from this task on it.

| Measurement | 8e4f19f3 | This build |
| --- | ---: | ---: |
| Release executable, bytes | 2,298,368 | 2,420,736 |
| Median native ready, ms | 824.39 / 772.56 | 796.61 / 779.52 |
| Median CDP ready, ms | 978.93 / 920.61 | 944.71 / 941.25 |
| Initial host private, MiB | 4.74 / 4.89 | 4.98 / 5.03 |
| Initial tree private, MiB | 287.18 / 285.99 | 288.10 / 290.83 |
| Hide p95 / max, ms | 9.9 / 23.7, 9.5 / 20.8 | 9.1 / 15.0, 9.1 / 14.0 |
| Show p95 / max, ms | 8.8 / 14.6, 8.0 / 20.8 | 8.0 / 11.9, 7.9 / 10.6 |
| Glass hover p95 / max, ms | 9.3 / 24.4, 8.4 / 23.7 | 9.3 / 21.5, 8.8 / 21.9 |
| Median close to exit, ms | 487.52 / 495.17 | 487.15 / 493.12 |

The executable grew 122,368 bytes (5.3%), mostly two fonts and three icons.

### Outer pixel, read from the screen in dark mode

| | Left | Top |
| --- | --- | --- |
| 8e4f19f3 | 49, 54, 62 | 49, 54, 64 |
| Border removed (rejected) | 84, 84, 84 | 84, 84, 84 |
| This build, canvas `#040F22` | 4, 15, 34 | 4, 15, 34 |

### Checks

`cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` (74 + 9 on Windows, 73 + 10 on macOS 27), debug and release builds, `ruff check`, `ruff format --check` and `git diff --check` pass. The four UI runs below ran at the same time on the release build, so their frame times include each other.

```text
$ python tools/perf.py --setup
bytes 2420736
PASS poem, one line at a time with a cross-fade: ['I write in Gunjō ultramarine,', 'in a plain hand,', 'on frosted glass,', 'by the sky outside.', 'It is already true. Change any word.']
  to page 1 slowest frames ms [20, 20, 22]
  to page 2 slowest frames ms [36, 40, 58]
  to page 3 slowest frames ms [20, 21, 71]
  to page 4 slowest frames ms [12, 15, 17]
  to page 3 slowest frames ms [19, 19, 20]
  to page 4 slowest frames ms [9, 10, 11]
  to page 5 slowest frames ms [8, 8, 8]
  to page 6 slowest frames ms [23, 24, 25]
PASS three fonts, ink, light, glass, tabs, Back; wind on all 8 turns
page turn ms {'n': 856, 'median': 7.0, 'p95': 17.1, 'max': 70.7}
PASS take me to: wrong address stays, right address opens

$ python tools/perf.py --icons
bytes 2420736
first {'Local fixture|fe9b0afa6c85009f': 16, 'Google|e086956e63e74884': 32, 'Wikipedia|788c04d711c8c3de': 32, 'YouTube|113d4da87d66f923': 32, 'Local fixture|none': 'svg'}
restored {'Local fixture|fe9b0afa6c85009f': 16, 'Google|e086956e63e74884': 32, 'Wikipedia|788c04d711c8c3de': 32, 'YouTube|113d4da87d66f923': 32, 'Local fixture|none': 'svg'}
PASS own icon, globe without one, and both after a restart

$ python tools/perf.py --ui
bytes 2420736
PASS intro skip, setup, solid material, appearance, blank focus, no outline around the window
PASS settings glass, 3 pinned tiles, 480 ms CSS fade, real edge hover and page reclaim
PASS compact focused search palette
PASS continuous reversal, instant reduced motion layout
second close press to exit ms 197.89

$ python tools/perf.py --lifecycle
bytes 2420736
PASS uninterrupted film to interactive letter and new tab
PASS window floe: gust closing=true frames=44 elapsed_us=380001
PASS sidebar 24 dimensions, 17 icons and scenery cleared [256, 8, 14, 12, 232, 36, 38, 8, 10, 16, 10, 14, 20, 12, 16, 10, 16, 6, 16, 36, 12, 32, 40, 8]
PASS sidebar 24 dimensions, 17 icons and scenery cleared [256, 8, 14, 12, 232, 36, 38, 8, 10, 16, 10, 14, 20, 12, 16, 10, 16, 6, 16, 36, 12, 32, 40, 8]
PASS quit floe: gust closing=true frames=44 elapsed_us=380001
PASS sidebar 24 dimensions, 17 icons and scenery cleared [256, 8, 14, 12, 232, 36, 38, 8, 10, 16, 10, 14, 20, 12, 16, 10, 16, 6, 16, 36, 12, 32, 40, 8]
PASS sidebar 24 dimensions, 17 icons and scenery cleared [256, 8, 14, 12, 232, 36, 38, 8, 10, 16, 10, 14, 20, 12, 16, 10, 16, 6, 16, 36, 12, 32, 40, 8]
PASS reduced floe: gust closing=true frames=16 elapsed_us=130163
```

Live sites on Windows: Google results, GitHub, Hacker News, BBC, MDN, Reddit, Stack Overflow and Apple each showed their own icon. example.com, which has none, showed the globe. Words typed in the address bar opened `https://www.google.com/search?q=drift+ice+season`. On macOS a debug build saved GitHub's icon to `icons.json`.

Not checked: how setup, fonts and icons look on a Mac, screens above 100% scaling, screen readers, real mouse and touch hardware, searches on the live Bing, DuckDuckGo and Brave sites, and a repeat of the 130 s memory soak.

### Ink picker in kanji only

Setup and Settings show a round swatch beside the kanji. The heading of the ink page names the ink in kanji too. The reading and the color, such as "Gunjō, ultramarine", stay in each button's `aria-label`. `perf.py --setup` and `--ui` assert six inks without Latin letters and with a label. All four UI runs, clippy and the 74 + 9 Windows tests passed again.

Not checked: this picker on a Mac, with a screen reader or in a high-contrast theme.

# Craft overhaul: setup, Settings, containers and loading

26 December 2026 · on top of `178cdb16`

- Setup asks for the ink and the tab bar only, between the poem and "take me to ____". Font, sidebar, material, appearance and "Heard about floe" are in Settings.
- With tabs on top the sidebar button is not in the document. Containers sit at the left of the strip and change by click, arrow keys, drag or a sideways swipe.
- Settings is a list of sections and rows on three columns: icon, label, current value. Rows open in place. The dropdown and the dialog are gone.
- The container menu grows out of its label, and "New container" grows into its form.
- New tabs show skeletons for the icon, the name and the page, then swap to the real ones through a blur. A closed row fades before the gap closes.

### Compared with 8e4f19f3

Alternating runs of `tools/perf.py --cycles 4 --loops 6`, same PC, nothing else running from this task. The old build has one different sidebar offset, so its runs skip that one assertion.

| Measurement | 8e4f19f3 | This build |
| --- | ---: | ---: |
| Release executable, bytes | 2,298,368 | 2,432,000 |
| Median native ready, ms | 808.94 / 763.56 | 802.94 / 780.06 |
| Median CDP ready, ms | 963.39 / 915.66 | 958.26 / 936.20 |
| Initial host RSS, MiB | 24.52 / 24.54 | 24.40 / 24.43 |
| Initial host private, MiB | 4.88 / 4.87 | 4.35 / 4.58 |
| Initial tree private, MiB | 289.27 / 281.21 | 312.49 / 305.84 |
| Tree private after motion, MiB | 385.95 / 388.48 | 386.64 / 384.19 |
| Hide p95 / max, ms | 8.2 / 14.4, 8.4 / 18.5 | 7.9 / 13.6, 8.2 / 11.2 |
| Show p95 / max, ms | 8.3 / 10.6, 7.3 / 8.5 | 7.2 / 7.6, 8.1 / 9.9 |
| Glass hover p95 / max, ms | 7.6 / 24.5, 7.8 / 19.8 | 7.9 / 25.1, 8.4 / 24.2 |
| Median close to exit, ms | 500.88 / 491.30 | 487.84 / 491.94 |

The idle process tree is about 24 MiB larger. Most of it is GPU memory from the blur that brings a new page into focus. With one build and only that script changed, the GPU process held 109–111 MiB without it, 112–114 MiB with a plain fade and 127–129 MiB with the blur. The difference was 11 MiB after 21 seconds and 18 MiB with four pages. A smaller radius costs the same.

### Checks

`cargo fmt --check`, clippy with `-D warnings`, tests (74 + 9 on Windows, 73 + 10 on macOS), `ruff check` and `git diff --check` pass. `--setup`, `--icons`, `--ui`, `--lifecycle` and the new `--craft` pass on the release build.

```text
$ python tools/perf.py --craft
bytes 2432000
PASS settings: 11 rows on three columns, title never cut, ink wipe, container made in its own row
PASS menu grows out of its label [38, 38, 131] and its row into the form
PASS skeletons for icon, name and page, all gone when the page is there
PASS closing: the row fades, then the gap closes
PASS an address that cannot be opened shakes its field
PASS swipe follows the fingers [2134, 1660] and rubber-bands past the end
swipe frame ms {'n': 90, 'median': 6.95, 'p95': 9.6, 'max': 15.5}
PASS click, arrow keys and a flick with momentum move exactly one container
PASS the menu in the top bar makes a container too
```

`tools/perf.py --stress --rounds 5 --soak 130` closed 80 blank tabs and 15 real ones. Host RSS peaked at 25.08 MiB and was 24.65 MiB after 130 idle seconds. The process tree went from 582 to 381 MiB private and stayed there.

The real page was also drawn by WebKit on a Mac at 1220 × 800 and 700 × 520, with side tabs, a hidden sidebar and top tabs: no script errors, the whole "Settings" title visible in each, a row that opens, and support for view transitions. That view had no window, so nothing moved.

Not checked: motion, the swipe on a real trackpad and the ink wipe on a Mac, a real Mac window, pages that fail to load on a Mac (their skeletons stop after 12 seconds), screen readers and screens above 100% scaling.

## Visual direction B: liquid glass and motion

26 December 2026 · local branch `feat/floe-a1gallery-opus-b-2026-12-26` · parent `07c1fa6`

Looks came first in this pass, and an optimization pass follows if it is chosen. Setup's sheet, the search field, the container menu, Settings and the top bar are slabs of glass. The first two bend what lies behind their rim. The landscape behind a new tab moves. Setup's last line becomes the first new tab's headline and field. The container name travels between its label and its row. A new ink runs out from its drop with an uneven edge.

Same PC, release builds, one run each, 1220 × 800 at 144 Hz.

| Measurement | 07c1fa6 | This build |
| --- | ---: | ---: |
| Release executable, bytes | 2,434,560 | 2,462,208 |
| Median native ready, ms (2 starts) | 843.63 | 827.56 |
| Initial host RSS / private, MiB | 24.37 / 4.34 | 25.14 / 5.06 |
| Initial tree private, MiB | 314.80 | 330.40 |
| Tree private after motion, MiB | 357.17 | 381.18 |
| Hide p95 / max, ms | 8.9 / 14.2 | 8.6 / 10.2 |
| Glass hover p95 / max, ms | 8.1 / 22.6 | 7.3 / 62.8 |
| Setup page turn median / p95 / max, ms | 8.2 / 29.2 / 72.8 | 14.95 / 26.7 / 119.4 |

- Every resting screen measured holds a 7 ms frame: setup's pages, a new tab and Settings. The first version of the lens took 49 ms a frame, because the browser decodes the displacement map three times per frame. A map of about 28,000 pixels, stretched, looks the same and brought it back to 7 ms.
- Setup's page turns run at about 65 frames per second, half the rate of the parent.
- On a new profile the graphics driver compiles each effect the first time it is drawn. The change from setup to the first new tab then has one pause of about 350 ms (208 ms in the parent, 70 ms the second time).

`cargo fmt --check`, clippy with `-D warnings`, 74 + 9 tests, `ruff check` and `ruff format --check` pass. `--setup`, `--craft`, `--icons`, `--ui` and `--lifecycle` pass on the release build. The poem check in `tools/perf.py` now records lines from inside the page, because the landscape can take longer to paint than the first line rests.

With reduced motion on, setup, the container form, Settings and a new tab were checked in pictures: nothing runs once each has settled, and the petals stand still.

Not checked: anything on a Mac, where the lens falls back to a plain blur, screen readers, screens above 100% scaling and a real trackpad.

## Liquid glass with Direction A's setup, and new typefaces

26 December 2026 · local branch `feat/floe-b-plus-a-onboarding-2026-12-26` · parent `9896c64`

Direction B's glass, landscape, container menu and ink wipe stay. Setup takes its content from Direction A (`f711084`): the poem, ink slips in kanji only, Side or Top tabs, then "take me to ____", which still becomes the first new tab. Direction A's fix for skipping the film early came along. The parent left the film's kanji behind the first line of the poem and showed two Skip buttons.

**Browser text** uses the system typeface: SF Pro on a Mac, Segoe UI on Windows. SF Pro is not bundled, because Apple's license does not allow it. `"Segoe UI Variable Text"` is in the list because the plain name `"Segoe UI Variable"` did not resolve on this PC. Work Sans, Literata and Klee One remain choices in Settings. A profile saved with the old default follows the new one.

**Setup and the new tab's headline** use Junicode 2.003, bundled under the [SIL Open Font License](assets/fonts/OFL-Junicode.txt) and cut to 344 characters. Its forms come from 17th-century Oxford type, its italics mark the words that can be changed, and its strokes are about as heavy as the kanji in Shippori Mincho.

Same PC, release builds, one run each, one after the other, 1220 × 800 at 144 Hz.

| Measurement | 9896c64 | This build |
| --- | ---: | ---: |
| Release executable, bytes | 2,468,352 | 2,400,256 |
| Median native ready, ms (5 starts) | 815.21 | 816.45 |
| Median CDP ready, ms (5 starts) | 969.44 | 1037.64 |
| Idle host RSS / private, MiB | 25.19 / 5.13 | 23.85 / 3.89 |
| Idle tree private, MiB | 348.99 | 332.78 |
| Tree private after motion, MiB | 425.80 | 416.44 |
| Hide p95 / max, ms | 7.8 / 11.7 | 7.7 / 50.2 |
| Show p95 / max, ms | 7.2 / 9.1 | 7.2 / 7.9 |
| Glass hover p95 / max, ms | 8.1 / 56.1 | 7.4 / 39.8 |
| Setup page turn median / p95 / max, ms | 14.8 / 25.5 / 124.7 | 20.3 / 27.4 / 118.6 |

Setup's page turns are slower than the parent's, about 49 frames per second against 68 by the median. One hide had a single 50 ms frame. Nothing was optimized in this pass.

`cargo fmt --check`, clippy with `-D warnings`, 74 + 9 tests, `ruff check` and `ruff format --check` on `tools/perf.py` pass. `--setup`, `--craft`, `--icons`, `--ui` and `--lifecycle` pass on the release build. `--setup` now checks that the film has left before the first line and that the poem is drawn in Junicode. `--ui` checks the typeface really drawn in tabs and Settings, and that each other choice loads.

`--craft` timed out once at the ink wipe in Settings while five suites ran at the same time. It passed on every run after that, and the parent passed too. The cause is not known.

Not checked: anything on a Mac, including SF Pro, a real trackpad, screen readers, screens above 100% scaling, and the long memory soak.


## Step 2 performance pass, 26 December 2026

Branch `feat/floe-b-plus-a-onboarding-2026-12-26` started at `616aa0e74d531a22e4a0448d32d5f8c159554b0a`. The setup content gets a compositor layer under its moving mask. WebView2 draws a first field behind the landscape while the poem rests. The final frame reuses the evening image. Rust requests reduced memory for hidden WebView2 pages, releases the palette after 30 seconds hidden, and drops favicon data from the chrome when the last listed reference leaves. The first palette request pays for creating its native view.

Windows GNU release, fresh WebView2 profiles, 1220 by 800, loopback fixture. Times are requestAnimationFrame callback intervals in milliseconds. The blank handoff covers 2.1 seconds from the last button press. The table uses the first complete frame samples on each binary. Each sidebar run includes 15 hides. Concurrent desktop rendering increased during the final measurements, so this comparison includes machine load.

| Metric | 616aa0e | Step 2 |
| --- | ---: | ---: |
| Release EXE bytes | 2,400,256 | 2,379,776 |
| Five setup turns, median / p95 / max | 22.15 / 32.8 / 122.1 | 11.25 / 28.8 / 482.7 |
| First blank handoff, median / p95 / max | 7.0 / 17.5 / 475.8 | 7.0 / 10.0 / 186.7 |
| Hide, median / p95 / max | 6.9 / 7.7 / 15.5 | 6.9 / 7.2 / 14.0 |
| Hover, median / p95 / max | 6.9 / 7.6 / 69.6 | 6.9 / 9.0 / 72.5 |
| Idle host RSS / private MiB | 25.95 / 4.97 | 23.93 / 4.48 |
| Idle tree summed RSS / private MiB | 512.25 / 315.34 | 433.16 / 259.01 |
| Post-motion tree summed RSS / private MiB | 627.30 / 418.88 | 554.11 / 376.20 |

Summed RSS double-counts shared pages. A second run recorded setup 12.55 / 39.4 / 342.2 and a 125.3 ms handoff maximum. Large spikes remain. An earlier candidate measured setup 7.0 / 8.4 / 31.2. The baseline completed ten stress rounds with peak sampled host / tree RSS 26.27 / 880.58 MiB. The final build closed 96 blank and 18 native tabs through round six, with host / tree RSS 25.06 / 596.11 MiB at that checkpoint. The seventh round timed out waiting for a local page. No long-soak or leak-free claim.

Formatting, Clippy with warnings denied, 74 library and 9 binary tests, and Ruff passed. Five concurrent suites passed together before the last setup refinements. The final release passed standalone setup and handoff. Parallel reruns under heavy load had startup, navigation, film and swipe failures. The ink check passed in both parallel reruns. It now waits for expansion and verifies the exact Bengara hit target and persisted choice. Further Windows testing stopped at Fin's request. Mac installation evidence is recorded separately.

## Solid borders and native tiling, 27 December 2026

Branch `feat/floe-glass-clarity-slider-2026-12-26` · parent `7377ffc`

- Borders use the `--stroke` tokens. Their opacity follows Glass Clarity: as clear as before at 0, halfway at 50, opaque and one pixel wide at 100 and on solid paper.
- The Wield integration is gone, with the separate windows that existed only for it. Split View always tiles inside the window. New: ⌘/Ctrl + D, a split button on each tab's row, "Split with …" in the palette, taking out one pane, a visible grip and a focus ring. The old ring never showed around web pages.
- Tiles and dividers move on cubic-bezier(.65,0,.35,1). A dropped tab no longer carries the speed of the pointer.

`cargo fmt --check`, clippy with `-D warnings` and tests pass (71 + 11 on Windows, 71 + 13 on macOS 27). `--setup`, `--handoff`, `--icons`, `--stores`, `--ui`, `--craft`, `--lifecycle` and the new `--borders` and `--tiling` pass on the Windows release build.

Dragging the clarity slider got slower, because the borders now repaint too: median frame 7.8 to 12.1 ms against 7.0 to 9.5 ms at `7377ffc`, p95 14.6 to 16.0 ms against 10.5 to 11.8 ms.

Not checked: ⌘/Ctrl + D through a physical keyboard, dragging a tab onto the page in this pass, screen readers, screens above 100% scaling, the live Google suite and the memory soak.

## Time of day and the Frosted search bar, 27 December 2026

Branch `feat/floe-glass-clarity-slider-2026-12-26` · parent `cdebbcb`

- **Band in the search bar.** The frost under the field was masked to fade over 22 px from each edge. The field is 62 px high, so only a strip of about 18 px had full frost, and at Frosted that strip was nearly opaque. The frost now fills the field without a mask. The spread between the brightest and darkest row, light at 0 / 50 / 100, was 14 / 48 / 64 and is 6 / 4 / 2. Dark was 14 / 48 / 63 and is 3 / 3 / 4.
- **Time of day.** The landscape follows the local clock through dawn, morning, afternoon, golden hour, dusk and night, eased in between. Clouds, trees, petals, birds, fireflies, stars and the light on the water move. The headline does not.

`cargo fmt --check`, clippy with `-D warnings` and 78 + 11 tests pass on Windows. `--setup`, `--handoff`, `--icons`, `--stores`, `--ui`, `--craft`, `--lifecycle`, `--borders`, `--tiling` and the new `--scenery` pass on the release build.

| Windows, against `cdebbcb` | Before | Now |
| --- | ---: | ---: |
| Release executable, bytes | 2,438,656 | 2,785,792 |
| Idle new tab, CPU % of one core, all processes | 107 to 122 | 43 to 78 |
| Idle new tab, GPU % | 1.9 to 3.0 | 1.2 to 1.9 |
| New tab, tree private, MiB (3 runs) | about 285 | about 334 |
| After moving to a web page, tree private, MiB (3 runs) | about 341 | about 380 |
| Clarity drag median / p95 / max, ms (1 run) | 13.0 / 16.7 / 36.4 | 15.9 / 27.7 / 46.6 |
| First blank handoff p95, ms (2 runs) | 20.6, 20.0 | 27.2, 31.8 |
| Setup page turn max, ms (2 runs) | 63.8, 55.7 | 159.6, 186.9 |
| Median CDP ready, ms (3 starts) | 1148.73 | 1118.39 |

The new background costs about 49 MiB on a new tab and 39 MiB after leaving it, mostly in the GPU process. CPU was measured on the release build just before a last change to how its canvases are drawn, and memory on a debug build after it. Dragging the clarity slider, the first handoff and the worst setup page turn are slower than before.

Not checked: screens above 100% scaling, screen readers, a real clock running through a whole day, the live Google suite and the memory soak.

## Four macOS findings, 27 December 2026

Branch `feat/floe-glass-clarity-slider-2026-12-26` · parent `85d416c`

- **Pink line on closing a tab.** A CSS blur that changes every frame makes WebKit leave a magenta strip along the blurred row: 6 of 60 captured frames at `85d416c`. The pink landscape also showed through the gutter while it faded. macOS now animates only opacity and position there. Frames with such a blur, same script: 109 before, 0 now.
- **Glass.** On macOS 27 every `NSVisualEffectView` material came out flat gray in a capture, with floe's own tint removed. `NSGlassEffectView` showed the blurred desktop. It now lies under the window, the peeking sidebar, the palette and the container menu, with vibrancy as the fallback before macOS 26. The tints over it follow Glass Clarity.
- **Setup text.** 10 words or lines appeared or left within one frame on the Mac. Now 0. `--setup` checks this from now on.
- **Page frame.** A single web page reaches the window's edges. It used to be resized abruptly once the sidebar had stopped (1204 to 956 px). It now takes its final size once, at the start, under a picture of the old layout that dissolves with the slide. Switching containers cross-fades.

`cargo fmt --check`, clippy with `-D warnings` and tests pass (78 + 12 on Windows, 78 + 16 on macOS 27). `--setup`, `--handoff`, `--icons`, `--stores`, `--ui`, `--craft`, `--lifecycle`, `--borders`, `--tiling`, `--scenery` and `--google` pass on the Windows release build. The first `--setup` run failed on the new check's own frame timing. After that was corrected it passed three times.

Not checked: the finished build on the Mac's real screen, which was locked. Its glass was judged from floe's web views drawn over colors captured from the system's glass, and the pink line from the blur count, not from new captures. Also not checked: macOS before 26, reduced transparency, a physical trackpad and VoiceOver.

## Sign-in popups, 27 December 2026

Branch `feat/floe-glass-clarity-slider-2026-12-26` · parent `36202d8`

"Sign in with Google" and "Sign in with Apple" did nothing because every page refused `window.open()`. Popups now open as described in `docs/architecture.md`.

On both systems, in Personal and in a container, a page signs in with a page on another host: the popup has an opener and the container's cookie, its message arrives from the right window and origin, `window.close()` closes it and the page sees `popup.closed`. Also covered: an address set after opening, no size, closing by hand, closing the tab, a plain link, and no window without a click. On the Mac this also checks the store, the user agent, Command + W and that the closed view is released.

`cargo fmt --check`, clippy with `-D warnings` and tests pass (78 + 15 on Windows, 78 + 19 on macOS 27). All 12 UI suites pass on the Windows release build. `tools/macos-popups.sh` passed three times on macOS 27, once with `live`: Google showed its sign-in form without `disallowed_useragent`, and Apple's sign-in page loaded.

Not checked: signing in with a real account, a real site's "Sign in with Apple" button, passkeys and security keys, popups on the Mac's real screen (it was locked), several screens and full screen.

## Setup, splits, edit keys and passkeys on the Mac, 27 December 2026

Branch `feat/floe-glass-clarity-slider-2026-12-26` · parent `30e2e61`

- **Setup** starts at the ink. The old word was laid over the new one from the wrong corner, and a late answer from the host could bring it back for a moment. Now neither moves (0 px in four changes on the Mac, about 40 frames each) and choices are numbered. The blossom lights 1, 3, 4 and 5 petals.
- **Dark bar at the bottom.** Not reproduced on this build or on `30e2e61`, at any glass level or window size tried. The film now has an opaque ground of its own, so the dark surface of the window can no longer show under it.
- **Top left corner.** A single page or Settings fills the window to its edges. Tiles begin below the traffic lights when the sidebar is hidden, and native pages have the same round corners as local ones.
- **Splits.** The dark pane after closing Settings came from the floating sidebar on the Mac, which hid every pane that was not a web page. Tabs of a split share one card. Tabs can be dragged in the sidebar and the top bar. Real drags of a divider and a tab on the Mac marked no text.
- **Edit keys.** ⌘A, C, V, X, Z and ⇧⌘Z work in a page, a password field, a popup and floe's own field, and a page sees each once. The first version did nothing in pages, because tao's view answered for the page. `tools/macos-popups.sh` found that.
- **Google's second step.** The Bluetooth error needs an entitlement from Apple to fix fully. Until then floe says that it has no passkeys. See `docs/architecture.md`.

`cargo fmt --check`, clippy with `-D warnings` and tests pass (79 + 15 on Windows, 79 + 20 on macOS 27). All 13 UI suites pass on the Windows release build, `--arrange` being new. `--setup` failed now and then under load until choices were numbered, and then passed three times. `tools/macos-popups.sh` passes, also with `live`.

Not checked: a real Google account with 2-Step Verification, the dark bar on the screen where it was seen, the keys in an active window with a physical keyboard, a physical trackpad and VoiceOver.

## Moving panes, folders, calm loading and passkeys, 27 December 2026

Branch `feat/floe-splits-folders-skeleton-passkeys-2026-12-27` · parent `9d0546f`

- **Dots.** Three dots above every pane drag it to a side of the window or onto another pane, with a preview, and open a menu to swap, turn, unsplit or close.
- **Splits.** A new tab opens alone and the split stays in the list. Any of its tabs brings it back. Closing one of two leaves a full page, one of three a split of two.
- **Folders.** Create Folder and Pin Folder on a tab, a folder and empty space. Tabs go in and out by dragging or from the menu. Pinned folders outlast their tabs and a restart, in their own container.
- **Loading.** A fast page shows no skeleton lines at all. A slow one shows them after about 220 ms, one after the other, and then cross-fades. Pages with a dark color scheme used to flash white for one frame on the way. Every captured frame now stays between the start and the end.
- **Passkeys.** Windows already passed the first two checks at `9d0546f` and still does. macOS is ready for the entitlement and waits for Apple's approval. See `docs/architecture.md`.

`cargo fmt --check`, clippy with `-D warnings` and tests pass (89 + 22 on Windows, 89 + 27 on macOS 27). The UI suites pass on a Windows debug build, `--tiles`, `--folders` and `--arrival` being new. The PC was compiling other work at the time, and the usual limit of 10 seconds per wait was too short for the older build as well, so the final runs allowed 60. Under that load `--setup` failed once in four runs and `--arrival` once in five, each on frames that were not captured in time.

`--passkeys` passed completely once, with the request reaching the Windows dialog and being called back. That last step could not be repeated: a dialog left by an earlier, interrupted run was still open, and Windows shows one at a time. `tools/macos-popups.sh` passes on macOS 27, now with a page fading in, panes moved by dots and menu, the life of a split and a pinned folder. Links handed over by macOS opened in new tabs, both when they started floe and while it ran.

Not checked: passkeys on a Mac with the real entitlement, signing with a certificate and a profile, making a passkey with a real face, finger or PIN, screens above 100% scaling, a physical trackpad and screen readers.

## No Live Text over pictures on the Mac, 27 December 2026

Branch `feat/floe-thumbnail-livetext-2026-12-27` · parent `9d0546f`

Clicking a YouTube thumbnail marked the words inside the picture. WebKit has VisionKit read the picture under the pointer and lays text over it. None of WebKit's preferences, public or private, turns that off for pictures, so floe turns off the system's Live Text setting inside its own process. See `docs/architecture.md`.

| macOS 27, double click after hovering | Before | After |
| --- | --- | --- |
| Picture in floe | "WATERFALL" | nothing |
| Picture in a link in floe | "MOUNTAIN" | nothing |
| Paragraph in floe | "Paragraph" | "Paragraph" |
| Live YouTube thumbnail in a plain web view: text returned to WebKit | 1 of 1 | 0 of 1 |

The YouTube row hides the video preview that otherwise covers a hovered thumbnail. `tools/macos-popups.sh pictures` repeats the first three.

`cargo fmt --check`, clippy with `-D warnings` and tests pass (81 + 19 on Windows, 81 + 24 on macOS 27). All 14 UI suites pass on the Windows release build. Seven of them failed at first, four at a time while other builds ran (six on timing or focus, `--setup` on printing 流氷 without `PYTHONUTF8=1`), and passed two at a time.

`tools/macos-popups.sh` without an argument stops early on this Mac, at the parent revision as well: the popup comes out a pixel or more off its size (501 × 600 for 500 × 600, once 723 × 391). With that one comparison left out in a temporary copy, every part passes.

Not checked: a thumbnail on YouTube inside floe with a real pointer, text in paused videos, macOS before 27, and a Mac whose Live Text setting was changed by hand.

## Swiping between containers, 27 December 2026

Branch `feat/floe-container-swipe-smooth-2026-12-27` · parent `9d0546f`

- **Side tabs, the stutter on the Mac.** One swipe played two unrelated movements. The list that was about to leave jumped 12 px the wrong way and glided back. When the host answered, the old rows left by 28 px while the new ones faded in from another 28 px, on top of the first movement. Now nothing moves until the host has switched. Then both lists slide side by side by exactly one sidebar width, on one cubic-bezier(.65, 0, .35, 1) of 300 ms. A second swipe on the way adds to the first and nothing jumps.
- The list can no longer scroll sideways. `scrollIntoView` could have done that while the rows were still off to one side.
- The dots at the bottom stay the same elements, so their transition plays.
- **Top tabs, where the page gets the wheel events (Windows).** Momentum with a gap of more than 110 ms counted as a new swipe, and it was measured from the wrong place, so the strip turned round: next, back, next. Two events merged into one could switch twice. A stroke is now measured from where it took the strip, and what is left of one that has switched is ignored until it clearly picks up again. A strip that is let go does not pass its goal.
- A second native stroke within 120 ms is ignored. AppKit momentum was already left out.

| Windows, release build | `9d0546f` | Now |
| --- | --- | --- |
| First movement of the old list on a swipe back | 12 px the wrong way | none before the switch |
| Late momentum after one swipe, samples moving backwards | 25 | 0 |
| Merged events, one swipe from container 1 of 3 | container 3 | container 2 |
| Same flick repeated on a busy machine, wrong or late | 7 of 92 | 0 of 95 |

The new `--swipe` checks every frame of both lists, the curve, echoes, turning round, reduced motion and momentum. It fails on `9d0546f`. `cargo fmt --check`, clippy with `-D warnings` and tests pass (81 + 19 on Windows). All 14 offline UI suites pass on the release build. Some failed at first under the load of other builds and passed when repeated. `--setup` and `--craft` were compared with `9d0546f`, and `--craft` failed there too.

Not checked: anything on a Mac, including the real trackpad, WebKit's drawing of the slide and macOS tests (no Rust changed). Swipes at the side were sent through `containerStep`, the function that the Mac host calls. Also not checked: a physical Windows touchpad, very long lists, `--google` and the memory soak.

## Closed tabs and the mini player, 27 December 2026

Branch `feat/floe-audio-mini-player-2026-12-27` · parent `9d0546f`

- **Closed tabs.** On `9d0546f`, closing a tile of a split while the Mac window was covered left its page playing for as long as it was watched (6 s), view and web process alive. The host waited for a frame that a covered window never draws. Now that page is silent in 0.01 s, its view gone in 0.61 s and its process in 0.64 s. The other closes on the Mac are silent within 0.02 s. They were already released on `9d0546f`.
- **On Windows** closed pages are gone in 0.23 to 0.43 s, and in 0.79 s when the chrome draws nothing.
- **Mini player.** Play, pause, next, mute and the jump to the tab work from another tab and another container, and in a player from another site. Its limits are in `docs/architecture.md`.

`cargo fmt --check`, clippy with `-D warnings` and tests pass (85 + 20 on Windows, 85 + 25 on macOS 27). All 15 UI suites pass on the Windows debug build, `--sound` being new. `--ui`, `--tiling` and `--scenery` each failed at least once with others running beside them. `--ui` did so on `9d0546f` too. `tools/macos-popups.sh audio` passes. `tools/macos-popups.sh` stops at the size of the popup, on `9d0546f` as well; past that line everything passes.

Not checked: the everyday case in which the sound was noticed, closing during picture in picture or full screen, next on the live YouTube and Spotify sites, runtimes without native mute, the player's look on the Mac, VoiceOver and the Windows release build.

## Downloads, 27 December 2026

Branch `feat/floe-downloads-system-2026-12-27` · parent `9d0546f`

Files now arrive in Downloads, with a ring in the sidebar and a list that opens from it. `docs/architecture.md` describes how.

- **Covered on both systems with real files:** an attachment, the `download` attribute, `blob:`, `data:`, a second file of the same name, a hostile name, a known and an unknown length, cancel, a broken connection, a closed tab, a new tab and a popup that only bring a file, open, show in the folder, a missing file, clear completed, and the history after a restart.
- **Found by the suite and fixed:** WebView2 tries a broken download again, which made several rows. A popup that only brought a file never finished it. "Show in Explorer" held up the window and reported an error when Explorer was closed quickly.
- **Looked at on Windows:** the list at the side and on top, light and dark, at clarity 0, 50 and 100. On top at 0 in the dark its words were hard to read, so it has more paper there.

`cargo fmt --check`, clippy with `-D warnings` and tests pass (89 + 20 on Windows, 89 + 25 on macOS). `tools/macos-downloads.sh` and `tools/macos-popups.sh` pass on the Mac. On the Windows release build the default run and all 15 UI suites pass, `--downloads` being new.

Three things failed now and then:

- `--setup` counts a word that has not left yet. It failed 3 of 10 times here and 2 of 10 times on the unchanged parent, run side by side.
- `tools/macos-popups.sh` sometimes found a popup of the wrong size, also on the unchanged parent. The last two runs passed.
- Earlier in the work the first download of `--downloads` ended several times with WebView2's reason 1, a file error, although every byte had arrived. The cause was not found. It has not come back in the last 14 or more runs, nine of them directly after a build. floe shows such a file as "Didn't finish".

Not checked: the look of the list on the Mac's screen, a download that needs a sign-in on a real site, very large files, a full disk, a Downloads folder moved to another drive or to OneDrive, macOS before 26, reduced transparency, VoiceOver and Narrator.

## Popup or tab, 27 December 2026

Branch `feat/floe-popup-vs-tab-routing-2026-12-27` · parent `836f3d1`

On macOS every `window.open()` without a size became a bare window, YouTube Studio among them. Now only a page that asks for a popup, or the answering step of a sign-in at Google, Apple, Microsoft or GitHub, gets one. The rest are tabs in the same container that keep their opener. See `docs/architecture.md`.

- **Before the change** the new tests failed on both systems: on macOS a plain `window.open()` made no tab, on Windows `popup` without a size made no window.
- **Tabs**, in Personal and in a container on both systems: `window.open(url)`, an address set after `open("")`, and a page written into. The first two sign in through `window.opener` with the container's cookie, close themselves and lead back.
- **Windows**, the same way: `popup,width=500,height=600`, an empty one with a later address, and `popup` alone.
- **Found on the way.** WebKit gives a page that was written into the address of the page that wrote it. floe would have shown that address and later loaded it over the written page.

`cargo fmt --check`, clippy with `-D warnings` and tests pass (90 + 25 on Windows, 90 + 30 on macOS 27). `tools/macos-popups.sh live` passes: Google's sign-in opened as a window without asking for a size and showed its form. 17 of the 18 UI suites pass on a Windows debug build.

Not checked: YouTube Studio itself and a real account, the popup on the Mac's real screen, `--passkeys` (a Windows Security dialog of an earlier run was open, and Windows shows one at a time), and a release build.

## Four places, own pictures and a steady background, 27 December 2026

Branch `feat/floe-realistic-themes-icons-widgets-2026-12-27` · parent `5b71901`

- **The background zoomed out.** It shrank from 105% with a transition, and the pointer's lean set the same property, so moving the pointer held the zoom up and let it go later. From Settings it shrank from 114%. Measured on every frame of a debug build, still pointer, moving pointer and from Settings: 7, 142 and 163 different sizes before, one size now. Only the opacity has a transition.
- **Four places**, each with its own light at dawn, day, dusk and night: Sakura, Bamboo Mist, Alpine Snow and Coastal Tide. The pictures are path traced (`tools/skies`, 2.2 MB in all, 0.5 MB before). The sky, clouds, mist, water light, petals, leaves, snow, fireflies and lanterns are drawn live.
- **A picture of one's own** is made smaller, kept beside the preferences, survives a restart and can be removed. A file that is no picture is refused.
- **The mark in front of "New tab"** follows the place, is hidden over one's own picture, and can be chosen by itself.
- **The Canvas To-Do card** says what it does. The made-up assignments are gone.
- **After the UI and motion references of 27 December:** larger views in one flat grid with one's own picture in a row below, one slab that glides between the marks, no mark shown twice, the current mark on the closed row, gaps on a 4 px rhythm, and a widget card with a soft shadow for its gray line, a sign in its own color and one solid button.
- **Mistakes of this branch that the suites found, now fixed:** the opening film stopped with an error once the camera had arrived, and "That picture can't be opened" stayed up after the next picture had worked.

`cargo fmt --check`, clippy with `-D warnings` and tests pass (105 + 27 on Windows). 19 of the 22 UI suites pass on a Windows debug build, `--places` being new. The new zoom check fails on `5b71901`. `--arrange` and `--downloads` failed once with others running beside them and pass alone. The other three do the same on `5b71901`, run on the same evening:

- `--tiles` stops at the veil of a pane that is being dragged, every time.
- `--arrival` finds a new tab 5 to 6 of 255 steps lighter for a moment before a dark page, in the light look. It passed 1 of 4 times here, where one of the failures was a step of 1.5 on a fast page, and 0 of 2 times there.
- `--passkeys` cannot start while a Windows Security window of an earlier run is open.

Not checked: anything on a Mac, which means WebKit's drawing of the places, the blur behind Settings and the Mac's file picker, and macOS tests. Also not checked: a release build, memory and battery over a long time, HEIC photos, photos with a rotation from a phone, screens above 2560 pixels, and VoiceOver and Narrator on the new pickers.

## Settings commands and browser import, 27 December 2026

Branch `feat/floe-settings-commands-import-2026-12-27` · parent `origin/staging` at `5b71901`

Windows GNU debug build, WebView2. `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --locked` (102 library and 38 desktop tests), `cargo build --locked` and `git diff --cached --check` passed. The app and tests also passed `cargo check --locked --tests --target aarch64-apple-darwin` from Windows using Zig for Objective-C.

- The 11 import tests cover the six browsers with temporary profiles, including a binary Safari plist, Firefox Places, Arc's saved sidebar and a live SQLite writer. The reader saw committed WAL data only. The database and WAL bytes were unchanged and the temporary snapshot was removed. Unreadable history still allowed valid bookmarks through.
- `tools/perf.py --exe target/debug/floe.exe --migration` searched by command, key and alias, checked the two Ctrl+K keycaps and cleared an empty result with Escape. It exercised empty detection, the HTML and CSV choices, switching Chrome and Edge profiles, and a disabled history checkbox for a bookmarks-only profile.
- With Chrome's fixture database open, the first import produced one sleeping pin and zero history entries. Selecting both types added zero pins and one history entry. Repeating added zero of each. Searching the palette returned the history entry in Personal and no match in Work.
- 19 of 22 Windows UI suites passed, including `--arrange` and `--arrival` on rerun. `--tiles` failed the same pane veil assertion on this branch and a fresh build of `5b71901`. `--passkeys` passed the virtual authenticator steps but found an existing Windows Security dialog. `--google` reached Google's verification page.

Not checked: native macOS execution, Full Disk Access prompts, real browser profiles, native file selection and credential-store writes. The CSV test used a mock writer and verified that the password stayed out of the local database. Password autofill is outside this import flow.

## Setup, calm turns and living scenery, 28 December 2026

Branch `polish/floe-onboarding-interactive-backgrounds-2026-12-28` · parent `origin/staging` at `d0db3d8`

- **Setup looks out on the real places.** It has a new first question, the place, and every place and ink shows at once at full size beside the card. Choices are aligned rows with one slab that glides between them.
- **Nothing flies across the window between pages.** A question fades out in 460 ms, the card rests for 70 ms and the next fades in over 640 ms, on `cubic-bezier(.65, 0, .35, 1)`. Reduced motion has one fade of 160 ms. The petals in the opening film and on a change of container are gone too. The native petals when a window opens and closes stay.
- **The scenery has more depth.** Clouds from noise, rays, a halo, mist, fine grain and light on the water are drawn on this device. Layers lean with the pointer by their depth: clouds 3 pixels, land 8, mist 13, trees 21. Light, ripples and flakes answer it.
- **It rests.** Nothing is drawn in a hidden window or one without the focus. A quiet new tab used 42.4% of one core with the focus and 1.8% without it, in a debug build. `d0db3d8` used 40.7% and 42.7%.
- **A dark window flashed** when the place changed, because the old picture lay above the dimming sheet. It lies below it now, and `--setup` checks it.
- Small text on the card has a contrast of at least 4.5:1, measured over four places, four hours, both looks and three settings of the glass.
- Security: no change to `chrome.html` and its CSP, `mod.rs`, import, transport, credentials, sessions or sign-in. `build.rs` lost one line, the removed `leaves.js`. `--setup` checks that the setup loads nothing but `data:`.

`cargo fmt --check`, clippy with `-D warnings` and tests pass (113 + 61 on Windows, 1 ignored). 22 of 25 UI suites pass on a Windows debug build, `--calm` being new. The other three also fail on a build of `d0db3d8`: `--widgets` finds no assignment row, `--pins` loses the focus after a background pin is closed, and `--arrival` sees a new tab about 6 of 255 steps lighter for a moment before a dark page (4 of 4 runs here, 3 of 4 there).

Not checked: anything on a Mac, which means WebKit's drawing of the scenery and the setup. Also not checked: a release build, battery over a long time, screen readers, and the suites `--stores`, `--google` and `--passkeys`.

## Native WebAuthn and passkey help, 28 December 2026

Branch `fix/floe-passkey-webauthn-support-2026-12-28` from `origin/staging` at `416d278`. Tests used temporary profiles. The installed Mac app was left in place.

- Fin's MacBook Air ran macOS 27.0 (26A5416b). `codesign -dv` on the installed floe reported `Identifier=org.floe.browser`, `Signature=adhoc` and `TeamIdentifier=not set`. No browser credential entitlement was present.
- A localhost button in the original debug build saw `typeof PublicKeyCredential === "undefined"`. Both methods rejected with floe's own `NotSupportedError`. The all-frame preload removed the interfaces and short-circuited requests before WebKit. The same preload was used for tabs, popups and tabs opened by a page.
- In an ad hoc bundle with the preload removed, both methods were native. Focused, secure pages on localhost and https://example.org returned false for platform and conditional availability. Synthetic button clicks for get, create, platform-only creation and cross-platform creation all returned `NotAllowedError`. Unfocused attempts were excluded. These are context denials and do not establish which individual RP check ran. No WKPreferences, content rules, user agent, CSP or TLS changes were necessary to expose the native API.
- `sh tools/macos-app.sh debug` built and verified the ad hoc bundle and warned about the missing entitlement. `sh tools/macos-popups.sh` passed the native-method and unrelated RP checks in a tab and popup. With `FLOE_EXE=target/debug/floe.app/Contents/MacOS/floe sh tools/macos-popups.sh passkeys` the public page reported `PASS native WebAuthn on auth.openai.com, platform 0, conditional 0` and `PASS passkey help opens and stays in floe`. The sheet defaults to staying in floe. Opening Safari is optional and sends no site or sign-in information.
- On Windows, `tools/perf.py --passkeys-virtual --exe target/debug/floe.exe` reported Windows Hello and conditional availability true. The virtual CTAP2 authenticator registered and signed in, both client data origins matched the localhost origin including its port, and an unrelated RP ID produced `SecurityError` for both methods. The physical prompt test reached Windows Security and the page received `AbortError`. The broker window remained visible beyond the cleanup timeout, so the full `--passkeys` run failed. No prompt screenshot was taken.
- Debug builds and `cargo clippy --locked --all-targets -- -D warnings` passed on both systems. `cargo test --locked` passed 203 on Mac (1 ignored) and 190 on Windows (2 ignored). The ignored Windows `webview_privacy` test passed separately. Formatting passed.

Not checked: completing OpenAI's account-specific challenge, an Apple-approved profile, real Touch ID, system password, iCloud Keychain sync, a physical security key, Windows Hello enrollment or PIN, a Safari sign-in, Google's account-specific second step, or release builds. Sites that only test for the API can offer an unusable option on unprovisioned Macs. See [Apple's signing requirements and the fallback](docs/architecture.md#edit-keys-and-passkeys-on-macos).

## Rapid search, 28 December 2026

The largest measured typing cost was the command palette. A broad prefix matched hundreds of split actions. Each reply rebuilt every button and icon, then selected a row by walking all buttons and forcing layout. The palette now caches normalized commands for one opening, renders a window of options and keeps unchanged hits. Keyboard navigation still reaches the entire list. New Tab search keeps focus when a background pin closes.

The original host matched local history in memory, lowercased every entry and sorted all hits on the event loop. Separate imported-history requests could spawn overlapping SQLite scans. A window now has one worker with cached lowercase history, bounded stable ranking, cancellation during matching and a 100 ms idle delay before imported history. SQLite checks cancellation every 512 VM operations. The host and chrome reject stale replies. The SQLite read-only, no-follow and untrusted-schema protections remain in place.

Navigation previously serialized and wrote the full session, pins and history synchronously. The worker retains the latest pending session snapshot and records visits separately with their original owner. Writes coalesce over 80 ms and drain on normal close. A crash can lose pending changes. Page metadata updates now refresh the affected tab, address and shield without redoing the whole tab layout. The blocking rules, CSP, command channel, password detector, keychain and session URL sanitization are unchanged.

### Windows release measurements

Compare two release builds with their matching x64 WebView2Loader.dll using
`uv run --with psutil --with websocket-client python tools/rapid_search.py BEFORE.exe AFTER.exe --runs 3`.
The baseline was `416d278` from origin/staging. The harness alternates order with fresh temporary profiles, 1,500 history pages, 250 searches, 200 pins and 50,000 imported rows. Times are milliseconds, median / p95 using the existing perf.py summary. Each build ran 30 bursts per field (14 synthetic input events spaced by a requested 12 ms) and 60 consecutive loopback navigations.

| Measurement | Baseline | Patched |
| --- | ---: | ---: |
| Last address edit to list update | 4.95 / 6.0 | 4.0 / 7.3 |
| Last palette edit to list update | 17.8 / 26.1 | 2.25 / 2.9 |
| Address reply handler, 420 calls | 0.8 / 4.1 | 0.4 / 3.4 |
| Palette reply handler, 420 calls | 14.0 / 26.8 | 0.3 / 1.6 |
| Go to matching local result title, URL and load completion | 69.52 / 93.85 | 49.45 / 60.12 |
| Full chrome render duration | 7.1 / 14.5 | 2.15 / 3.1 |
| Full chrome renders per 60 navigations | 240 | 60 |
| Replies for 32 edits in one JavaScript turn | 32 | 1 |

Address p95 increased 1.3 ms. The spaced edits still received 420 replies per field. Only edits queued in the same turn are combined by chrome. Input timings end at DOM update, and navigation includes driver polling. The harness also verifies the last query wins, palette keyboard wrap, imported results and final history/session state after exit.

### Checks

- Windows `cargo test --locked` passed 119 library and 74 binary tests. The separately run `cargo test --locked --test webview_privacy -- --ignored` passed the callback privacy check.
- Apple silicon macOS `cargo test --locked` passed 121 library, 83 binary and 1 WebKit rules test.
- Both machines passed `cargo clippy --all-targets --locked -- -D warnings`. Windows also passed formatting, JS syntax, Ruff and `tools/perf.py --autocomplete --migration --address --pins --shield` on the release build. The real browser inventory test stayed ignored on both machines.

Not checked: Mac UI timings or GPU frame capture, live search engines, screen readers, real user profiles and crash recovery during the write window.

## Launch, typing and minimized windows, 28 December 2026

Baseline `a03bf1b` (origin/staging). All builds are release builds.

**macOS launch.** The first page waited for its content rules twice: they were compiled after the views existed, and the event that reported them waited until AppKit had finished launching. They now start compiling first, and the completion handler loads the page itself once the list is on its view. Links that start floe take the same path. The rules are still compiled at every start, and a failed compilation still loads nothing. Warming a WebKit process and splitting the chrome document from its view showed no clear gain and were left out.

MacBook Air, macOS 27, alternating order, six runs each in one session, 16 to 18% background CPU. Milliseconds from process start to an input event in the page, median (range):

| Launch | Baseline | Now | Chrome |
| --- | ---: | ---: | ---: |
| Fresh profile | 481 (286 to 507) | 351 (302 to 387) | 400 (375 to 457) |
| Same profile again | 474 (423 to 529) | 372 (338 to 447) | 395 (344 to 433) |

The Mac was in use, so these cannot be compared with the 385 / 377 ms of an earlier session. The ranges overlap. The chrome itself is not ready sooner (370 to 358 ms fresh).

**Typing on Windows.** Suggestion rows are updated in place instead of being replaced, and the list is only scrolled back if it was scrolled. `tools/rapid_search.py`, three runs per build, median / p95 in ms:

| Measurement | Baseline | Now |
| --- | ---: | ---: |
| Last address edit to list update | 3.85 / 5.3 | 3.8 / 4.1 |
| Address reply handler, 420 calls | 0.3 / 3.1 | 0.1 / 0.2 |
| Last palette edit to list update | 2.0 / 2.5 | 1.9 / 2.9 |
| Go to matching local result | 45.35 / 61.43 | 42.56 / 55.97 |
| Full chrome render | 1.5 / 3.1 | 1.5 / 2.8 |

The previous 6.0 to 7.3 ms p95 did not reproduce exactly on the unchanged baseline, which gave 4.5, 7.9 and 5.3 in three sessions. With 30 samples p95 moves that much. The new build gave 5.2 and 4.1.

**A minimized window on Windows** with an animating page, two runs per build:

| | Baseline | Now |
| --- | ---: | ---: |
| CPU, percent of one core | 21.9, 39.4 | 0.0, 0.3 |
| Frames per second | 144 to 145 | 0 |
| Private memory of all processes, MiB | 255.0, 250.5 | 237.7, 239.2 |

### Checks

- Windows: formatting, strict Clippy, 121 library and 76 binary tests, the ignored `webview_privacy` test, `tests/login_flow.py` and `tests/password_forms.py` pass.
- macOS: formatting, strict Clippy, 123 library, 85 binary and 1 WebKit rules test, `tests/login_flow.py` and `tools/macos-popups.sh` pass. In a first page, opened by argument and by `open`, a Google Analytics request was refused and a control request loaded. A first page with an untrusted certificate was never requested.
- `tools/perf.py` suites pass on Windows, including the new `--minimized`, except for these. `--craft`, `--widgets` and `--lifecycle` fail the same way on the baseline. `--downloads` fails now and then on both builds. `--passkeys` stopped on both builds because a Windows Security dialog was already open.

Not checked: Mac memory, idle CPU and typing latency, a Mac without other apps running, a forced rule compilation failure in the running app, `--google`, `--swipe` and `--passkeys-virtual`, real profiles.
