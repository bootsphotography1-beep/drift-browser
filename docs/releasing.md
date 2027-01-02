# Making a release

Installed copies of floe only take what is signed with the update key. [updates.md](updates.md) says what they check.

## Once: the update key

```sh
cargo run --example release -- keygen "<folder outside of this repository>"
```

It asks for a password and writes `floe-update.key` (secret, encrypted with the password) and `floe-update.pub`. Put the one line of `floe-update.pub` into `packaging/update/floe-update.pub` and commit that.

- The secret key never goes into the repository, a CI secret, a chat or an issue. The tool refuses a folder inside the repository.
- Keep a copy offline, and the password somewhere else. **If the key is lost, installed copies can never be updated again**, and everybody has to download floe by hand.
- The first release that contains the key has to be installed by hand. Copies from before cannot update themselves.

**Changing the key.** `floe-update.pub` may have several lines. Release a version with the old and the new one, signed with the old one. Once people have it, sign with the new one and remove the old line. If the old key has leaked, remove it right away, tell people to install by hand, and say so in the release.

## Each time

1. Write the new version into `Cargo.toml`, `Cargo.lock`, `assets/floe.rc` (four places) and, for Xcode builds, `packaging/macos/floe.xcodeproj`. A test holds `floe.rc` against `Cargo.toml`. Only plain versions such as `0.2.0` are offered to people.
2. Commit, and tag that commit `v<version>`. Push the tag.
3. **macOS**, on a Mac:
   1. Build and sign with a Developer ID: `FLOE_IDENTITY="Developer ID Application: …" sh tools/macos-app.sh release`, or the Xcode archive with its profile. Always the same team. A copy refuses an app of another one.
   2. Notarize and staple the app: `ditto -c -k --keepParent floe.app floe.zip`, `xcrun notarytool submit floe.zip --keychain-profile <profile> --wait`, `xcrun stapler staple floe.app`.
   3. `sh tools/macos-update.sh <path of floe.app>` checks all of that and writes `dist/floe-<version>-macos-arm64.zip`. This is what installed copies download.
   4. `sh tools/macos-dmg.sh` for people who install floe for the first time. Sign, notarize and staple the image too.
4. **Windows**: `scripts/release-windows.ps1 -Arch x64`, or the workflow `windows-release.yml` for both kinds. Once a release has an Authenticode signature, all later ones need one from the same publisher.
5. Put all files into one `dist` folder on the computer with the key, then sign:

   ```sh
   export FLOE_UPDATE_KEY="<path of floe-update.key>"
   cargo run --example release -- sign dist
   ```

   This writes `floe-update.json`, `floe-update.json.minisig` and `SHA256SUMS.txt`, and then reads them the way an installed copy will. A system whose file is missing is left out, and its copies are offered nothing.
6. Write the notes for the release into a file. They are what *What's new* opens. Then

   ```sh
   sh scripts/publish-release.sh notes.md
   ```

   checks everything once more and uploads a **draft**. Nobody is offered a draft.
7. Read the draft, then publish it with the command that the script prints. Copies find it within four hours.

## If a release is bad

Mark the last good release as the latest one: `gh release edit v<good version> --latest`. Copies that have not updated are then offered nothing. Those that have stay on the bad version, because floe never goes back, so release the next version soon. Never replace the files of a published release.
