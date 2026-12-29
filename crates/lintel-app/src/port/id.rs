//! Stable device identity carried by every routing command. Never a list index.

/// A device card's identity, round-tripped through Slint as a tagged string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceId {
    /// Static public key of a paired peer.
    Paired([u8; 32]),
    /// Ephemeral discovery id of a nearby, unpaired device.
    Nearby([u8; 16]),
    Adb(String),
}

impl DeviceId {
    pub fn encode(&self) -> String {
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        match self {
            Self::Paired(key) => format!("p:{}", hex(key)),
            Self::Nearby(id) => format!("n:{}", hex(id)),
            Self::Adb(serial) => format!("a:{serial}"),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (tag, rest) = text.split_once(':')?;
        match tag {
            "p" => unhex(rest).map(Self::Paired),
            "n" => unhex(rest).map(Self::Nearby),
            "a" => Some(Self::Adb(rest.to_string())),
            _ => None,
        }
    }

    /// The peer key, only when `text` names a paired device.
    pub fn paired_key(text: &str) -> Option<[u8; 32]> {
        match Self::parse(text)? {
            Self::Paired(key) => Some(key),
            _ => None,
        }
    }
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != N * 2 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}
