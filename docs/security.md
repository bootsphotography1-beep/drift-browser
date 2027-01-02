# floe security, in plain language

This page describes what floe protects, what it does not protect, and what is
still missing. Updated 30 December 2026.

floe is at version 0.1.0 and is still an early release, so treat this page
as a description of a work in progress, not of a finished product.
<!-- Sources: Cargo.toml:3; README.md:10. -->

## The short version

- floe encrypts its own saved tabs, pins, settings and history files on your
  device. Reading those files requires the matching key in your system
  credential store.
<!-- Sources: docs/architecture.md:16,32; src/profile.rs:29-33,65-92. -->
- The web engine can keep separate readable history, cookies, caches and
  site data. Full-folder backups can include these records. Downloads are
  ordinary files. Use FileVault or BitLocker to protect a locked device
  and encrypt your backups separately.
<!-- Sources: docs/architecture.md:32; README.md:12. -->
- If a profile file is damaged, floe asks before it sets anything aside,
  and it never falls back to reading the file as plain text.
<!-- Sources: src/profile/unlock.rs:112-150 (quarantine confirm callback);
     src/profile.rs:1-2 ("No plaintext fallback during normal reads"). -->
- floe's own pages contain no analytics code, but that is not the same as
  saying nothing leaves your device. Websites, your search engine, the web
  engine and the operating system each make their own connections.
<!-- Sources: Cargo.toml:14-53 (dependency list, no analytics package);
     src/desktop/security.js:13 (Settings claim); audit A diagnostics row. -->
- No independent security audit has happened yet. Treat the encryption as
  implemented and regression-tested, not as independently reviewed.
<!-- Sources: encryption proof "Not checked: independent cryptographic review";
     crypto-proof.md Not checked list. -->

## Threat model: what this protects against, and what it does not

floe's at-rest encryption is aimed at one situation: someone gets a copy of
your floe profile files — a stolen backup, a copied folder, a shared disk —
without also getting your macOS Keychain or Windows Credential Manager
entries for floe.
<!-- Sources: docs/architecture.md:16 ("This protects copied profile files");
     encryption proof.md:12 ("Losing the native key prevents profile recovery"). -->

In that situation:

- the files listed under [What is encrypted](#what-is-encrypted-at-rest) are
  sealed with an authenticated cipher, so reading them needs the key, and
  changing a byte makes the file fail its check instead of loading as
  something else;
<!-- Sources: src/profile.rs:73-112 (seal/open, invalid on any mismatch);
     src/profile/tests.rs (4096-sample nonce regression). -->
- a file that fails its check blocks floe from quietly overwriting it with
  defaults during the session.
<!-- Source: src/profile.rs:114-126 (failed reads are recorded; writes refuse). -->

It does **not** protect against:

- **Someone using your unlocked account, or other software running as you.**
  The prompt where your device verifies you (Touch ID, account password, or
  Windows Hello) only gates operations inside floe. Software your account
  can already run may be able to read what floe stores in the system
  credential store, and to use your unlocked profile.
  <!-- Sources: docs/architecture.md:268; crypto-proof.md security statement;
       audit C finding 9 (reproduced on Windows at 6603c57). -->
- **A website you give a saved password to.** A page can read a password
  filled into its own document, and anything you copy can be kept by other
  clipboard readers.
  <!-- Sources: docs/architecture.md:270-274. -->
- **Deletion or replay.** floe's encryption does not stop someone deleting
  your profile, or putting back an older valid copy of it.
  <!-- Source: docs/architecture.md:32. -->
- **Leftovers outside the files.** Backups, snapshots, swap, and blocks
  still on the disk from earlier writes are outside this layer. Atomic
  replacement is not a guarantee of forensic erasure on SSDs or backups.
  <!-- Sources: docs/architecture.md:32; encryption proof.md:79. -->

## What is encrypted at rest

Each floe-owned profile file is sealed in an envelope that starts with the
bytes `FLOE\0` and a version byte, followed by a fresh 24-byte random nonce
and XChaCha20-Poly1305 ciphertext. A separate key is derived for each
filename (including the container identifier) with HKDF-SHA256, and the
format version and filename are bound into the authentication.
<!-- Sources: src/profile.rs:29-33,65-92; docs/architecture.md:24. -->

The files covered are:

- `session.json`, `pins.json`, and their invalid-model recovery copies
  (`session.invalid-*`, `pins.invalid-*`) cover open and Saved tabs, workspaces,
  containers, profile identifiers, bookmarks, folders, and splits;
<!-- Sources: docs/architecture.md:26; encryption proof.md:9. -->
- `history.json` (Personal) and `history-<container UUID>.json` (added
  containers), plus `imports-<container>.sqlite`: visited pages, searches,
  and imported history;
<!-- Sources: docs/architecture.md:27,38; encryption proof.md:10. -->
- `imports-<container>.sqlite.logins`: the per-container login index —
  sites, usernames, never-save choices, opaque credential identifiers and
  unfinished operations. This index contains no passwords;
<!-- Sources: crypto-proof.md security statement; docs/architecture.md:264. -->
- `preferences.json`, `downloads.json`, `shield.json`, `icons.json`,
  `background.image`, `canvas.id`, and the legacy `canvas.json`: settings,
  the download list, blocker choices, tab icons, your custom background
  picture, and Canvas identifiers.
<!-- Sources: docs/architecture.md:28; encryption proof.md:11. -->

floe encrypts these records in memory before writing a temporary file.
It syncs that file and atomically replaces the destination in the same
directory. Every startup also checks for recognized temporary files left
by older writers, even after an upgrade. It replaces readable copies with
encrypted copies under their original names so they remain recoverable
without replacing newer settings or tabs. This cannot erase earlier disk
blocks, snapshots or backups.

**Saved passwords** live in a separate encrypted vault for each container.
The OS credential store holds its random device key. Your Canvas token
remains separate. Device verification is required for each use. Set a vault
passphrase to require a second factor even if another program can read the
Windows device key. A typed name can be remembered in memory for up to five
minutes for that tab and site. See [migration, encrypted backups and
recovery](security/vault-recovery.md).

What stays visible even with the files sealed: filenames, file sizes,
timestamps, the profile lookup UUID, and opaque container identifiers.
<!-- Sources: docs/architecture.md:32; crypto-proof.md security statement. -->

## How the keys are stored

floe generates a random 256-bit master key with the operating system's
random source. One key per profile; a separate derived key per file, as
above. The master and derived buffers are held in memory that is wiped when
dropped.
<!-- Sources: src/profile/unlock.rs:84-93 (32-byte key fetch);
     docs/architecture.md:16,24; encryption proof.md:7. -->

- **macOS: Keychain.** The key is stored through the native keyring backend
  in the login Keychain.
  <!-- Sources: src/profile/vault.rs:6-11; docs/architecture.md:16. -->
- **Windows: Credential Manager.** Keys are protected by Windows Credential
  Manager (DPAPI-backed, tied to the user's Windows login). floe writes a
  generic, current-user credential with local-machine persistence, so a
  profile or login key should not roam to another machine on a managed
  account.
  <!-- Sources: src/profile/vault.rs:1-2,13-49 (current-user generic
       credential, CRED_PERSIST_LOCAL_MACHINE); docs/architecture.md:16,266;
       wording confirmed by the maintainer, 2026-12-29. -->

The file `profile.key-id` in your profile folder does not hold the key. It
holds a public random UUID that locates the credential above, plus a sealed
migration state. A folder copy without the matching system credential
cannot be opened — which is why copying a profile to a new computer does
not, by itself, restore it.
<!-- Sources: src/profile/unlock.rs:10-11,152-181,261-265;
     docs/architecture.md:16; README.md:12,18. -->

Two limits follow from this and are worth knowing before you rely on a
profile:

- **Do not open an upgraded profile with an older build.** Older builds do
  not know the newer format, and recovery needs both the profile folder and
  its matching credential.
  <!-- Sources: README.md:12,18; docs/architecture.md:16. -->
- **Older Windows entries may still roam.** New floe secrets use
  local-machine persistence, and existing Canvas entries switch to it on
  use, but copies that roamed before cannot be recalled.
  <!-- Sources: docs/architecture.md:266; src/profile/vault.rs:63-102;
       crypto-proof.md security statement. -->

## What is not covered

- **The web engine's own storage.** WebKit on macOS and WebView2 on Windows
  manage cookies, caches, site data (localStorage, IndexedDB) and their own
  browsing records. These records can contain readable URLs. Starting a
  fresh floe profile does not sign you out of websites.
  On Windows, floe asks WebView2 to clear browsing and download history
  and its disk cache at startup, after navigation and on normal exit.
  Cookies and site storage remain available for sign-in. This cleanup is
  asynchronous. A live copy, a crash before cleanup, or an engine failure
  can leave readable records. floe retries on the next startup. WebKit on
  macOS manages its own records separately.
  <!-- Sources: docs/architecture.md:32; crypto-proof.md security statement. -->
  Settings → **Clear browsing data** (in the Browsing section) can erase
  the open container's history and ask the engine to erase its cookies,
  site data and cache; saved passwords, tabs and other containers stay.
  <!-- Sources: docs/architecture.md:40; src/desktop/settings.js:146-147. -->
- **Files and exports outside floe.** Downloaded files, passwords CSV
  exports (unencrypted by design — delete the export after importing),
  other browsers' data, old Drift preferences, the clipboard, OS snapshots
  and backups.
  <!-- Sources: docs/architecture.md:32; README.md:19,72. -->
- **Earlier logins.** Old system entries can still expose names and passwords
  until you choose **Move earlier logins**. A verified encrypted copy precedes
  retirement. Missing, conflicting or incompatible entries stay indexed for
  recovery. Earlier backups or roaming copies cannot be recalled.
- **Credentials with no login index.** A saved password from before the
  encrypted index existed, with no index or operation record, cannot be
  safely attributed to a profile. floe does not enumerate, adopt or delete
  such unrelated legacy credentials; if the only index and its backups are
  lost, those entries can become inaccessible through floe.
  <!-- Sources: crypto-proof.md "Orphan boundary"; docs/architecture.md:266. -->
- **Quarantine copies.** When floe sets a damaged file aside (below), it
  moves the original bytes unchanged — including any readable data that was
  already in the file before encryption. Keep the `quarantine` folder as
  private as the profile itself.
  <!-- Sources: docs/architecture.md:16; README.md:18. -->

## If a file is damaged

floe authenticates recognized encrypted stores before loading them. It
also checks that it can decode Personal and container history, including
legacy history before migration. Incomplete JSON or a malformed history
entry triggers the same prompt as an authentication failure. You can
choose **Try Again**, explicitly set files aside, or quit. A missing key
or damaged key marker also requires a decision.
<!-- Sources: docs/architecture.md:16-18; src/profile/unlock.rs:188-259,267-320;
     bundle-proof.md conflict resolution 7. -->

- **Try Again** rechecks the original files in place. Choosing quit, or
  cancelling, never moves anything. Only the explicit set-aside choice —
  **Set Aside** on macOS, **Continue** on Windows — authorizes floe to move
  files. On Windows, Try Again is the default button.
  <!-- Sources: crypto-proof.md follow-up "Ask before moving anything";
       README.md:17. -->
- On confirmation, floe moves the exact original bytes into a new
  `quarantine/<UUID>/` folder. Healthy stores stay usable, including the
  independent pin backup. For a missing key or a damaged marker, the old
  stores move first and the old marker moves last, under the profile lock.
  <!-- Sources: src/profile/unlock.rs:112-150; docs/architecture.md:16. -->
- No recovery path deletes the original key or substitutes plaintext for an
  encrypted store. A locked store, an unavailable credential store, or an
  I/O failure offers a retry instead.
  <!-- Sources: crypto-proof.md findings A07/B01/B02/C01/C14;
       docs/architecture.md:16; src/profile.rs:1-2. -->
- Starting fresh after losing the key cannot decrypt the old files, and
  does not sign you out of websites (the engine's sign-ins are separate,
  above). A permanently lost key cannot be recreated; preserving recovery
  means keeping the whole profile folder together with its matching system
  credential.
  <!-- Sources: README.md:17-18; crypto-proof.md follow-up. -->

One Windows detail behind the prompt: when floe first saves a new profile
key, Windows can briefly report the entry missing. floe now reads the entry
back and retries only a missing entry, for at most about two seconds,
before publishing the marker — it never generates a replacement key.
<!-- Sources: crypto-proof.md follow-up "Windows key readback" (commit 2696d6e);
     src/profile/unlock.rs:233-241. -->

## What the address bar shows

The address always belongs to the page you can see. While another page is on
its way, the bar says "Opening…". If that page cannot be reached, the old page
keeps its own address, and a website cannot put another site's address above
its own content by starting a load that never ends. Versions before
2026-12-29 did not do this in every case, so update if you built floe earlier.

**"Not secure" means the page came over plain HTTP.** floe asks every site
for HTTPS first. Only if the site has none does it open the `http://`
address, and only the exact one that was asked for. Anyone on the network
can then read or change that page, and somebody who can block HTTPS on
the network can cause it, as in other browsers. An address typed with
`https://` never falls back when HTTPS fails. If the site itself answers it
with a redirect to its `http://` address, floe follows that. Cookies that a
site did not mark as `Secure` are sent over HTTP too, also those imported
from Safari. floe does not save or fill passwords on such a page. HTTPS pages
still load nothing over HTTP and cannot post a form there. A form that only
makes a longer address (GET) counts as a link.
<!-- Sources: src/address.rs (secured, unsecured); src/desktop/plain.rs;
     src/filter.rs (webkit_policy); tests/plain_http.py. -->

## Telemetry and floe's own network traffic

This section is deliberately narrower than "floe sends nothing at all."

- At `77809bc`, the dependency list in `Cargo.toml` contains no analytics or
  telemetry package, and a source search found no floe analytics endpoints.
  Settings → Security says: "floe does not collect or send usage data."
  <!-- Sources: Cargo.toml:14-53; src/desktop/security.js:13;
       audit A diagnostics row; audit C "What held up". -->
- That does **not** cover traffic floe makes for other reasons, or traffic
  made by others:
  - pages you visit, and searches you submit to the engine you chose
    (Google by default) — what you type in the address bar stays on the
    device until you submit it;
    <!-- Sources: docs/architecture.md:11; src/desktop/security.js:11,21. -->
  - on macOS, native fetches for the icon of a page: the icon links it names,
    best first, then `/favicon.ico` of its site, until one is a picture. They
    happen when the page arrives and when it changes its links, at most once a
    second. HTTPS only (except a loopback site's own icon), at most five
    redirects, each checked like the first address. No cookies, credentials or
    referrer. The user agent is the one that pages see. No icon service is used;
    <!-- Sources: src/desktop/favicon.rs (within_reach, follow, search);
         src/desktop/favicon.js; src/desktop/macos_icons.rs. -->
  - only in a build with the Cargo feature `widgets`, which is off by
    default: if you connect Canvas, an initial refresh when the widget
    appears, a check once a minute while it is mounted, and a refresh once
    ten minutes have passed when connected and the document is visible.
    Disconnecting removes the saved Canvas credential. A build without the
    feature never reads, uses or removes a credential that an earlier version
    saved. It stays in the system credential store until you delete it there;
    <!-- Sources: src/desktop/canvas.js:99,104,163-165;
         src/desktop/canvas.rs:253-275,686-687;
         audit A finding P3-09 (same intervals, at 6603c57). -->
  - eligible builds send two small requests to github.com, for the signed
    list of the latest release, about ten seconds after floe opens and every four
    hours after that. No cookies, no identifier and no version number, only the
    user agent `floe`. GitHub sees your IP address. The app itself is downloaded
    from GitHub only after native confirmation. Redirects are followed to
    `objects.githubusercontent.com` and `release-assets.githubusercontent.com`
    and nowhere else. There is no switch for this yet. Default Windows builds and builds
    without an update key skip these checks.
    <!-- Sources: src/update/fetch.rs; src/desktop/update/mod.rs (FIRST, EVERY);
         docs/updates.md. -->
  - the bundled ad/tracker list is compiled into floe; there are no remote
    list updates or reputation lookups from floe.
    <!-- Sources: docs/architecture.md:157; README.md:90. -->
  - optional diagnostics: setting `FLOE_DIAGNOSTICS=1` logs startup,
    filter and page-load milestones without logging addresses.
    <!-- Sources: README.md:38; src/desktop/mod.rs:70,159,2026. -->
- WebKit, WebView2 and the operating system can still connect on their own
  — for example certificate checks and updates. On Windows floe also
  disables WebView2's background networking at startup, which suppresses
  Edge configuration lookups, but OS services can still connect
  independently.
<!-- Sources: docs/architecture.md:161; src/desktop/security.js:43-45;
     src/desktop/windows.rs:581-587. -->

So the honest claim is limited: no floe analytics code was found in the
manifest or searched source at `77809bc`. It is not a certification that no
traffic exists.
<!-- Sources: audit A diagnostics row ("insufficient to certify zero traffic");
     Cargo.toml:14-53. -->

## Updates

floe installs a newer version only if it is signed with a key that is compiled
into the app, has the exact size and SHA-256 that were signed, and is newer than
the one that runs. On a Mac it also has to be signed by the same developer team
and notarized by Apple. Windows self-update is off by default. If enabled,
both programs and setup require valid Authenticode signatures with identical
leaf certificates. The host requires native consent for the exact signed offer,
persists the highest authenticated version and rejects expired releases.
[updates.md](updates.md) lists the checks and failure behavior.

- **What this protects against:** a changed download, a broken or hostile
  connection, a wrong redirect, an old version offered as a new one, and somebody
  who can write to the GitHub releases but does not have the update key.
- **What it does not:** loss of both the update key and platform signing
  identity, and programs that already
  run under your account. Those can change floe without any update.
- Somebody who controls the connection can keep you from hearing of an update.
  They cannot make floe install anything.
<!-- Sources: src/update/; src/desktop/update/; tests/update_app.py;
     src/update/tests.rs. -->

## Dependency auditing

On 2026-12-29 the bundle check at `77809bc` ran `cargo audit` (cargo-audit
0.23.0) against the RustSec advisory database: 364 crate dependencies
scanned, exit 0, no vulnerabilities and no warnings. `Cargo.lock` was
unchanged from the earlier audited commit `2696d6e`.
<!-- Source: bundle-proof.md "cargo audit" section (advisory DB HEAD a55cc7f). -->

That scan passed because an earlier finding had been fixed first: at
`6603c57` the bundled SQLite binding matched RUSTSEC-2026-0459. The fix
moved floe to rusqlite 0.44 with libsqlite3-sys 0.41 (bundled SQLite
3.55.0) and resolves the previously yanked transitive entry.
<!-- Sources: crypto-proof.md "RustSec and SQLite"; Cargo.toml:30. -->

A clean scan is a point-in-time result, not a standing guarantee. At
`77809bc` there is no CI workflow in this repository running `cargo audit`
on a schedule or on changes — the scans above were run manually for the
December 2026 proofs. Putting one in CI is on the roadmap below.
<!-- Sources: repository search at 77809bc (no .github workflow);
     audit A finding P2-08; audit C open-source blockers, item 4. -->

## Known limitations and open items

These are open at `77809bc`, from the December 2026 audits and the bundle
proof's "Not checked" list. Items the audits found at `6603c57` and the
bundle then fixed — damaged-file recovery, second-launch hand-off, clearing
Personal browsing data, the SQLite advisory, Windows roaming persistence for
new secrets — are described above in their fixed form, not repeated here.
<!-- Sources: bundle-proof.md (merged commits, conflict resolutions);
     audit C findings 1,2,5,12,16. -->

- **Mac builds are not notarized for distribution yet.** The build script
  signs ad hoc by default, can sign with a Developer ID identity you supply
  (hardened runtime, timestamped), and verifies the result with
  `codesign --verify --strict` — but it contains no notarization submission,
  stapling, or Gatekeeper assessment step. Expect Gatekeeper friction with
  downloaded builds until that workflow exists.
  <!-- Sources: tools/macos-app.sh:24,87-95; audit A finding P1-02;
       bundle-proof.md (installed app: ad-hoc signing). -->
- **Windows builds have no publisher signature yet.** No Authenticode
  signing or verification step was found in the repository, and the manual
  GNU build needs a matching `WebView2Loader.dll` beside the executable.
  <!-- Sources: audit A finding P2-06; README.md:26. -->
- **Mac passkeys need Apple's browser entitlement, which floe does not
  have.** Registration and assertion for arbitrary sites require
  `com.apple.developer.web-browser.public-key-credential`, a matching
  provisioning profile, and Apple approval for an organization account —
  a Developer ID signature alone is not enough. The build script can embed
  a profile if you supply one, but it has not been run with a real profile
  yet. Until then floe offers **Sign in with Safari** when a page asks for
  a passkey. It hands Safari the address of the page and nothing else: only
  https (or http on this computer), never a user name or password in it,
  and only the site's front page if the address carries a code or token.
  A page can make the offer appear, but not draw, cover or press it: it is a
  native card above the page, kept inside it, and only you can accept it.
  macOS shows the page in a small Safari window in front of floe, or in Safari
  itself if your default browser is another one that takes such windows.
  Windows passkeys go through WebView2 and Windows Hello.
  <!-- Sources: docs/architecture.md:185-191,207; tools/macos-app.sh:9-13,63-96;
       README.md:94; src/address.rs (handoff); bundle-proof.md Not checked. -->
- **Bringing sign-ins over from Safari needs Full Disk Access.** This happens
  only on a Mac, and only after you press **Import from Safari**, **Import
  again** or **Bring sign-in back to floe**. macOS keeps Safari's cookie file
  closed until you turn on the floe switch under Privacy & Security → Full
  Disk Access. That switch is wider than floe needs, and macOS has no smaller
  one: while it is on, a compromised floe could read any of your files. You
  can turn it off again after the import, and what came over stays.
  floe reads that one file, only to read it, once per press, in memory. The
  import copies the cookies of sites you seem to be signed in to, and the
  card copies those of one site. Expired cookies and cookies tied to another
  site stay behind, and the import also leaves out trackers on floe's
  blocklist. They go into the
  container that is in front, where they replace cookies of the same name.
  floe never copies the file, and never logs or stores a value itself. The
  same sign-in is then in both browsers, so signing out in one can sign you
  out in the other. Copied cookies are kept by the web engine like any
  others, outside floe's profile encryption.
  <!-- Sources: src/desktop/macos_safari.rs; src/desktop/macos_return.rs;
       src/jar.rs; src/waiting.rs;
       docs/architecture.md "Import from Safari". -->
- **Some sign-ins cannot come back from Safari.** Safari does not save cookies
  that end with the session, and floe cannot get at sign-ins in local storage,
  private windows or named Safari profiles. floe says that it copied cookies,
  never that you are signed in.
  <!-- Sources: src/desktop/macos_return.rs (land, stayed). -->
- **SmartScreen is off on Windows.** floe disables WebView2's
  `msSmartScreenProtection` feature, so Windows does not warn you about
  known dangerous sites the way Edge would. Settings → Security discloses
  this. floe's local blocker serves a different purpose (ads and trackers
  on your device, no reputation lookups).
  <!-- Sources: src/desktop/windows.rs:581-582; src/desktop/security.js:45;
       audit A finding P2-05; audit C finding 15. -->
- **Live device verification on signed builds is still unverified.**
  Touch ID / account-password fallback on macOS and Windows Hello were not
  exercised in signed release builds in the December 2026 proofs; the
  tests used synthetic accounts and headless fixtures. Mac GUI recovery
  dialogs were likewise not checked on screen.
  <!-- Sources: bundle-proof.md Not checked; crypto-proof.md
       follow-up Not checked; audit A finding P2-04. -->
- **Backup, restore and device transfer are unverified.** Whether an OS
  backup or a move to a new machine preserves access to an encrypted
  profile has not been tested, and the bundle proof left the real profile
  untouched on purpose.
  <!-- Sources: README.md:18 ("OS backup and device transfer have not been
       verified"); bundle-proof.md Not checked. -->
- **Camera and microphone on macOS have no per-site prompt in floe.** The
  bundle declares no camera/microphone usage text, and floe registers no
  media-capture permission handler, so enabling calls properly needs a
  per-origin prompt first (audit C finding 7, code-confirmed and dormant
  at `6603c57`; no such handler was found at `77809bc` either).
  <!-- Sources: audit-c-crosscheck.md finding 7; tools/macos-app.sh:33-61
       (Info.plist template has no camera/microphone keys); source search. -->
- **No independent review.** The December 2026 audits were read-only
  defensive reviews plus regression tests. They were not adversarial
  exploitation attempts or cryptographic analysis.
  <!-- Sources: audit-a-security.md scope note; encryption proof.md:81. -->

## Trust roadmap

Planned, not done. Nothing in this table is a promise that it has happened.

| Item | Status |
| --- | --- |
| Reproducible builds anyone can verify against source | Planned — not done. Audits checked that crate archives match the lockfile; that is not build reproducibility. <!-- Sources: audit A reproducibility section; no reproducible-build procedure in repo at 77809bc. --> |
| Signed distribution builds (notarized Mac builds, signed Windows builds) with published hashes | Planned — not done. Local ad hoc signing exists; notarization and Authenticode do not (see limitations above). <!-- Sources: tools/macos-app.sh:87-95; audit A findings P1-02, P2-06. --> |
| Independent security / cryptographic audit | Planned — not done. No independent review has taken place (see above). <!-- Sources: encryption proof.md:81; crypto-proof.md Not checked. --> |
| Open development (public repository, public issues handled safely) | The repository is public under the [MIT license](../LICENSE), with [third-party notices](../THIRD-PARTY-NOTICES.md). Report security problems privately, as [SECURITY.md](../SECURITY.md) describes. |
| Scheduled `cargo audit` in CI | Planned — not done. Scans so far were manual point-in-time runs (see above). <!-- Sources: audit A finding P2-08; audit C blocker 4; repo search at 77809bc. --> |

## How to check these claims

Everything above should be checkable in this repository:

- encryption envelope, per-file keys, no-plaintext-fallback:
  `src/profile.rs`, `src/profile/tests.rs`;
- key storage (Keychain / Credential Manager, local persistence):
  `src/profile/vault.rs`, `src/profile/unlock.rs`;
- damaged-file prompts and quarantine:
  `src/profile/unlock.rs`, `src/profile.rs` (`quarantine_damaged`),
  `README.md` ("If the local profile won't open");
- what is encrypted, what is outside it, offline behaviour:
  `docs/architecture.md` ("Local profile encryption", "Passwords and
  device verification");
- network behaviour: `Cargo.toml`, `src/desktop/security.js` (the same
  text Settings shows), `src/desktop/windows.rs` (WebView2 flags),
  `src/desktop/canvas.rs`, `src/desktop/macos.rs` (icon fetch);
- updates: `src/update/`, `src/desktop/update/`, `docs/updates.md`,
  `docs/releasing.md`;
- signing and passkey limits: `tools/macos-app.sh`,
  `docs/architecture.md` ("Edit keys and passkeys on macOS");
- dependency versions behind the audit claim: `Cargo.toml`, `Cargo.lock`.

If this page and the code disagree, trust the code — and please report the
disagreement privately, via [SECURITY.md](../SECURITY.md).
