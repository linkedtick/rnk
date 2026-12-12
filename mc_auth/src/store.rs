//! Encrypted-at-rest account persistence.
//!
//! The whole account document is sealed with AES-256-GCM using a random
//! per-install key kept in app-private storage next to the file. Tokens are
//! never written in plaintext and never logged.

use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::flow::{McToken, Profile, TokenSet, XblToken};
use crate::CHAIN_MAX_AGE_MS;

const AAD: &[u8] = b"bedrock-accounts-v1";
const KEY_FILE: &str = "auth.key";
const DATA_FILE: &str = "accounts.aes";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub remark: String,
    pub device_type: String,
    pub created_ms: u64,
    pub last_used_ms: u64,
    #[serde(default)]
    pub profile: Option<Profile>,
    #[serde(default)]
    pub owns: Vec<String>,

    // --- secrets (sealed with the rest of the document) ---
    #[serde(default)]
    pub ms: Option<TokenSet>,
    #[serde(default)]
    pub ms_expires_ms: u64,
    #[serde(default)]
    pub xbl: Option<XblToken>,
    #[serde(default)]
    pub mc: Option<McToken>,
    #[serde(default)]
    pub mc_expires_ms: u64,
    /// P-384 client private key (PKCS#8 DER) for the Bedrock session chain.
    #[serde(default)]
    pub client_key: Option<Vec<u8>>,
    #[serde(default)]
    pub chain: Option<Vec<String>>,
    #[serde(default)]
    pub chain_expires_ms: u64,
}

/// Everything the UI shows about one account (no secrets).
#[derive(Debug, Clone)]
pub struct AccountSummary {
    pub id: String,
    pub remark: String,
    pub gamertag: Option<String>,
    pub uuid: Option<String>,
    pub owns: Vec<String>,
    pub selected: bool,
    pub last_used_ms: u64,
    pub session_ready: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Document {
    version: u32,
    pub accounts: Vec<Account>,
    pub current: Option<String>,
}

pub struct TokenBlob {
    key: [u8; 32],
    path: PathBuf,
}

impl TokenBlob {
    /// Loads (or creates) the per-install encryption key and unseals the
    /// account document.
    pub fn open(dir: &Path) -> Result<(Self, Document), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("account dir: {e}"))?;
        let key_path = dir.join(KEY_FILE);
        let key = if key_path.exists() {
            let bytes = std::fs::read(&key_path).map_err(|e| format!("key read: {e}"))?;
            if bytes.len() != 32 {
                return Err("auth.key is corrupt (expected32 bytes)".into());
            }
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            key
        } else {
            let mut key = [0u8; 32];
            rand::thread_rng().fill_bytes(&mut key);
            std::fs::write(&key_path, key).map_err(|e| format!("key write: {e}"))?;
            key
        };
        let blob = TokenBlob { key, path: dir.join(DATA_FILE) };
        let doc = if blob.path.exists() {
            blob.unseal()?
        } else {
            Document { version: 1, accounts: Vec::new(), current: None }
        };
        Ok((blob, doc))
    }

    pub fn seal_and_save(&self, doc: &Document) -> Result<(), String> {
        let plaintext =
            serde_json::to_vec(doc).map_err(|e| format!("account serialize: {e}"))?;
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&self.key));
        let mut nonce = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce);
        let ct = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload { msg: &plaintext, aad: AAD },
            )
            .map_err(|e| format!("account encrypt: {e}"))?;
        let mut out = Vec::with_capacity(12 + ct.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        // Atomic-ish write: temp file then rename.
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, &out).map_err(|e| format!("account write: {e}"))?;
        std::fs::rename(&tmp, &self.path).map_err(|e| format!("account rename: {e}"))
    }

    fn unseal(&self) -> Result<Document, String> {
        let raw = std::fs::read(&self.path).map_err(|e| format!("account read: {e}"))?;
        if raw.len() < 13 {
            return Err("accounts file too short".into());
        }
        let (nonce, ct) = raw.split_at(12);
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&self.key));
        let plaintext = cipher
            .decrypt(Nonce::from_slice(nonce), Payload { msg: ct, aad: AAD })
            .map_err(|_| "account store failed to decrypt (wrong key or corrupted file)".to_string())?;
        serde_json::from_slice(&plaintext).map_err(|e| format!("account parse: {e}"))
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl Account {
    pub fn summary(&self, current: &Option<String>) -> AccountSummary {
        AccountSummary {
            id: self.id.clone(),
            remark: self.remark.clone(),
            gamertag: self.profile.as_ref().map(|p| p.name.clone()),
            uuid: self.profile.as_ref().map(|p| p.id.clone()),
            owns: self.owns.clone(),
            selected: current.as_deref() == Some(self.id.as_str()),
            last_used_ms: self.last_used_ms,
            session_ready: self
                .chain_expires_ms
                .saturating_sub(now_ms())
                > CHAIN_MAX_AGE_MS / 4,
        }
    }

    /// True when the Microsoft access token can still be used (5 min skew).
    pub fn ms_fresh(&self) -> bool {
        self.ms.is_some() && self.ms_expires_ms > now_ms() + 300_000
    }

    pub fn mc_fresh(&self) -> bool {
        self.mc.is_some() && self.mc_expires_ms > now_ms() + 300_000
    }

    pub fn chain_fresh(&self) -> bool {
        self.chain.is_some() && self.chain_expires_ms > now_ms() + 60_000
    }
}
