//! Why an update stops, whatever part of the updater noticed.

use lintel_update::Refused;

use super::net::NetFault;

/// Everything that can stop an update. None of it changes the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Refused(Refused),
    Offline,
    /// Nothing is published that this version could read.
    Missing,
    /// The manifest or its signature is not beside the file.
    Beside,
    Disk,
    /// The new version did not start; this is the previous one.
    RolledBack,
}

impl From<Refused> for Fault {
    fn from(why: Refused) -> Self {
        Self::Refused(why)
    }
}

impl From<NetFault> for Fault {
    fn from(why: NetFault) -> Self {
        match why {
            NetFault::Missing => Self::Missing,
            NetFault::Offline => Self::Offline,
            // Longer than it may be.
            NetFault::Stopped => Self::Refused(Refused::Damaged),
        }
    }
}
