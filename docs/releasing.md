# Making a release

Installed copies of floe only take what is signed with the update key. [updates.md](updates.md) says what they check.

## The update key

```sh
cargo run --locked --example release -- keygen "<folder outside of this repository>"
```

It asks for a password and writes `floe-update.key` (secret, encrypted with the password) and `floe-update.pub`. Put the one line of `floe-update.pub` into `packaging/update/floe-update.pub` and commit that.

- The secret key never goes into the repository, a CI secret, a chat or an issue. The tool refuses a folder inside the repository.
- Keep a copy offline, and the password somewhere else. **If the key is lost, installed copies can never be updated again**, and everybody has to download floe by hand.
- The first release that contains the key has to be installed by hand. Copies from before cannot update themselves.

**Changing the key.** `floe-update.pub` may have several lines. Release a version with the old and the new one, signed with the old one. Once people have it, sign with the new one and remove the old line. If the old key has leaked, remove it right away, tell people to install by hand, and say so in the release.

## Release scope

**Only macOS updates may enter a signed list.** Windows builds have self-update off by default, including manual checks, debug overrides and the helper entry point. Keep Windows setup files out of `dist`. The production signer and draft verifier reject them even if the client feature is enabled.

## Making a Mac update

1. Choose a strictly higher plain version such as `0.2.0`. Update `Cargo.toml`, `Cargo.lock`, `assets/floe.rc` and the Xcode project. Review the commit and tag it `v<version>`. Publish that tag to the release repository. Use a clean, dedicated checkout and a fresh build directory. Check that the reviewed public key is in the build. Keep release notes outside the checkout.
2. On the trusted Mac builder set `FLOE_RELEASE_COMMIT` to the full reviewed Git commit and `FLOE_MAC_TEAM` to the independently approved ten-character Apple Team ID. Obtain both from trusted release records. Never derive an expected identity from the candidate. Build with `FLOE_IDENTITY="<Developer ID Application identity>" sh tools/macos-app.sh release`. This puts the revision in `FloeSourceRevision` before code signing. Local builds and archives lacking that signed value cannot be updates.
3. Notarize and staple the signed app. For example, from the build directory run

   ```sh
   ditto -c -k --keepParent floe.app floe.zip
   xcrun notarytool submit floe.zip --keychain-profile "<profile>" --wait
   xcrun stapler staple floe.app
   ```

4. From the checkout run `sh tools/macos-update.sh <path-to-floe.app>`. The script checks the clean tree, tag, commit, bundle ID, executable, version, Developer ID chain, team, notarization and staple. It reads the actual Mach-O slice with `lipo`. Produce one archive per architecture. Record the SHA-256 from `shasum -a 256 dist/*.zip` with the commit and target on the trusted builder. Transfer the approved hashes independently of the download location. The signed revision is the builder's assertion of origin. It cannot protect against a compromised builder or signing identity.
5. On a separate trusted Mac signing environment use the same clean tagged source and approved commit and team. Copy the approved ZIPs to an empty `dist`. Set `FLOE_MAC_ARM64_SHA256` and/or `FLOE_MAC_X64_SHA256` from the independent record for each included architecture. Keep the folder private and frozen through upload. For manual installs, separately sign, notarize and staple the DMG and verify its identity and contents. The manifest covers ZIPs only. DMG checksums alone cannot authenticate a first install.
6. Run the locked release tool. It compares the independent digest before extraction, verifies a private copy again with Apple's tools, then requests the update key password. It signs the inspected digests. A failed check stops signing.

   ```sh
   export FLOE_UPDATE_KEY="<path outside Git>/floe-update.key"
   cargo run --locked --example release -- sign dist
   unset FLOE_UPDATE_KEY
   cargo run --locked --example release -- verify dist
   ```

   Use the hidden password prompt or a separately protected single-line `FLOE_UPDATE_PASSWORD_FILE` outside Git. Keep the signing directory private. The signer exclusively creates `floe-<version>.signed` beside the key before signing. Retain these records across backups and key changes. A reservation consumes that version even if signing stops. **Never reuse a version for different bytes.**
7. Run `sh scripts/publish-release.sh <notes-file>` from the signing checkout. This verifies the local files and compares local and remote tags before creating a draft. Independently download the draft to a fresh folder, check the exact asset set and compare all bytes to the trusted local files. Repeat `verify` there before publishing. Confirm the tag still identifies the reviewed commit.

## Windows release gate and signer rollover

The planned signing route is the free SignPath Foundation open-source program. There is no production certificate configured. The unsigned Windows CI outputs are development artifacts. Keep the Cargo feature `windows-updater` off in shipping builds. It exists for testing with signed fixtures. Never use `--all-features` to build releases.

When signing is provisioned, use a clean tagged build with the reviewed `FLOE_RELEASE_COMMIT` and the approved SHA-256 fingerprint of the DER leaf certificate in `FLOE_WINDOWS_CERT_SHA256`. With signing configured, `scripts/release-windows.ps1` requires a fresh build, checks the signed payload's PE machine and version, and checks the signed Inno setup's product, version, target and source revision. The bootstrapper's own machine type cannot establish the payload architecture. Verify both signatures and independently compare the packaged payload and setup digests with trusted build records. Require a reviewed change to the release signer that verifies those records before admitting Windows files. Exercise a real signed upgrade and refusals of unsigned, revoked, wrong-identity, wrong-architecture and stale artifacts on both architectures first.

For an enabled client, Windows must validate the installed program, setup and resulting program with WinVerifyTrust. The leaf certificate SHA-256 must match exactly. A matching publisher display name is insufficient. Chain revocation checks exclude the root. Windows may use cached trust data. Unavailable or inconclusive verification fails closed. The helper asks again in a native dialog because arguments alone cannot prove consent. For the first signed build, certificate renewal or a change of signer, distribute a manually authenticated installer and publish its fingerprint independently. Never relax continuity to bridge a rollover. On Mac the same Developer ID team can renew certificates. A team change requires a manually verified installation.

## Expiry and recovery

The signed `expires` value is UTC Unix time in seconds, 30 days from signing. An expired list cannot authorize an offer, a download or a staged install. This relies on the local clock. A profile records the highest authenticated version before showing it, even if no file fits or the list has expired. The original live offer can finish or retry with fresh native approval. After a restart that version is spent, including after deferral, cancellation or rollback. A user who missed it can install an independently verified copy manually or wait for a higher release. Never reset the profile to bypass the floor.

For a bad release, remove it from distribution, warn users immediately and issue a higher fixed version. Changing GitHub's latest pointer cannot revoke an existing approval or prevent replay to a fresh profile before expiry. If an unsafe update is already staged, avoid ordinary quit or restart, stop the process and replace the app manually with a verified higher version before reopening. A restored or deleted profile can lose its history. If the update key is compromised, use an independently authenticated manual recovery release with a new key.
