# Protect and recover saved passwords

## Before putting real logins in floe

1. In the intended container, open **Settings → Passwords & Cards → Set up the vault**. Confirm with Windows Hello or the Mac system prompt. Accepting the first HTTPS save can also create the vault. That prompt shows the submitting site and can survive a redirect. Check its address before accepting.
2. Choose **Set or change passphrase**. A strong, unique passphrase is especially important on Windows. Without one, another program running as you may be able to read the device key and open a copied file. With one, floe requires both the device key and passphrase for every use. Choosing a new passphrase requires the old one. There is no reset. Save the passphrase separately. Setting one does not protect older copies retroactively.
3. Use **Move earlier logins** if offered. Choose a **new** local file ending in `.floevault`. Allow the device check, enter the local passphrase if set, then enter and confirm a separate backup passphrase. Use at least 12 characters for each new passphrase. The file covers this container's existing and successfully merged passwords. Keep it private and away from its passphrase.
4. Check the results. Missing, invalid or conflicting accounts can stay in the old system store and remain accessible to other software. Keep their original index and OS entries. Verify them in the original source or a trusted export. Resolve conflicts in a separate container before changing either copy. Retry the move with a fresh filename. floe never searches other profiles for unindexed passwords.
5. **Import passwords from CSV** accepts an explicit export with `url`, `username` and `password` columns. It adds valid HTTPS accounts, keeps the first valid CSV occurrence of a site and username, and skips existing accounts. Inspect any warning before removing the plaintext export. Keep exports out of source control, sync folders, logs and support tickets.

## Back up, restore and roll back

- After any changes choose **Back up passwords**. Choose an unused filename and confirm an independent backup passphrase. floe writes and verifies a new authenticated file. Keep a second copy on separate protected storage. Repeat for each container. This is a manual snapshot of passwords. It excludes cards, browser data, and unresolved legacy entries.
- Test **Restore passwords** in a new, empty container with its own vault. Enable its local passphrase first if desired. Verify the destination device, give its local passphrase if set, then enter the backup passphrase. Check the count and verify a sample. Repeating a restore skips existing site and username pairs, even if the backup has a different password.
- To roll back a move, restore its encrypted snapshot into a fresh vault and check the result before changing the original. This keeps the original untouched and avoids recreating individual OS login entries. Never open the upgraded profile in an older build.
- If a file is damaged, the key is missing or a local passphrase is lost, preserve the original file, its matching OS item and the profile. Try a known good backup in a new container or on a fresh installation. A local vault file alone cannot replace a lost device key. Losing the backup passphrase also loses access to that backup. Do not delete the damaged copy or overwrite a known good snapshot.
- After an interruption, reopen the vault and check the last operation before retrying. A write uses a synced temporary file and same-directory replacement. A migration publishes a separately verified backup, writes and reopens the local vault, checks every accepted login, then journals removal of unchanged sources. Retrying can finish interrupted cleanup. A temporary file left by a crash contains ciphertext. A crash may prevent a pending change from becoming durable. A filesystem failure, disk loss or rollback to an older authentic snapshot still requires an independent backup.

## Manual Windows check

Use disposable data in a separate test account or container. Do not record credentials, take screen captures or enable web debugging. Run from the checkout in a local desktop session with the usual Rust build tools.

```powershell
.\tools\test-vault-hello.ps1
```

The probe calls the production Windows verification routine twice from a worker with its own parent window. It does not open a vault or access saved logins. Approve the first prompt, then click **Cancel** on the second. Check for one passed test and observe **both** prompts. With Hello enrolled, confirm the dialog is Windows Hello. In a separate account with no enrolled method, expect Windows Security on the secure desktop and only that account's password to work. A policy restriction, busy device, canceled attempt or exhausted retries must end the operation. A missing or broken verifier must fail closed. Avoid deliberately locking out an account.

For an end-to-end check, launch the local build with a disposable profile and follow these steps.

1. Cancel setup, then retry and approve it. Add a made-up login for a test HTTPS site you control. Check that the secret is entered in a native dialog. In Credential Manager, check names only. Expect one vault key and no new per-login entries.
2. Lock the list. Cancel unlock, reveal, copy, edit and fill separately. Each must leave the secret hidden, clipboard unchanged and form untouched. Repeat with approval. Choosing a suggestion and filling each require a fresh check. Confirm Reveal closes within 30 seconds and does not allow Ctrl+C or context-menu copy.
3. Set a local passphrase. Try an incorrect one, cancel the native dialog, then try the correct one. Close and reopen floe. The same checks must apply. Change the passphrase and confirm that the old one stops working.
4. Copy a made-up password. Check that clipboard history does not gain an entry. After 60 seconds it should be gone. Repeat, then copy an unrelated string and confirm it survives the old timer. Test lock and normal quit too. An app monitoring the clipboard can still retain data and a crash can interrupt cleanup.
5. On your HTTPS test page, verify the exact host and port fill. Try another port, subdomain, HTTP page, iframe and form with a cross-origin submit override. During a pending fill navigate or redirect away, including away and back. No replacement document should receive the values. The intended site and scripts running there can read an intentional fill.
6. Exercise backup and restore above. Cancel each step in turn. Try a wrong passphrase and a truncated **copy** of the backup. Both must leave the destination unchanged. Verify that a second restore leaves an edited login intact. For migration use only an isolated older profile with made-up logins. Check that cancel preserves sources and that a complete move permits recovery from the rollback file.
7. Run `cargo test --locked --lib interrupted_vault_write` for the staged-write interruption fixture and `cargo test --locked --lib transfer_tests` for the broader recovery checks. Use `uv run --with playwright --with pynacl python tests/vault_wire.py` after installing the test browsers for encrypted form traffic and a disposable profile scan.

## Manual Mac check

Follow the [signed Debug build instructions](../../README.md#macos-vault-development) and fetch the locked dependencies first. At the local Mac console run `bash tools/run-vault-probe.sh`. Approve the disposable lookup with Touch ID and cancel the second prompt. Verify that the script reports success and cleanup. Follow its recovery instructions if cleanup fails. Run the same app checks with Touch ID and the Mac account fallback. Never use an SSH session for a live check.
