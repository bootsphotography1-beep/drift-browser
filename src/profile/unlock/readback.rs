use super::{fetch, invalid, io, Entry};
use std::time::Duration;

pub(super) fn verify(
    entry: &Entry,
    expected: &[u8],
    mut wait: impl FnMut(Duration),
) -> io::Result<()> {
    // CredWriteW can succeed before CredReadW sees the new entry. Retry
    // only this read, with at most two seconds of scheduled waits. Never
    // rewrite the key or treat a denial or a mismatch as a visibility delay.
    let mut saved = fetch(entry);
    for ms in [10, 20, 40, 80, 150, 200, 250, 250, 250, 250, 250, 250] {
        if !matches!(&saved, Err(e) if e.kind() == io::ErrorKind::NotFound) {
            break;
        }
        wait(Duration::from_millis(ms));
        saved = fetch(entry);
    }
    if saved?.as_slice() != expected {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyring::{mock::MockCredential, Error};

    fn mock(entry: &Entry) -> &MockCredential {
        entry.get_credential().downcast_ref().unwrap()
    }

    #[test]
    fn newly_saved_key_appears_after_transient_misses() {
        let entry = Entry::new_with_credential(Box::<MockCredential>::default());
        let mut key = [7; 32];
        crate::profile::vault::store_secret(&entry, &mut key).unwrap();
        mock(&entry).set_error(Error::NoEntry);
        let mut elapsed = Duration::ZERO;
        let mut waits = Vec::new();
        verify(&entry, &key, |delay| {
            waits.push(delay);
            elapsed += delay;
            if elapsed < Duration::from_millis(197) {
                mock(&entry).set_error(Error::NoEntry);
            }
        })
        .unwrap();
        assert!(waits.len() > 1 && waits[1] > waits[0]);
        assert!(elapsed <= Duration::from_secs(2));
        verify(&entry, &key, |_| panic!("no delay on immediate success")).unwrap();
    }

    #[test]
    fn persistent_miss_has_a_finite_budget_and_never_replaces_the_key() {
        let entry = Entry::new_with_credential(Box::<MockCredential>::default());
        let mut elapsed = Duration::ZERO;
        let result = verify(&entry, &[7; 32], |delay| {
            assert!(!delay.is_zero());
            elapsed += delay;
            assert!(elapsed <= Duration::from_secs(2));
        });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(elapsed >= Duration::from_millis(197));
        assert!(matches!(entry.get_secret(), Err(Error::NoEntry)));
    }

    #[test]
    fn denial_malformed_key_and_mismatch_are_terminal() {
        let entry = Entry::new_with_credential(Box::<MockCredential>::default());
        let check = || {
            verify(&entry, &[7; 32], |_| panic!("only retry missing entries"))
                .unwrap_err()
                .kind()
        };
        mock(&entry).set_error(Error::PlatformFailure(Box::new(io::Error::other("denied"))));
        assert_eq!(check(), io::ErrorKind::PermissionDenied);
        entry.set_secret(&[7; 31]).unwrap();
        assert_eq!(check(), io::ErrorKind::InvalidData);
        entry.set_secret(&[8; 32]).unwrap();
        assert_eq!(check(), io::ErrorKind::InvalidData);
        assert!(entry.get_secret().unwrap() == [8; 32]);
    }
}
