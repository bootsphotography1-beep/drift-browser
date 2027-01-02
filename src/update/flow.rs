//! What the button may do, and when. It only decides. The host downloads, checks
//! and installs, and tells how that went.
use super::{newer, Offer, Reason, Version};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// There is nothing newer, so there is no button.
    #[default]
    Idle,
    Available,
    Downloading {
        got: u64,
    },
    /// All of it is there. Its checksum and signatures are being looked at.
    Checking,
    /// Checked, and only waits for floe to close.
    Ready,
    Failed(Reason),
}

/// What floe remembers between two starts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The version that ran last.
    pub ran: Option<Version>,
    /// The version whose prompt has been on screen. It is never shown again.
    pub prompted: Option<Version>,
    pub highest: Option<Version>,
}

/// What the host has to do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    Confirm(Offer, bool),
    /// Close floe the way Quit does. `leave` says what to install after that.
    Restart,
    /// The memory has changed.
    Save,
}

/// What to do once every window has closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leave {
    pub offer: Offer,
    pub reopen: bool,
}

#[derive(Debug)]
pub struct Flow {
    running: Version,
    memory: Memory,
    phase: Phase,
    offer: Option<Offer>,
    approved: Option<Offer>,
    /// The prompt next to the button.
    prompt: bool,
    /// Somebody chose to have it installed without a restart now.
    later: bool,
    reopen: bool,
    /// This is the first start after an update.
    fresh: bool,
    /// What became of the last attempt to install, from before this start.
    broke: Option<(Version, Reason)>,
}

impl Flow {
    pub fn new(running: Version, mut memory: Memory, broke: Option<(Version, Reason)>) -> Self {
        // A profile that no version has written to yet is new, not updated.
        let fresh = (memory.ran.as_ref()).is_some_and(|ran| newer(&running, ran).is_ok());
        // Migrate profiles written before the high-water mark existed.
        memory.highest = [
            memory.highest,
            memory.prompted.clone(),
            memory.ran.clone(),
            Some(running.clone()),
        ]
        .into_iter()
        .flatten()
        .max_by(Version::cmp_precedence);
        memory.ran = Some(running.clone());
        Self {
            // It is there now, whatever was said of the attempt.
            broke: broke.filter(|(version, _)| newer(version, &running).is_ok()),
            running,
            memory,
            phase: Phase::Idle,
            offer: None,
            approved: None,
            prompt: false,
            later: false,
            reopen: false,
            fresh,
        }
    }

    pub fn running(&self) -> &Version {
        &self.running
    }
    pub fn memory(&self) -> &Memory {
        &self.memory
    }
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn offer(&self) -> Option<&Offer> {
        self.offer.as_ref()
    }
    pub fn prompt(&self) -> bool {
        self.prompt
    }
    pub fn later(&self) -> bool {
        self.later
    }
    pub fn fresh(&self) -> bool {
        self.fresh
    }

    /// Whether looking for another version could change anything.
    pub fn settled(&self) -> bool {
        matches!(
            self.phase,
            Phase::Idle | Phase::Available | Phase::Failed(_)
        )
    }

    /// Even an expired release or one for a different platform retires older offers.
    pub fn observe(&mut self, version: &Version) -> bool {
        let floor = self.memory.highest.as_ref().unwrap_or(&self.running);
        if newer(version, floor).is_err() {
            return false;
        }
        self.memory.highest = Some(version.clone());
        self.disarm();
        true
    }

    pub fn disarm(&mut self) {
        self.approved = None;
        self.offer = None;
        self.phase = Phase::Idle;
        self.prompt = false;
        self.later = false;
        self.reopen = false;
    }

    pub fn found(&mut self, offer: Offer) -> bool {
        if !self.observe(&offer.version) || offer.current().is_err() {
            return false;
        }
        self.phase = match self.broke.take() {
            Some((version, reason)) if version == offer.version => Phase::Failed(reason),
            _ => Phase::Available,
        };
        self.prompt =
            self.phase == Phase::Available && self.memory.prompted.as_ref() != Some(&offer.version);
        self.later = false;
        self.offer = Some(offer);
        true
    }

    /// The button, in whatever state it is.
    pub fn press(&mut self) -> Option<Task> {
        match self.phase {
            Phase::Available | Phase::Failed(_) => self.request(false),
            Phase::Ready => {
                self.leave()?;
                self.reopen = true;
                Some(Task::Restart)
            }
            _ => None,
        }
    }

    /// "Install on next launch".
    pub fn postpone(&mut self) -> Option<Task> {
        match self.phase {
            Phase::Available | Phase::Failed(_) => self.request(true),
            Phase::Downloading { .. } | Phase::Checking | Phase::Ready => {
                self.later = true;
                None
            }
            Phase::Idle => None,
        }
    }

    fn request(&self, later: bool) -> Option<Task> {
        let offer = self.offer.clone()?;
        offer.current().ok()?;
        Some(Task::Confirm(offer, later))
    }

    /// Only the native host answers this request. A stale dialog grants nothing.
    pub fn approve(&mut self, offer: Offer, later: bool) -> Option<Offer> {
        if !matches!(self.phase, Phase::Available | Phase::Failed(_))
            || self.offer.as_ref() != Some(&offer)
            || offer.current().is_err()
        {
            return None;
        }
        self.approved = Some(offer.clone());
        self.phase = Phase::Downloading { got: 0 };
        self.prompt = false;
        self.later = later;
        Some(offer)
    }

    /// The prompt is on screen.
    pub fn shown(&mut self) -> Option<Task> {
        let version = self.offer.as_ref().map(|o| o.version.clone());
        if !self.prompt || self.memory.prompted == version {
            return None;
        }
        self.memory.prompted = version;
        Some(Task::Save)
    }

    /// "Later", or the note after an update was closed. The button stays.
    pub fn dismiss(&mut self) {
        self.prompt = false;
        self.fresh = false;
    }

    pub fn progress(&mut self, now: u64) -> bool {
        match &mut self.phase {
            Phase::Downloading { got } if now > *got => {
                *got = now;
                true
            }
            _ => false,
        }
    }

    pub fn downloaded(&mut self) {
        if matches!(self.phase, Phase::Downloading { .. }) {
            self.phase = Phase::Checking;
        }
    }

    /// Only what was being checked can become ready.
    pub fn checked(&mut self) {
        if self.phase == Phase::Checking && self.approved.is_some() {
            self.phase = Phase::Ready;
        }
    }

    pub fn failed(&mut self, reason: Reason) {
        if matches!(self.phase, Phase::Downloading { .. } | Phase::Checking) {
            self.approved = None;
            self.phase = Phase::Failed(reason);
            self.later = false;
        }
    }

    /// floe is closing. An update that is ready goes in now, however it was closed.
    pub fn leave(&self) -> Option<Leave> {
        let offer = self.offer.as_ref().filter(|_| self.phase == Phase::Ready)?;
        if self.approved.as_ref() != Some(offer)
            || self.memory.highest.as_ref() != Some(&offer.version)
        {
            return None;
        }
        offer.current().ok()?;
        Some(Leave {
            offer: offer.clone(),
            reopen: self.reopen,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expiry_blocks_even_an_approved_staged_release() {
        let mut f = Flow::new(Version::new(1, 0, 0), Memory::default(), None);
        let mut offer = Offer {
            version: Version::new(2, 0, 0),
            file: crate::update::manifest::File::describe(
                "macos-arm64",
                "fixture.zip",
                &mut &b"fixture"[..],
            )
            .unwrap(),
            expires: u64::MAX,
        };
        assert!(f.found(offer.clone()));
        f.approve(offer.clone(), false).unwrap();
        f.downloaded();
        f.checked();
        assert!(f.leave().is_some());
        offer.expires = 1;
        f.approved = Some(offer.clone());
        f.offer = Some(offer);
        assert!(f.leave().is_none());
    }
}
