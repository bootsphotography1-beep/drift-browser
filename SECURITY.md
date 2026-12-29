# Security policy

<!-- Draft prepared 2026-12-29 against commit 77809bc. Items marked TODO-FIN must be
     filled and the private reporting route tested before this file is published.
     Source for the reporting-route requirement: audit A, finding P2-08
     (floe-audits-2026-12-28/audit-a-security.md). -->

This file is for people who find a security problem in floe. For what floe
does and does not protect, see [docs/security.md](docs/security.md).

## Supported versions

| Version | Supported |
| --- | --- |
| 0.2.0 (current development build) | Yes |
| Earlier builds | No |

<!-- Sources: Cargo.toml:3 (version 0.2.0), README.md:10 ("v0.2 is a development
     build"), commit 77809bc. TODO-FIN: confirm this table, and whether any future
     release branch will be supported, before publishing. -->

floe has no stable release yet, so security fixes are made in the current
development build only.
<!-- Source: README.md:10; Cargo.toml:3,6 (publish = false). -->

## Reporting a vulnerability

**Do not open a public issue for a security problem.** A public report can
put other people's profiles, passwords and logs at risk before a fix exists.
<!-- Source: audit A finding P2-08, scenario and fix. -->

**TODO-FIN — private reporting contact:** add one monitored private route
here before publishing, and test that it works. For example, a private
vulnerability-reporting form or a monitored security inbox. Do not publish a
personal address that is not monitored for these reports.
<!-- TODO-FIN: fill in the route. Audit A P2-08 requires a monitored private
     route and verification before linking it from the README. -->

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

**TODO-FIN: confirm these target times before publishing.** They are draft
targets, not promises already in place.

- **Acknowledgement:** aim to acknowledge a private report within 3 business
  days.
- **Triage:** aim to confirm or dispute the report, and agree a severity,
  within 7 business days of acknowledgement.
- **Fix:** aim to release a fix for supported builds as soon as the severity
  allows, and to tell the reporter what users should do in the meantime. For
  a development build with no release channel yet, the "fix" may be a commit
  on the development branch plus a note telling users to update or stop using
  the affected feature.
- **Coordinated disclosure:** agree a disclosure date with the reporter.
  The aim is to publish details after a fix is available, and to credit the
  reporter unless they prefer to stay anonymous. If no date is agreed, the
  draft default is 90 days after acknowledgement.

<!-- TODO-FIN: confirm or replace every time above, including whether a 90-day
     default is realistic for a solo-maintained development build. -->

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
