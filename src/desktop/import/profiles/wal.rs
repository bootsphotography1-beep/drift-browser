//! Read-only reconstruction of a foreign browser's committed snapshot.
//! SQLite's deserialize API accepts a single rollback-mode image, without
//! sidecars. Follow sqlite.org/fileformat2.html sections 4.1 through 4.3.
//! This never modifies the source database or creates temporary files.
use super::{Result, MAX_SQLITE_BYTES};

fn be(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

pub(super) fn snapshot(image: &mut Vec<u8>, wal: &[u8]) -> Result<()> {
    if image.len() < 100 || !image.starts_with(b"SQLite format 3\0") {
        return Err("Invalid database header".into());
    }
    if !wal.is_empty() {
        apply(image, wal)?;
    }
    // sqlite3_deserialize requires read/write versions 1 (rollback mode).
    image[18..20].fill(1);
    Ok(())
}

fn apply(image: &mut Vec<u8>, wal: &[u8]) -> Result<()> {
    if wal.len() < 32 || be(&wal[4..]) != 3007000 {
        return Err("Invalid WAL header".into());
    }
    let word = match be(wal) {
        0x377f0682 => u32::from_le_bytes,
        0x377f0683 => u32::from_be_bytes,
        _ => return Err("Unknown WAL format".into()),
    };
    let size = be(&wal[8..]) as usize;
    let encoded = u16::from_be_bytes([image[16], image[17]]);
    let expected = if encoded == 1 {
        65536
    } else {
        encoded as usize
    };
    if size != expected || !(512..=65536).contains(&size) || !size.is_power_of_two() {
        return Err("Invalid WAL page size".into());
    }
    // SQLite's rolling checksum stops at a torn frame or a previous WAL cycle.
    let (mut a, mut b) = (0u32, 0u32);
    let mut checksum = |data: &[u8]| {
        for pair in data.as_chunks::<8>().0 {
            a = a
                .wrapping_add(word(pair[..4].try_into().unwrap()))
                .wrapping_add(b);
            b = b
                .wrapping_add(word(pair[4..].try_into().unwrap()))
                .wrapping_add(a);
        }
        (a, b)
    };
    if checksum(&wal[..24]) != (be(&wal[24..]), be(&wal[28..])) {
        return Err("Invalid WAL checksum".into());
    }
    let frames = wal[32..].chunks_exact(24 + size);
    let mut committed = None;
    for (index, frame) in frames.clone().enumerate() {
        if frame[8..16] != wal[16..24] || be(frame) == 0 {
            break;
        }
        checksum(&frame[..8]);
        if checksum(&frame[24..]) != (be(&frame[16..]), be(&frame[20..])) {
            break;
        }
        let pages = be(&frame[4..]) as usize;
        if pages != 0 {
            committed = Some((index + 1, pages));
        }
    }
    if let Some((count, pages)) = committed {
        if pages > MAX_SQLITE_BYTES as usize / size {
            return Err("Committed database too large".into());
        }
        image.resize(pages * size, 0);
        for frame in frames.take(count) {
            let page = be(frame) as usize;
            if page <= pages {
                image[(page - 1) * size..page * size].copy_from_slice(&frame[24..]);
            }
        }
    }
    Ok(())
}
