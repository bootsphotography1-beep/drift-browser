# Pictures of the Windows setup wizard

`tools/ink.py` paints these with the shader of the first-run tour. Change them
there and run `python tools/ink.py`, which writes all eight files.
[`../floe.iss`](../floe.iss) lists them, and Setup takes the one that fits the
scale of the screen. All are 24-bit BMP without transparency.

| Scale | `wizard-large*.bmp`: first and last page, on the left | `wizard-small*.bmp`: the pages between, at the top right |
| --- | --- | --- |
| 100% | `164 × 314 px` | `55 × 55 px` |
| 125% (`-125`) | `192 × 386 px` | `64 × 64 px` |
| 150% (`-150`) | `246 × 459 px` | `83 × 83 px` |
| 200% (`-200`) | `328 × 604 px` | `110 × 110 px` |

App and setup icons live separately at `assets/icons/floe.ico` (light) and
`assets/icons/floe-dark.ico` (dark).
