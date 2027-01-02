# How floe updates itself

Eligible Mac builds look for a newer version on GitHub and require native confirmation to install it on exit. Windows self-update is disabled by default. This page is about the installed app. [releasing.md](releasing.md) is about making a release.

## What is trusted

A signature, never a server. Every release has a small list, `floe-update.json`, with the version, a required expiry time and the size and SHA-256 of each file. It is signed with an Ed25519 key in the format of [minisign](https://jedisct1.github.io/minisign/). The public key is compiled into floe from `packaging/update/floe-update.pub`. Nobody can change a file, the list or the version without the secret key, not even with full access to the GitHub account.

A build without a key in that file never looks for updates and accepts none.

| Question | Where | If the answer is no |
| --- | --- | --- |
| Is the address https, and github.com, objects.githubusercontent.com or release-assets.githubusercontent.com? Asked again at every redirect. | `update/fetch.rs` | "The download led somewhere unknown." |
| Is the list signed with floe's key? Nothing in it is read before that. | `update/manifest.rs` | Nothing is offered. |
| Is the release unexpired and newer than both the running version and the previous authenticated high-water mark? | `update/mod.rs`, `newer` | Nothing is offered. floe never goes back. |
| Does the file have the size and SHA-256 of the list? | `update/fetch.rs` | The file is deleted. |
| macOS: is the app floe, in that version, signed with a Developer ID by the team that signed the running one? | `desktop/update/macos.rs` | Nothing is installed. |
| macOS: has Apple notarized it? | `desktop/update/macos.rs` | Nothing is installed. |
| Windows when enabled: do the running app, setup and installed replacement all have valid Authenticode signatures with the same leaf certificate? | `desktop/update/windows.rs` | Nothing is installed. |

GitHub answers downloads from `release-assets.githubusercontent.com` today and did so from `objects.githubusercontent.com` before. Both are on the list for that reason.

The native dialog names the verified version. Approval stays in memory and covers the exact version, file, SHA-256 and expiry. The tagged list must match that offer even when another list has a valid signature. The signed list expires 30 days after signing, according to the system clock. A staged update that expires cannot install. The Windows helper verifies the signed list, setup checksum and publisher again. Before and after the swap, macOS checks the whole app signature, original code directory hash, team, version and notarization. The installed app must still be intact and at the running version.

## What is sent

Two small requests to github.com, for the list and its signature, about ten seconds after floe opens and every four hours after that. Without a connection floe tries again after half an hour. The requests have no cookies, no identifier and no version number, only the name `floe`, because GitHub turns away requests without one. GitHub sees the IP address, as every site does. After native confirmation, floe fetches the version-specific list and signature again and downloads the artifact. Its path identifies the release and platform.

## What somebody sees

1. **Update floe** appears at the foot of the sidebar. The first time for each version, a card above it says so, with *Update now*, *Later* and a link to the release. *Later* puts the card away for good and leaves the button. The card never lies over a page. Without a sidebar it waits for one, or for a new tab.
2. The first press requests a system dialog. Cancel leaves the offer available for this session. Approval starts the download and authorizes installation on exit. Tabs stay usable.
3. **Restart to update** closes floe the way Quit does, so the tabs and the profile are saved as always. A file that is still being downloaded in a tab stops, as it does with Quit. Then the new version goes in and opens with the same tabs.
4. Once, in the same place: *Updated to v… · What's new*.

*Install on next launch*, in the menu of the button, does the same without the restart. Closing floe normally also installs an approved, unexpired update.

The notes open as an ordinary page of GitHub in a tab. Their address is made from the version number, so no text from the network is shown inside of floe's own interface.

## Putting it in place

**macOS.** The app is unpacked beside the profile. When floe has closed its windows, `renamex_np` swaps the two apps in one step, so there is a whole floe at every moment. If the new one cannot be opened, they are swapped back. floe has to be in a folder that its user can write to, on the same volume as the profile, and not run from the disk image or from Downloads.

**Windows when explicitly enabled.** A program cannot replace itself while it runs. A copy of the running floe waits for it to end, holds the setup open so that nobody can change it, checks everything again and asks for native confirmation again before running setup. The old programs are kept until the new ones are there in the promised version, and are put back otherwise. This works for an installation of one user. One for all users needs an administrator and is updated with the setup from the release page.

Download errors can be retried with a new confirmation during this session. A failed exchange attempts rollback. Windows rollback covers the program files only.

## Files

In the profile folder: `update.json` (sealed like the rest: the last running version, last prompt and highest authenticated version) and `updates/` (the download, emptied before every check).

floe saves the highest authenticated version before presenting an offer. A damaged or unwritable history cannot authorize a new offer. After restart, even a skipped or failed version cannot be offered again. Install a verified release manually or wait for a higher version. See [expiry and recovery](releasing.md#expiry-and-recovery).

## Trying it out

Debug builds never ask GitHub. With `FLOE_TEST_UPDATES=http://127.0.0.1:<port>/` and `FLOE_TEST_UPDATE_KEY=<public key>` they ask a server on the same computer. Neither exists in a release build. `tests/update_app.py` checks that a default Windows build stays offline even with overrides, `tools/macos-update-test.sh` exercises a temporary Mac installation, and `tests/chrome_ui.py update` covers the button and the card.

The Mac test signs its apps with a certificate that it has made for the run, so it plays what only Apple can give: the team, the Developer ID and, in all tests but one, the notarization. It prints the list. The real questions are for an intact notarized fixture matching the current Cargo version, which is only copied and never opened:

```sh
FLOE_NOTARIZED_APP=/private/tmp/fixture/floe.app cargo test --bin floe a_notarized_floe -- --ignored
```
