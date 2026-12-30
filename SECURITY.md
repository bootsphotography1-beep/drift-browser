# Security policy

<!-- Source for the private
     reporting route: audit A, finding P2-08
     (floe-audits-2026-12-28/audit-a-security.md). -->

This file is for people who find a security problem in floe. For what floe
does and does not protect, see [docs/security.md](docs/security.md).

floe encrypts its own saved tabs, pins, settings and history files on your
device. The web engine can keep separate readable history, cookies and
caches. Full-folder backups can include these records. Downloads are
ordinary files. Windows cleanup of WebView2 history and disk cache can be
interrupted. Please report failures using a disposable profile and a
synthetic URL.

## Supported versions

| Version | Supported |
| --- | --- |
| Latest release | Yes |
| Older versions | No |

<!-- Sources: Cargo.toml:3 (version 0.2.0), README.md:10 ("v0.2 is a development
     build"), commit 77809bc. Supported-versions policy confirmed by the
     maintainer, 2026-12-29. -->

Only the latest release receives security fixes. floe has no stable release
yet — 0.2.0 is still a development build — so until a first stable release
exists, the current development build is the version to report against and
to update to.
<!-- Sources: README.md:10; Cargo.toml:3,6 (publish = false). -->

## Reporting a vulnerability

**Do not open a public issue for a security problem.** A public report can
put other people's profiles, passwords and logs at risk before a fix exists.
<!-- Source: audit A finding P2-08, scenario and fix. -->

Report privately by email to **bootsphotography1@gmail.com**, with the
subject prefix `[floe security]` — for example,
`[floe security] Profile recovery prompt …`. Please use that prefix so
security reports are not lost among other mail.
<!-- Source: maintainer-confirmed reporting route, 2026-12-29; audit A P2-08
     requires a monitored private route instead of a public issue. -->

When you report, please include:

- the floe version or commit you tested, and your operating system;
- steps to reproduce the problem with a throwaway profile and made-up data
  only;
- what you expected, what happened, and the impact you think it has.

Please do **not** attach:

- a real floe profile folder, `profile.key-id` together with its matching
  system credential, passwords, cookies, or a passwords CSV export;
- logs or screenshots that contain real addresses, names, tokens or other
  private data. Redact these first, or describe the shape of the data
  instead.

Redaction is part of the report, not an optional extra.
<!-- Source: audit A finding P2-08 (sensitive logs/profiles in public issues). -->

## Disclosure timeline

These are target times, confirmed by the maintainer on 2026-12-29.

- **Acknowledgement:** aim to acknowledge a private report within 3 business
  days.
- **Triage:** aim to confirm or dispute the report, and agree a severity,
  within 7 business days of acknowledgement.
- **Fix:** aim to release a fix for the latest release as soon as the
  severity allows, and to tell the reporter what users should do in the
  meantime. Until a first stable release exists, the "fix" may be a commit
  on the development branch plus a note telling users to update or stop
  using the affected feature.
- **Coordinated disclosure:** agree a disclosure date with the reporter.
  The aim is to publish details after a fix is available, and to credit the
  reporter unless they prefer to stay anonymous. If no date is agreed, the
  default is 90 days after acknowledgement.

## Scope

In scope (floe code in this repository):

- local profile encryption at rest, key handling, and damaged-file recovery;
- the saved-password index, the credential-store integration, and the
  device-verification checks that gate floe's own password operations;
- the local chrome interface and its boundary with web pages;
- import handling for data floe reads from other browsers or from files the
  user supplies;
- navigation, request filtering and downloads as floe implements them.

<!-- Sources: docs/architecture.md:9-11 (chrome/page boundary), :16-32 (profile
     encryption), :262-274 (passwords and device verification); README.md:68-72
     (import and passwords CSV). -->

Out of scope:

- bugs in WKWebView, WebView2 or the operating system itself — report those
  to Apple or Microsoft — although a report is still welcome if floe's own
  configuration is what exposes them;
- a website, tracker or service that floe merely displays, and what that
  website does with data the user sends it;
- access through an already-unlocked user account, or other software already
  running as the signed-in user. The threat model in
  [docs/security.md](docs/security.md) explains why floe's device check does
  not cover this case;
- problems that need the user's real passwords, profile key, or an
  unencrypted export the user chose to make outside floe.

<!-- Sources: docs/architecture.md:32 (outside the encryption layer),
     :268 (device check cannot protect against software already able to read
     the credential store); crypto-proof security statement (out of scope list). -->
