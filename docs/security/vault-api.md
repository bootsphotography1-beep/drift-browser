# Native vault integration

The public Rust surface lives in `floe::vault`. The native host supplies
`Gesture::with_prompt` for secrets and consumes single-use authorization.
`create_with_login` can atomically provision the first accepted login on a
verified HTTPS submission. The evidence and review flow below applies once
the vault exists. New saves and imports never write the old native journal.

## Protection and recovery

The original `FLOEVLT` version 1 envelope remains readable using the OS
device key. A protected local envelope prepends `FLOEPWD` and a portable
backup prepends `FLOEBAK`, each followed by version byte 1, three little-endian
u32 Argon2id parameters (KiB, time, lanes) and a fresh 16-byte salt. The
36-byte header is HKDF-SHA256 context. Input is 32 bytes from Argon2id v19.
Local derivation also uses the independent random device key as HKDF salt.
Portable files use no device key. No alternate OS-only key opens protected
records. Only 65536/3/4, 32768/3/4 and 19456/2/1 are accepted. New files try
these in order, stepping down above 1.5 seconds. Opening uses the saved cost.

`set_passphrase` reseals each record and the outer index with fresh nonces
using XChaCha20-Poly1305, then revokes outstanding gestures and fills.
`backup` creates a password-only copy under a new key, ID and independent
passphrase, verifies the published bytes and authenticates every row.
`restore` authenticates before merging. `import_csv` and `migrate` accept
native readers after authorization. The latter may retire only verified
matches after a rollback copy and local readback. See [recovery](vault-recovery.md).

## Host contract

1. After the normal exclusive profile lock, share one `Vault::for_container`
   across all windows for that container. Run blocking operations on a
   worker with the UI event loop live.
   Windows uses an MTA worker. macOS requires a signed app with access to
   its data protection Keychain. Missing permissions or authentication
   cancel access. There is no fallback key file.
2. In response to an explicit native or sealed chrome selection, mint one
   `user_gesture` on the UI thread, passing the initiating window's HWND on
   Windows. Move it to the worker and consume it within five seconds.
   Never mint one from
   focus, page IPC, a timer, script, extension, navigation or a form event.
   Use `create` only for explicit setup. `unlock` visits account summaries
   and masked cards. `reveal`, `save`, `edit` and `delete` each authenticate
   again. Keep the opaque `Selection` on the host. An edit changes its
   revision. Each request expires after 60 seconds including the OS prompt.
3. Keep callbacks short and avoid holding any borrowed secret beyond its
   action. The key drops at the end of the operation. Mask displayed data
   within `DISPLAY_WINDOW` (30 seconds). Clear it sooner on dismissal,
   suspend, screen lock, window or workspace changes and loss of destination.
   Keep `Gesture::cancellation()` in chrome and call `cancel()` on that
   handle to revoke the request and queued UI results. Drop dismissed
   offers or call `dismiss_tab` on closure or unrelated navigation. A
   temporary tab switch for MFA can retain the original pending attempt.
   Use `lock()` for screen lock, suspend or container teardown. It revokes
   all windows and wipes pending values. Serialize outstanding prompts. Never log
   credentials, form messages, fill scripts, source URLs or raw OS errors.
4. Reuse the shell's engine-reported sender and committed-page checks and
   the sealed chrome channel from the December login audit. Resolve the
   form action and all overrides against the document base. Require a
   verified main frame, secure transport and an active visible document.
   If the engine cannot establish these facts, skip the operation.
   Construct `Target::check(Frame { .. })` in native code. A form identity
   must change when its fields or destination change.

## Filling

Use `suggestions` on an explicit request. Keep rows in trusted chrome,
show the ASCII origin and surface `Event::Lookalike`. Both logins and cards
are bound to the selected HTTPS origin. No wildcard subdomains or sharing
a card with another merchant by default. A card summary contains only its
brand and last four digits. Ask for the code in trusted chrome and supply
it in a zeroizing string. A missing code returns `Preparation::RequestCardCode` without
inserting anything.

An authenticated origin that no longer passes current URL or public suffix
rules remains available for manual review and deletion. Its `eligible()`
flag is false. Never suggest it or allow it to authorize a fill.

On selection call `prepare_fill` with the original target on a worker.
Move the one-use `FillPermit` to the UI thread. Within five seconds call
`dispatch` with a freshly checked target. Its callback receives the approved
target and borrowed values. Send immediately to the correct engine, wipe
temporary buffers and keep only the returned `FillCompletion` until the
engine replies. Call `finish` with a new live target and the engine's actual
insertion result. A queued script does not count as success.
Recheck the document token, main frame, origin, field
identity, visibility, type, empty state and form destination inside the
engine immediately before insertion and after any input handler. Abort
on a mismatch. Never post a generic fill payload to a page. A successful
fill necessarily discloses the chosen values to the destination document.

## Save and change events

- After a same-origin, user-edited submission, pass bounded `Fields` to
  `submitted`. Use the current password for login, the new and optional
  confirmation fields for registration, or current plus new for a change.
  Without a username a change must match exactly one saved current
  password at this origin. Exclude OTP, payment and unedited fill fields.
  Never trust a page-provided username as authority to replace a record.
- The vault keeps at most one `Attempt` per active tab. Correlate `Vault::observe`
  with a unique native transaction. Preserve the original site across
  redirects. Require a final same-origin 2xx, disappearance of the form
  and either a session change or corroborated confirmation. Password
  changes require confirmation. A submission, redirect, cookie or page
  assertion on its own is insufficient. Unknown outcomes time out. Feed
  rejections immediately, including inline errors and failed HTTP statuses,
  even while a prompt is visible or a worker is verifying acceptance.
- On the expiry timer check `ready()`. A positive result must settle for
  1.2 seconds. Then offer a native review action. Only a user gesture may
  call `review`, which authenticates to compare the stored value. No
  automatic unlock is triggered by content. Suppress `Unchanged`. Otherwise
  show “Save password?” or “Update password?” according to `Offer::prompt`.
  Display the immutable origin, `Offer::warning` and username without exposing a password.
- A separate acceptance gesture calls `accept` with fresh verification.
  Discard on rejection, later failure, navigation outside the chain,
  replacement submission, lock, dismissal or expiry. Allow 180 seconds for
  response evidence including MFA, then 90 seconds to review and 90 seconds
  to accept. Repeated success signals cannot extend the deadline. A vault
  timer wipes pending data even if the UI stops polling. Handle stale selections and
  conflicts by starting over. Never silently convert a save to an update.
  `Event` and `Error` contain no secret payloads.

Use synthetic fixtures and `cargo test --locked --lib vault:: -- --nocapture`
for a headless check. The ignored Windows probe is for an interactive desktop only. See
[vault threat model](vault-threat-model.md) for assumptions and limits.
