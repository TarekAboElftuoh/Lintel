//! Channels and the ten states.

/// Protocol order; also the bundle order of the fibres.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Channel {
    #[default]
    Wifi,
    Usb,
    Direct,
    Bluetooth,
}

impl Channel {
    pub const ALL: [Self; 4] = [Self::Wifi, Self::Usb, Self::Direct, Self::Bluetooth];

    pub fn key(self) -> &'static str {
        match self {
            Self::Wifi => "route.wifi",
            Self::Usb => "route.usb",
            Self::Direct => "route.direct",
            Self::Bluetooth => "route.bluetooth",
        }
    }
}

/// The ten states of blueprint 1.4.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Held,
    Pairing,
    Waiting,
    Active,
    Degraded,
    Stalled,
    Verifying,
    Done,
    Failed,
}

impl State {
    pub const ALL: [Self; 10] = [
        Self::Idle,
        Self::Held,
        Self::Pairing,
        Self::Waiting,
        Self::Active,
        Self::Degraded,
        Self::Stalled,
        Self::Verifying,
        Self::Done,
        Self::Failed,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Held => "held",
            Self::Pairing => "pairing",
            Self::Waiting => "waiting",
            Self::Active => "active",
            Self::Degraded => "degraded",
            Self::Stalled => "stalled",
            Self::Verifying => "verifying",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }

    pub(super) fn transferring(self) -> bool {
        matches!(self, Self::Active | Self::Degraded | Self::Stalled)
    }
}
