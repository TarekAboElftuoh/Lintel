//! What the PC offers right now. The user may change it while a browser looks.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use super::{Offer, regular_file};
use crate::PortalError;
use crate::auth::{hex, random_secret};

pub(crate) struct Offers(Mutex<(u64, Arc<Vec<Offer>>)>);

fn offer(path: PathBuf) -> Result<Offer, PortalError> {
    let size = regular_file(&path).ok_or(PortalError::BadOffer)?;
    let name = path.file_name().and_then(|n| n.to_str());
    let name = name.ok_or(PortalError::BadOffer)?.to_owned();
    let id = hex(random_secret()?.expose())[..32].to_owned();
    Ok(Offer { id, name, size, path })
}

impl Offers {
    pub(crate) fn new(paths: Vec<PathBuf>) -> Result<Self, PortalError> {
        let offers = paths.into_iter().map(offer).collect::<Result<_, _>>()?;
        Ok(Self(Mutex::new((1, Arc::new(offers)))))
    }

    pub(crate) fn now(&self) -> Arc<Vec<Offer>> {
        Arc::clone(&self.0.lock().unwrap_or_else(PoisonError::into_inner).1)
    }

    /// Goes up with every change.
    pub(crate) fn turn(&self) -> u64 {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).0
    }

    /// Offers `paths` instead. A file that stays keeps its address, so that a
    /// browser can still take it; one that is gone by now is left out.
    pub(crate) fn replace(&self, paths: Vec<PathBuf>) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if state.1.iter().map(|o| &o.path).eq(paths.iter()) {
            return;
        }
        let next = paths.into_iter().filter_map(|path| {
            let mut offer = offer(path).ok()?;
            if let Some(old) = state.1.iter().find(|o| o.path == offer.path) {
                offer.id.clone_from(&old.id);
            }
            Some(offer)
        });
        let next = Arc::new(next.collect());
        *state = (state.0 + 1, next);
    }
}
