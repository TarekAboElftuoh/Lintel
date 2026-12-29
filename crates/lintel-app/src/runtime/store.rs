//! DPAPI-protected identity and paired-peer store. Zero plaintext keys on disk.

use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

use lintel_crypto::StaticKeypair;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::runtime::dpapi::{protect, unprotect};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredPeer {
    pub static_key: [u8; 32],
    pub name: String,
    /// Named here by the user: what the device calls itself never replaces it.
    /// Vaults from before this field may hold such a name, so they count as it.
    #[serde(default = "yes")]
    pub custom: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceivePrefs {
    pub trusted: bool,
    pub background: bool,
    pub clipboard: bool,
    pub skip: bool,
}

impl Default for ReceivePrefs {
    fn default() -> Self {
        Self {
            trusted: true,
            background: true,
            clipboard: false,
            skip: true,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct VaultBlob {
    private_key: [u8; 32],
    public_key: [u8; 32],
    peers: Vec<StoredPeer>,
    #[serde(default)]
    prefs: ReceivePrefs,
}

impl Drop for VaultBlob {
    fn drop(&mut self) {
        self.private_key.zeroize();
    }
}

pub struct IdentityStore {
    path: PathBuf,
    keypair: StaticKeypair,
    peers: Vec<StoredPeer>,
    prefs: ReceivePrefs,
}

impl IdentityStore {
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("Lintel").join("vault.dpapi")
    }

    /// Creates a new identity only when no vault file exists. A vault that
    /// cannot be read, unwrapped or parsed is an error and stays untouched.
    pub fn load_or_create(path: PathBuf) -> io::Result<Self> {
        match fs::read(&path) {
            Ok(protected) => return Self::load(path, &protected),
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            Err(_) => {}
        }
        let keypair = StaticKeypair::generate().map_err(|e| io::Error::other(e.to_string()))?;
        let store = Self {
            path,
            keypair,
            peers: Vec::new(),
            prefs: ReceivePrefs::default(),
        };
        store.save()?;
        Ok(store)
    }

    fn load(path: PathBuf, protected: &[u8]) -> io::Result<Self> {
        let plain = unprotect(protected)?;
        let mut vault: VaultBlob = serde_json::from_slice(&plain)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let keypair = StaticKeypair::from_parts(&mut vault.private_key, vault.public_key);
        Ok(Self {
            path,
            keypair,
            peers: std::mem::take(&mut vault.peers),
            prefs: vault.prefs.clone(),
        })
    }

    pub fn save(&self) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let vault = VaultBlob {
            private_key: *self.keypair.private().expose(),
            public_key: *self.keypair.public(),
            peers: self.peers.clone(),
            prefs: self.prefs.clone(),
        };
        let plain = Zeroizing::new(
            serde_json::to_vec(&vault).map_err(|e| io::Error::other(e.to_string()))?,
        );
        let protected = protect(&plain)?;
        let tmp = self.path.with_extension("dpapi.tmp");
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&protected)?;
        file.sync_all()?;
        drop(file);
        // `rename` replaces the old vault, so there is never a moment without one.
        fs::rename(&tmp, &self.path)
    }

    /// Another file of this app, in the vault's folder.
    pub(crate) fn beside(&self, name: &str) -> PathBuf {
        self.path.with_file_name(name)
    }

    pub fn keypair(&self) -> &StaticKeypair {
        &self.keypair
    }

    pub fn peers(&self) -> &[StoredPeer] {
        &self.peers
    }

    pub fn prefs(&self) -> &ReceivePrefs {
        &self.prefs
    }

    pub fn set_prefs(&mut self, prefs: ReceivePrefs) -> io::Result<()> {
        self.prefs = prefs;
        self.save()
    }

    /// Pairs a device, or takes the name it now gives itself.
    pub fn upsert_peer(&mut self, static_key: [u8; 32], name: String) -> io::Result<()> {
        match self.peers.iter_mut().find(|p| p.static_key == static_key) {
            Some(known) if known.custom || known.name == name => return Ok(()),
            Some(known) => known.name = name,
            None => self.peers.push(StoredPeer { static_key, name, custom: false }),
        }
        self.save()
    }

    /// The user's own name for a paired device.
    pub fn rename_peer(&mut self, static_key: &[u8; 32], name: String) -> io::Result<()> {
        let Some(peer) = self.peers.iter_mut().find(|p| p.static_key == *static_key) else { return Ok(()) };
        (peer.name, peer.custom) = (name, true);
        self.save()
    }

    pub fn peer_name(&self, static_key: &[u8; 32]) -> Option<&str> {
        self.peers.iter().find(|p| p.static_key == *static_key).map(|p| p.name.as_str())
    }

    pub fn remove_peer(&mut self, static_key: &[u8; 32]) -> io::Result<()> {
        self.peers.retain(|p| p.static_key != *static_key);
        self.save()
    }
}
