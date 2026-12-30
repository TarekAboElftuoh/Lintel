//! Random secrets, and how they are written for people and URLs.

use lintel_proto::Secret;
use ring::rand::{SecureRandom, SystemRandom};
use zeroize::Zeroizing;

use crate::PortalError;

pub(crate) fn random_secret() -> Result<Secret<32>, PortalError> {
    Secret::try_init(|bytes| {
        SystemRandom::new()
            .fill(bytes)
            .map_err(|_| PortalError::Random)
    })
}

pub(crate) fn hex(bytes: &[u8]) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(bytes.len() * 2));
    for byte in bytes {
        for nibble in [byte >> 4, byte & 0x0f] {
            out.push(char::from_digit(u32::from(nibble), 16).unwrap_or('0'));
        }
    }
    out
}

pub(super) fn unhex(text: &[u8]) -> Option<Secret<32>> {
    if text.len() != 64 {
        return None;
    }
    Secret::try_init(|out| {
        for (slot, pair) in out.iter_mut().zip(text.as_chunks::<2>().0) {
            let high = char::from(pair[0]).to_digit(16).ok_or(())?;
            let low = char::from(pair[1]).to_digit(16).ok_or(())?;
            *slot = u8::try_from(high << 4 | low).map_err(|_| ())?;
        }
        Ok::<(), ()>(())
    })
    .ok()
}

/// Six random digits. 2^64 is no multiple of a million, which no one can notice.
pub(crate) fn random_code() -> Result<Secret<6>, PortalError> {
    let seed = random_secret()?;
    let mut number = u64::from_le_bytes(*seed.expose().first_chunk().ok_or(PortalError::Random)?);
    Secret::try_init(|digits| {
        for digit in digits {
            *digit = b'0' + (number % 10) as u8;
            number /= 10;
        }
        Ok(())
    })
}
