use super::{
    pending::{Handle, Payload, Slot},
    Brand, Entry, Error, Event, Fill, Gesture, Mask, Result, Selection, Target, AUTH_WINDOW,
};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const DISPATCH: Duration = Duration::from_secs(5);

pub(super) struct Prepared {
    data: Zeroizing<Vec<u8>>,
    code: Option<Zeroizing<String>>,
}

pub enum Preparation {
    RequestCardCode,
    Ready(FillPermit),
}

/// Move to the UI thread. Dropping a permit discards its pending values.
pub struct FillPermit {
    handle: Handle,
    completion: FillCompletion,
}

/// Contains no field values. Only an engine acknowledgement can report Filled.
pub struct FillCompletion {
    gesture: Gesture,
    target: Box<Target>,
    deadline: Instant,
}

impl Gesture {
    pub fn prepare_fill(
        self,
        selection: Selection,
        target: Target,
        code: Option<Zeroizing<String>>,
    ) -> Result<Preparation> {
        if target.scope != self.vault.scope {
            return Err(Error::UnsafeSite);
        }
        let (_, store) = self.open("Fill the selected floe login or card")?;
        let record = store.find(selection)?;
        if !target.origin.matches(&record.origin()?) {
            return Err(Error::UnsafeSite);
        }
        if record.card && code.is_none() {
            return Ok(Preparation::RequestCardCode);
        }
        let data = record.with_entry(&store.key, |entry| {
            match (entry, code.as_ref()) {
                (Entry::Login { .. }, None) => {}
                (Entry::Card { number, .. }, Some(cvv)) => {
                    let digits = if Mask::of(number).brand == Brand::Amex {
                        4
                    } else {
                        3
                    };
                    if cvv.len() != digits || !cvv.bytes().all(|b| b.is_ascii_digit()) {
                        return Err(Error::Invalid);
                    }
                }
                _ => return Err(Error::Invalid),
            }
            entry.encode()
        })?;
        let deadline = Instant::now() + DISPATCH;
        self.check(AUTH_WINDOW)?;
        let handle = self.vault.pending.put(
            Slot::Fill(target.tab),
            Payload::Fill(Prepared { data, code }),
            DISPATCH,
        )?;
        self.check(AUTH_WINDOW)?;
        Ok(Preparation::Ready(FillPermit {
            handle,
            completion: FillCompletion {
                gesture: self,
                target: Box::new(target),
                deadline,
            },
        }))
    }
}

impl FillPermit {
    /// Run on the UI thread. Rebuild live from the current engine state,
    /// and guard the actual destination again inside the engine script.
    pub fn dispatch(
        self,
        live: &Target,
        send: impl FnOnce(&Target, Fill<'_>) -> Result<()>,
    ) -> Result<FillCompletion> {
        let Payload::Fill(prepared) = self.handle.take()? else {
            return Err(Error::Stale);
        };
        let entry = Entry::decode(&prepared.data, prepared.code.is_some())?;
        let fields = match entry {
            Entry::Login { username, password } => Fill::Login { username, password },
            Entry::Card {
                name,
                number,
                month,
                year,
            } => Fill::Card {
                name,
                number,
                month,
                year,
                cvv: prepared.code.as_deref().ok_or(Error::Invalid)?,
            },
        };
        self.completion.check(live)?;
        send(&self.completion.target, fields)?;
        Ok(self.completion)
    }
}

impl FillCompletion {
    fn check(&self, live: &Target) -> Result<()> {
        self.gesture.check(AUTH_WINDOW)?;
        if Instant::now() >= self.deadline {
            return Err(Error::Stale);
        }
        if live != self.target.as_ref() {
            return Err(Error::UnsafeSite);
        }
        Ok(())
    }

    pub fn finish(self, live: &Target, inserted: bool) -> Result<Event> {
        self.check(live)?;
        inserted.then_some(Event::Filled).ok_or(Error::Stale)
    }
}
