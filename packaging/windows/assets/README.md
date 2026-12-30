# Windows Installer Wizard Artwork (Placeholder)

These files are **placeholder** packaging images wired into
[`../floe.iss`](../floe.iss). Replace them in place once Fin approves the final
installer artwork—no script changes are required.

| File | Required size (100% DPI) | Format | Used on |
| --- | --- | --- | --- |
| `wizard-large.bmp` | **164 × 314 px** | 24-bit BMP | Welcome and Finish pages (left sidebar) |
| `wizard-small.bmp` | **55 × 55 px** | 24-bit BMP | Inner wizard pages (top-right corner) |

## Optional HiDPI artwork

Inno Setup 6 supports higher-DPI variants alongside the 100% files. To add them
later, drop them here and pass comma-separated filenames to `WizardImageFile` /
`WizardSmallImageFile` in `packaging/windows/floe.iss`:

| Scale | Large sidebar (`WizardImageFile`) | Small header (`WizardSmallImageFile`) |
| --- | --- | --- |
| 100% | `164 × 314 px` | `55 × 55 px` |
| 125% | `192 × 386 px` | `64 × 64 px` |
| 150% | `246 × 459 px` | `83 × 83 px` |
| 200% | `328 × 604 px` | `110 × 110 px` |

App and setup icons live separately at `assets/icons/floe.ico` (light) and
`assets/icons/floe-dark.ico` (dark).
