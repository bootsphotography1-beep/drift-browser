//! Updating floe from its own releases.
//!
//! What is trusted here is a signature, never a server. `manifest.rs` reads the
//! signed list of a release, `fetch.rs` talks to the two places that GitHub serves
//! releases from, and `flow.rs` says what the button may do next. Installing is up
//! to the host. docs/updates.md describes the whole way and docs/releasing.md how
//! a release is signed.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub mod fetch;
pub mod flow;
pub mod manifest;
#[cfg(test)]
mod tests;

pub use flow::{Flow, Phase};
pub use manifest::{Keys, Manifest, Offer};
pub use semver::Version;

/// Windows installers are manual-only until Authenticode provisioning is complete.
pub const ENABLED: bool = !cfg!(windows) || cfg!(feature = "windows-updater");

/// The one repository that floe is released from.
pub const REPOSITORY: &str = "bootsphotography1-beep/drift-browser";
/// The signed list of a release, and its signature.
pub const MANIFEST: &str = "floe-update.json";
pub const SIGNATURE: &str = "floe-update.json.minisig";

/// The version that is running.
pub fn running() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo only takes valid versions")
}

/// The page of a release. Made from a version, so nothing that came over the
/// network has a say in where it leads.
pub fn notes(version: &Version) -> String {
    format!("https://github.com/{REPOSITORY}/releases/tag/v{version}")
}

/// Why there is no update. Each has words of its own in `update.js`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// GitHub did not answer, or the connection broke off.
    Offline,
    /// The latest release brings nothing that floe could install here.
    Nothing,
    /// An address outside of the places that releases come from.
    Elsewhere,
    /// The list of the release is not signed with a key that floe knows.
    Unsigned,
    /// The list is signed, and does not make sense.
    Malformed,
    /// It is the version that is running, or one before it.
    Older,
    Expired,
    /// The file is not the one on the list.
    Mismatch,
    /// The app in the file was not signed by who signed this one.
    Publisher,
    /// Apple has not notarized it.
    Notarization,
    /// This copy of floe cannot be replaced from within.
    Place,
    /// The disk is full, or the folder cannot be written to.
    Storage,
    /// Everything was in order, and then the exchange did not work.
    Install,
}

pub type Result<T> = std::result::Result<T, Reason>;

/// Never the same one again and never an older one, whoever signed it.
pub fn newer(offered: &Version, running: &Version) -> Result<()> {
    // A release has three numbers and nothing else. Precedence ignores what is
    // behind a plus sign, so two different files could both be "the newest".
    if !offered.pre.is_empty() || !offered.build.is_empty() {
        return Err(Reason::Malformed);
    }
    if offered.cmp_precedence(running).is_gt() {
        Ok(())
    } else {
        Err(Reason::Older)
    }
}
