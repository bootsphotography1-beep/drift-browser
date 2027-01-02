# How floe updates itself

floe looks for a newer version on GitHub, shows a button, and puts the new version in place when it closes. This page is about the installed app. [releasing.md](releasing.md) is about making a release.

## What is trusted

A signature, never a server. Every release has a small list, `floe-update.json`, with the version and the size and SHA-256 of each file. It is signed with an Ed25519 key in the format of [minisign](https://jedisct1.github.io/minisign/). The public key is compiled into floe from `packaging/update/floe-update.pub`. Nobody can change a file, the list or the version without the secret key, not even with full access to the GitHub account.

A build without a key in that file never looks for updates and accepts none.

| Question | Where | If the answer is no |
| --- | --- | --- |
| Is the address https, and github.com, objects.githubusercontent.com or release-assets.githubusercontent.com? Asked again at every redirect. | `update/fetch.rs` | "The download led somewhere unknown." |
| Is the list signed with floe's key? Nothing in it is read before that. | `update/manifest.rs` | Nothing is offered. |
| Is the version newer than the one that runs? | `update/mod.rs`, `newer` | Nothing is offered. floe never goes back. |
| Does the file have the size and SHA-256 of the list? | `update/fetch.rs` | The file is deleted. |
| macOS: is the app floe, in that version, signed with a Developer ID by the team that signed the running one? | `desktop/update/macos.rs` | Nothing is installed. |
| macOS: has Apple notarized it? | `desktop/update/macos.rs` | Nothing is installed. |
| Windows: if the setup or the running floe has an Authenticode signature, is it good and from the same publisher? | `desktop/update/windows.rs` | Nothing is installed. |

GitHub answers downloads from `release-assets.githubusercontent.com` today and did so from `objects.githubusercontent.com` before. Both are on the list for that reason.

A new version can wait for days, so floe checks again right before it goes in. On Windows that is everything in the table: the list, the checksum and the publisher. On macOS the app is unpacked by then, so it is the signature over the whole app, the team and the version.

## What is sent

Two small requests to github.com, for the list and its signature, about ten seconds after floe opens and every four hours after that. Without a connection floe tries again after half an hour. The requests have no cookies, no identifier and no version number, only the name `floe`, because GitHub turns away requests without one. GitHub sees the IP address, as every site does. The app is only downloaded after somebody has pressed a button.

## What somebody sees

1. **Update floe** appears at the foot of the sidebar. The first time for each version, a card above it says so, with *Update now*, *Later* and a link to the release. *Later* puts the card away for good and leaves the button. The card never lies over a page. Without a sidebar it waits for one, or for a new tab.
2. The first press downloads and checks. Tabs stay usable.
3. **Restart to update** closes floe the way Quit does, so the tabs and the profile are saved as always. A file that is still being downloaded in a tab stops, as it does with Quit. Then the new version goes in and opens with the same tabs.
4. Once, in the same place: *Updated to v… · What's new*.

*Install on next launch*, in the menu of the button, does the same without the restart. An update that is ready also goes in when floe is closed in any other way.

The notes open as an ordinary page of GitHub in a tab. Their address is made from the version number, so no text from the network is shown inside of floe's own interface.

## Putting it in place

**macOS.** The app is unpacked beside the profile. When floe has closed its windows, `renamex_np` swaps the two apps in one step, so there is a whole floe at every moment. If the new one cannot be opened, they are swapped back. floe has to be in a folder that its user can write to, on the same volume as the profile, and not run from the disk image or from Downloads.

**Windows.** A program cannot replace itself while it runs. A copy of the running floe waits for it to end, holds the setup open so that nobody can change it, checks everything again and runs it without a window. The old programs are kept until the new ones are there in the promised version, and are put back otherwise. This works for an installation of one user. One for all users needs an administrator and is updated with the setup from the release page.

If anything fails, the running version stays, its tabs are untouched, and the button says what went wrong.

## Files

In the profile folder: `update.json` (sealed like the rest: the version that ran last and the one whose card was shown) and `updates/` (the download, emptied before every check).

## Trying it out

Debug builds never ask GitHub. With `FLOE_TEST_UPDATES=http://127.0.0.1:<port>/` and `FLOE_TEST_UPDATE_KEY=<public key>` they ask a server on the same computer. Neither exists in a release build. `tests/update_app.py` uses this to update a real installation on Windows, `tools/macos-update-test.sh` does the same on a Mac, and `tests/chrome_ui.py update` covers the button and the card.

The Mac test signs its apps with a certificate that it has made for the run, so it plays what only Apple can give: the team, the Developer ID and, in all tests but one, the notarization. It prints the list. The real questions are for a notarized app, which is only copied and never opened:

```sh
FLOE_NOTARIZED_APP=/Applications/floe.app cargo test --bin floe a_notarized_floe -- --ignored
```
