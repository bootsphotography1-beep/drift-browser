//! The optional local factor is combined with the random device key. Neither
//! factor on its own can open the re-encrypted records. Backups have their own
//! salt, purpose and independent key, and never contain the device key.
use super::{
    crypto::{random, Key},
    Error, Result,
};
use argon2::{Algorithm, Argon2, Block, Params, Version};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub(super) const LOCAL: &[u8; 8] = b"FLOEPWD\x01";
pub(super) const PORTABLE: &[u8; 8] = b"FLOEBAK\x01";
pub(super) const HEADER: usize = 8 + 3 * 4 + 16;
const COSTS: [[u32; 3]; 3] = [[65536, 3, 4], [32768, 3, 4], [19456, 2, 1]];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PromptFor {
    Unlock,
    Set,
    Backup,
    Restore,
}
pub(super) type PromptFn = Box<dyn Fn(PromptFor) -> Result<Zeroizing<String>> + Send>;

fn cost(header: &[u8]) -> Result<[u32; 3]> {
    let cost = header.get(8..20).ok_or(Error::Corrupt)?;
    COSTS
        .into_iter()
        .find(|c| {
            c.iter()
                .flat_map(|v| v.to_le_bytes())
                .eq(cost.iter().copied())
        })
        .ok_or(Error::Corrupt)
}

pub(super) fn split<'a>(bytes: &'a [u8], magic: &[u8; 8]) -> Result<(&'a [u8], &'a [u8])> {
    if !bytes.starts_with(magic) {
        return Err(Error::Corrupt);
    }
    let (header, rest) = bytes.split_at_checked(HEADER).ok_or(Error::Corrupt)?;
    cost(header)?;
    Ok((header, rest))
}

pub(super) fn local(bytes: &[u8]) -> Result<(&[u8], &[u8])> {
    if bytes.starts_with(LOCAL) {
        split(bytes, LOCAL)
    } else {
        Ok((&[], bytes))
    }
}

pub(super) fn derive(header: &[u8], phrase: &str, device: Option<&Key>) -> Result<Key> {
    let [m, t, p] = cost(header)?;
    let params = Params::new(m, t, p, Some(32)).map_err(|_| Error::Corrupt)?;
    let mut output = Key::default();
    let mut blocks = Zeroizing::new(Vec::new());
    blocks
        .try_reserve_exact(params.block_count())
        .map_err(|_| Error::Unavailable)?;
    blocks.resize(params.block_count(), Block::default());
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(
            phrase.as_bytes(),
            &header[20..],
            &mut **output,
            &mut *blocks,
        )
        .map_err(|_| Error::Unavailable)?;
    drop(blocks);
    // Bind all header bytes, including purpose and KDF parameters. There is
    // no OS-only alternative wrap after setting a passphrase.
    let mut key = Key::default();
    hkdf::Hkdf::<sha2::Sha256>::new(device.map(|d| &d[..]), &output[..])
        .expand(header, &mut **key)
        .map_err(|_| Error::Unavailable)?;
    Ok(key)
}

pub(super) fn fresh(phrase: &str, device: Option<&Key>) -> Result<(Vec<u8>, Key)> {
    if phrase.trim().chars().count() < 12 || phrase.len() > 4096 {
        return Err(Error::Invalid);
    }
    let magic = if device.is_some() { LOCAL } else { PORTABLE };
    let salt = random::<16>()?;
    for c in COSTS {
        let mut header = magic.to_vec();
        header.extend(c.into_iter().flat_map(u32::to_le_bytes));
        header.extend(salt);
        let start = Instant::now();
        let key = derive(&header, phrase, device)?;
        if start.elapsed() <= Duration::from_millis(1500) || c == COSTS[2] {
            return Ok((header, key));
        }
    }
    Err(Error::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_and_header_bounds() {
        let start = Instant::now();
        let (header, _) = fresh("fixture phrase for timing", None).unwrap();
        println!(
            "Argon2id [KiB, t, p] {:?} selected in {:?} with workspace wipe",
            cost(&header).unwrap(),
            start.elapsed()
        );
        for n in 0..HEADER {
            assert!(split(&header[..n], PORTABLE).is_err());
        }
        for i in 8..20 {
            let mut bad = header.clone();
            bad[i] ^= 128;
            assert!(split(&bad, PORTABLE).is_err());
        }
        assert!(split(&header, LOCAL).is_err());
    }
}
