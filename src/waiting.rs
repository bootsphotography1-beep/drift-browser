//! What floe remembers about an import from Safari: that there was one, and for a
//! quarter of an hour that somebody went to System Settings to allow it. macOS may
//! close floe and open it again once they have, and floe then goes on where they
//! were. No sign-in and no cookie is ever in here.
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

pub const FILE_NAME: &str = "safari.json";
/// Long enough to find a switch, and no longer.
pub const PATIENCE: u64 = 15 * 60;

/// What to bring over, and where to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// The container that was in front when the button was pressed.
    pub workspace: u64,
    /// The store of that container. Both have to fit, so that a sign-in never ends up
    /// in another one.
    pub profile: Option<[u8; 16]>,
    /// One site and no other, or else all of them.
    pub site: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pause {
    /// In seconds since 1970.
    pub since: u64,
    /// It began in Settings or on a card, and not in the tour.
    pub alone: bool,
    pub job: Job,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub imported: bool,
    pub pause: Option<Pause>,
}

/// Whether a press from `since` still counts. By the clock on the wall, so that a Mac
/// that slept in between does not make it last longer. A clock that was set back ends
/// it too.
pub fn counts(since: u64, now: u64) -> bool {
    now.checked_sub(since).is_some_and(|gone| gone <= PATIENCE)
}

impl Note {
    /// A pause counts once and not for long.
    pub fn read(bytes: &[u8], now: u64) -> Self {
        let mut note: Self = serde_json::from_slice(bytes).unwrap_or_default();
        note.pause
            .take_if(|p| !counts(p.since, now) || p.job.site.as_deref() == Some(""));
        note
    }

    pub fn load(path: &Path, now: u64) -> Self {
        crate::profile::read(path, 64 * 1024)
            .map(|bytes| Self::read(&bytes, now))
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        crate::profile::write(path, &serde_json::to_vec(self)?)
    }

    /// Like `save`, but an older note never stays behind: what was called off must not
    /// go on by itself. If it cannot even be removed, it runs out by `PATIENCE`.
    pub fn replace(&self, path: &Path) -> io::Result<()> {
        self.save(path).or_else(|_| std::fs::remove_file(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(since: u64, site: Option<&str>) -> Vec<u8> {
        let job = Job {
            workspace: 1,
            profile: None,
            site: site.map(Into::into),
        };
        serde_json::to_vec(&Note {
            imported: true,
            pause: Some(Pause {
                since,
                alone: false,
                job,
            }),
        })
        .unwrap()
    }

    #[test]
    fn a_pause_is_short() {
        let goes_on = |bytes: &[u8], now| Note::read(bytes, now).pause.is_some();
        assert!(goes_on(&note(1000, None), 1000));
        assert!(goes_on(&note(1000, Some("example.com")), 1000 + PATIENCE));
        assert!(!goes_on(&note(1000, None), 1001 + PATIENCE));
        assert!(
            !goes_on(&note(1000, None), 999),
            "a clock that was set back"
        );
        // Without its name one site must never turn into all of them.
        assert!(!goes_on(&note(1000, Some("")), 1000));
        // That there was an import is not forgotten with it.
        assert!(Note::read(&note(1000, None), 1001 + PATIENCE).imported);
    }

    #[test]
    fn a_note_that_cannot_be_read_says_nothing() {
        for bytes in [&b""[..], b"{", b"[]", br#"{"pause":{"since":1}}"#] {
            assert_eq!(Note::read(bytes, 1), Note::default());
        }
        assert_eq!(Note::read(b"{}", 1), Note::default());
    }
}
