# floe local vault threat model

This is the boundary for the Rust vault core. The trusted computing base
includes floe's native host and bundled chrome, the OS session, OS credential
store and authentication UI, browser engine security boundaries, TLS and the
build. Treat page scripts, frames, extensions, submitted fields, redirects,
file bytes and all page IPC as untrusted. The host owns the profile directory,
container identity, committed document and origin, visibility, form target,
navigation results and user gestures. Never deserialize a chrome action,
auth completion, trusted context or fill permission from page messages.

The protected assets are the random vault key, login names and passwords,
site membership, card numbers, names and expiry, and pending submissions.
No CVV belongs in a stored record. A user can import a plaintext CSV,
move indexed earlier logins, and create or merge a passphrase-encrypted
password backup. There is no plaintext export. A backup is portable and its
passphrase is its only protection. Keep it separate and test restores.
The host can copy a selected secret after a fresh check. Clipboard readers
can keep it even after automatic cleanup. See [recovery](vault-recovery.md).

## In scope

| Threat | Protection and limits |
| --- | --- |
| Other OS users, a copied vault, stolen powered-off device, synced folders or backups | Keep the key outside the profile in the current user's device-local OS store. Encrypt record contents and the entire index, including origins. Authenticate format, container and key identity and each record's version, ID, type and canonical origin. Reject tampering and unknown versions. File size, timing and opaque identifiers can leak. |
| Stolen unlocked laptop or another person at the keyboard | Require fresh positive OS authentication per privileged operation, including create, edit, save, delete, reveal and fill. Never cache a general unlocked key. Bound pending decisions and authentication time. Cancel on lock, switch, loss of the intended destination or expiry. Show at most brand and last four in a card summary. Already visible information can be observed. |
| Malicious pages, frames and extensions | No vault RPC or enumeration for content. Only a trusted chrome gesture can release a selected credential. Require a secure active main document and HTTPS, matching frame and action, including any submit override. Recheck the live tab, container, document and destination after authentication and at insertion. No background, iframe or HTTP fill, even on loopback. |
| Phishing and confused deputies | Match the PSL registrable domain **and** exact canonical host, scheme and effective port. Do not share across subdomains or private suffix tenants. Warn on IDN or similar spelling. A warning cannot authorize a mismatch. The final redirect never becomes the saved origin. |
| Wrong passwords, replay, stale edits and forged successes | Treat submissions as proposals only. For an existing vault require corroborating browser evidence after submission, delay for failure signals and discard ambiguous or expired proposals. Bind each decision to the original account and vault snapshot. The first opt-in save can follow a submission without success evidence. A site can fake success. An explicit decision and new local authentication are always required to write. |
| Accidental disclosure and memory scraping | Minimize lifetimes, wipe owned secrets and working buffers on drop, avoid secret-bearing diagnostics and serialized events. Use bounded inputs, private directories and atomic ciphertext-only writes. Keep test data synthetic. |

Cancel each outstanding gesture when its UI loses its intended destination.
Closing a tab discards its proposals. A temporary tab switch for MFA can
retain a pending submission until its deadline. Screen lock, suspend and
container teardown revoke all windows and clear the pending store.

## Outside the guarantee

Local malware running as the user, process injection, an administrator,
debuggers, a compromised OS, keyloggers, physical coercion and stolen device
credentials can bypass application checks. Windows Hello gates floe's use of
the current-user credential store. It cannot prevent other code running as
that user from calling credential APIs. Setting a local passphrase adds a
required independent factor against an offline copy of that key and file.
This cannot defend against a live compromised host observing an unlock. macOS uses device-only Keychain
access control with user presence. Do not fall back to an ordinary Keychain
item or a file key on unavailable hardware, missing entitlements or denial.

Memory wiping cannot cover copies in the OS, allocator, web engine,
autofilled DOM, swap, hibernation, crash dumps or screenshots. The chosen
site, its scripts and extensions with access to that page can read values
after an intentional fill. A compromised legitimate site and every visual
homograph cannot be detected. Users still need OS locking, disk encryption,
trusted extensions and protected backups. The core cannot stop an OS backup
of browser data or protect independent cookies, form history or server logs.

Deletion, denial of service, rollback of an entire valid snapshot, secure
erasure of old media and recovery without either the required factors or
a usable portable backup are outside scope. Fail closed on a missing key or damaged store. Never treat it as
empty. Keep versions explicit. To rotate, provision a fresh random OS item,
reauthenticate and verify the old snapshot, re-encrypt every record with new
nonces and atomically replace the envelope. Verify a fresh open before
retiring the old item. An interruption must leave a usable old or new pair,
possibly with an orphaned OS item. Never retire a key on an ambiguous write.
