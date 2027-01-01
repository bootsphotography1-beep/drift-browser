use super::{Error, Result};
use zeroize::Zeroizing;

/// Only borrowed by the native caller during a privileged operation.
/// There is deliberately no stored security-code field.
#[derive(Clone, Copy)]
pub enum Entry<'a> {
    Login {
        username: &'a str,
        password: &'a str,
    },
    Card {
        name: &'a str,
        number: &'a str,
        month: u8,
        year: u16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brand {
    Visa,
    Mastercard,
    Amex,
    Discover,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Mask {
    pub brand: Brand,
    pub last_four: [u8; 4],
}

impl Mask {
    pub(super) fn of(number: &str) -> Self {
        let brand = if number.starts_with('4') {
            Brand::Visa
        } else if number.starts_with("34") || number.starts_with("37") {
            Brand::Amex
        } else if ("51"..="55").contains(&&number[..2]) || ("2221"..="2720").contains(&&number[..4])
        {
            Brand::Mastercard
        } else if number.starts_with("6011")
            || number.starts_with("65")
            || ("644"..="649").contains(&&number[..3])
        {
            Brand::Discover
        } else {
            Brand::Other
        };
        let mut last_four = [0; 4];
        last_four.copy_from_slice(&number.as_bytes()[number.len() - 4..]);
        Self { brand, last_four }
    }
}

pub(super) fn valid_name(name: &str) -> bool {
    use icu_properties::{props::DefaultIgnorableCodePoint, CodePointSetData};
    let invisible = CodePointSetData::new::<DefaultIgnorableCodePoint>();
    name.len() <= 1024
        && !name.trim().is_empty()
        && !name.chars().any(|c| {
            c.is_control() || invisible.contains(c) || matches!(c, '\u{2028}' | '\u{2029}')
        })
}

pub(super) fn valid_password(password: &str) -> bool {
    !password.is_empty() && password.len() <= 8192 && !password.contains('\0')
}

fn valid_pan(number: &str) -> bool {
    if !(12..=19).contains(&number.len())
        || !number.bytes().all(|c| c.is_ascii_digit())
        || number.bytes().all(|c| c == b'0')
    {
        return false;
    }
    let sum: u16 = number
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| {
            let d = u16::from(b - b'0');
            if i % 2 == 0 {
                d
            } else if d > 4 {
                2 * d - 9
            } else {
                2 * d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

impl Entry<'_> {
    pub(super) fn validate(&self) -> Result<()> {
        let valid = match *self {
            Self::Login { username, password } => {
                valid_name(username) && valid_password(password) && username != password
            }
            Self::Card {
                name,
                number,
                month,
                year,
            } => {
                valid_name(name)
                    && valid_pan(number)
                    && name != number
                    && (1..=12).contains(&month)
                    && (2000..=9999).contains(&year)
            }
        };
        valid.then_some(()).ok_or(Error::Invalid)
    }

    // v1 stores a two-byte name length, name, optional expiry, then the
    // password or PAN. Reserve the tag too, to avoid reallocating plaintext.
    pub(super) fn encode(&self) -> Result<Zeroizing<Vec<u8>>> {
        self.validate()?;
        let (name, secret) = match *self {
            Self::Login { username, password } => (username, password),
            Self::Card { name, number, .. } => (name, number),
        };
        let mut bytes = Zeroizing::new(Vec::with_capacity(name.len() + secret.len() + 5 + 16));
        bytes.extend_from_slice(&(name.len() as u16).to_le_bytes());
        bytes.extend_from_slice(name.as_bytes());
        if let Self::Card { month, year, .. } = *self {
            bytes.push(month);
            bytes.extend_from_slice(&year.to_le_bytes());
        }
        bytes.extend_from_slice(secret.as_bytes());
        Ok(bytes)
    }

    pub(super) fn decode(bytes: &[u8], card: bool) -> Result<Entry<'_>> {
        let [lo, hi, rest @ ..] = bytes else {
            return Err(Error::Corrupt);
        };
        let (name, value) = rest
            .split_at_checked(u16::from_le_bytes([*lo, *hi]) as usize)
            .ok_or(Error::Corrupt)?;
        let text = |s| std::str::from_utf8(s).map_err(|_| Error::Corrupt);
        let entry = if card {
            let [month, lo, hi, number @ ..] = value else {
                return Err(Error::Corrupt);
            };
            Entry::Card {
                name: text(name)?,
                number: text(number)?,
                month: *month,
                year: u16::from_le_bytes([*lo, *hi]),
            }
        } else {
            Entry::Login {
                username: text(name)?,
                password: text(value)?,
            }
        };
        entry.validate().map_err(|_| Error::Corrupt)?;
        Ok(entry)
    }
}
