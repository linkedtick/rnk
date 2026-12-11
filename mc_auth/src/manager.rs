//! GUI-facing account manager: login worker, token refresh, session
//! material, switching and sign-out. All network work is synchronous and
//! meant to run on worker threads (the UI never blocks on it).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use p384::ecdsa::SigningKey;
use p384::pkcs8::{DecodePrivateKey, EncodePrivateKey};

use crate::flow::{
    build_chain_head, chain_request, device_code, entitlements, minecraft_login,
    minecraft_profile, poll_token, refresh_tokens, xbox_user_token, xsts_authorize, PollOutcome,
    CLIENT_ANDROID, RP_MC_SERVICES, RP_MULTIPLAYER,
};
use crate::store::{now_ms, Account, AccountSummary, Document, TokenBlob};
use crate::{CHAIN_MAX_AGE_MS, CLIENT_VERSION};

#[derive(Debug, Clone)]
pub enum LoginUpdate {
    /// Show the code and the URL to the user.
    AwaitingUser { user_code: String, url: String },
    /// Still polling Microsoft's token endpoint.
    Polling(String),
    /// Signed in and stored; the account id is the Minecraft profile UUID.
    Success { account_id: String },
    Failed { message: String },
}

pub struct LoginHandle {
    rx: Receiver<LoginUpdate>,
    cancel: Arc<AtomicBool>,
}

impl LoginHandle {
    pub fn poll(&mut self) -> Option<LoginUpdate> {
        self.rx.try_recv().ok()
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// A ready-to-use Bedrock identity: the self-signed head plus the
/// Mojang-signed chain, bound to this account's P-384 client key.
pub struct SessionMaterial {
    pub head: String,
    pub chain: Vec<String>,
    pub gamertag: String,
    pub uuid: String,
}

pub struct AuthManager {
    blob: TokenBlob,
    doc: Mutex<Document>,
}

impl AuthManager {
    pub fn open(dir: &Path) -> Result<Arc<Self>, String> {
        let (blob, doc) = TokenBlob::open(dir)?;
        Ok(Arc::new(AuthManager { blob, doc: Mutex::new(doc) }))
    }

    fn save(&self) -> Result<(), String> {
        let doc = self.doc.lock().map_err(|_| "account store poisoned".to_string())?;
        self.blob.seal_and_save(&doc)
    }

    pub fn summaries(&self) -> Vec<AccountSummary> {
        let doc = match self.doc.lock() {
            Ok(d) => d,
            Err(_) => return Vec::new(),
        };
        let mut list: Vec<AccountSummary> =
            doc.accounts.iter().map(|a| a.summary(&doc.current)).collect();
        list.sort_by(|a, b| b.last_used_ms.cmp(&a.last_used_ms));
        list
    }

    pub fn current(&self) -> Option<AccountSummary> {
        self.summaries().into_iter().find(|a| a.selected)
    }

    pub fn select(&self, id: &str) -> Result<(), String> {
        {
            let mut doc = self.doc.lock().map_err(|_| "account store poisoned".to_string())?;
            if !doc.accounts.iter().any(|a| a.id == id) {
                return Err("unknown account".into());
            }
            doc.current = Some(id.to_string());
            if let Some(acc) = doc.accounts.iter_mut().find(|a| a.id == id) {
                acc.last_used_ms = now_ms();
            }
        }
        self.save()
    }

    pub fn deselect(&self) -> Result<(), String> {
        {
            let mut doc = self.doc.lock().map_err(|_| "account store poisoned".to_string())?;
            doc.current = None;
        }
        self.save()
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        {
            let mut doc = self.doc.lock().map_err(|_| "account store poisoned".to_string())?;
            doc.accounts.retain(|a| a.id != id);
            if doc.current.as_deref() == Some(id) {
                doc.current = None;
            }
        }
        self.save()
    }

    pub fn rename(&self, id: &str, remark: &str) -> Result<(), String> {
        let trimmed = remark.trim();
        if trimmed.is_empty() {
            return Err("name cannot be empty".into());
        }
        {
            let mut doc = self.doc.lock().map_err(|_| "account store poisoned".to_string())?;
            let acc = doc
                .accounts
                .iter_mut()
                .find(|a| a.id == id)
                .ok_or_else(|| "unknown account".to_string())?;
            acc.remark = trimmed.to_string();
        }
        self.save()
    }

    // -----------------------------------------------------------------
    // Login (device code → Xbox → XSTS → Minecraft → session chain)
    // -----------------------------------------------------------------

    pub fn begin_login(self: &Arc<Self>) -> LoginHandle {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_thread = Arc::clone(&cancel);
        let mgr = Arc::clone(self);
        thread::Builder::new()
            .name("mc-auth-login".into())
            .spawn(move || mgr.run_login(tx, cancel_thread))
            .expect("spawn login thread");
        LoginHandle { rx, cancel }
    }

    fn run_login(&self, tx: mpsc::Sender<LoginUpdate>, cancel: Arc<AtomicBool>) {
        let fail = |msg: String| {
            let _ = tx.send(LoginUpdate::Failed { message: msg });
        };
        let cfg = CLIENT_ANDROID;

        let dc = match device_code(&cfg) {
            Ok(dc) => dc,
            Err(e) => return fail(e.message),
        };
        let _ = tx.send(LoginUpdate::AwaitingUser {
            user_code: dc.user_code.clone(),
            url: dc.verification_uri.clone(),
        });

        let deadline = Instant::now() + Duration::from_secs(dc.expires_in.max(300));
        let mut interval = Duration::from_secs(dc.interval.max(3));
        let tokens = loop {
            if cancel.load(Ordering::Relaxed) {
                return fail("sign-in cancelled".into());
            }
            if Instant::now() >= deadline {
                return fail("the sign-in code expired before it was approved".into());
            }
            thread::sleep(interval);
            match poll_token(&cfg, &dc.device_code, &cancel) {
                Ok(PollOutcome::Token(t)) => break t,
                Ok(PollOutcome::Pending) => {
                    let _ = tx.send(LoginUpdate::Polling("waiting for approval…".into()));
                }
                Ok(PollOutcome::SlowDown) => {
                    interval += Duration::from_secs(5);
                    let _ = tx.send(LoginUpdate::Polling("waiting for approval…".into()));
                }
                Err(e) => return fail(e.message),
            }
        };

        // Xbox Live → XSTS → Minecraft services → profile.
        let xbl = match xbox_user_token(&tokens.access_token) {
            Ok(x) => x,
            Err(e) => return fail(e.message),
        };
        let xsts_mc = match xsts_authorize(&xbl.token, RP_MC_SERVICES) {
            Ok(x) => x,
            Err(e) => return fail(e.message),
        };
        let mc = match minecraft_login(&xsts_mc) {
            Ok(m) => m,
            Err(e) => return fail(e.message),
        };
        let profile = match minecraft_profile(&mc.access_token) {
            Ok(p) => p,
            Err(e) => return fail(e.message),
        };
        let owns = match entitlements(&mc.access_token) {
            Ok(items) => items.into_iter().map(|e| e.name).collect(),
            Err(_) => Vec::new(), // non-fatal: ownership display is best-effort
        };

        // Best-effort Bedrock session chain (non-fatal: the account is
        // still usable and the chain can be requested again later).
        let mut client_key: Option<Vec<u8>> = None;
        let mut chain: Option<Vec<String>> = None;
        let mut chain_expires_ms = 0u64;
        match xsts_authorize(&xbl.token, RP_MULTIPLAYER) {
            Ok(xsts_mp) => {
                let key = SigningKey::random(&mut rand::thread_rng());
                match key.to_pkcs8_der() {
                    Ok(der) => {
                        let spki = match key_verifying_spki_b64(&key) {
                            Ok(s) => s,
                            Err(e) => return fail(e.message),
                        };
                        match chain_request(&xsts_mp, &spki, CLIENT_VERSION) {
                            Ok(c) => {
                                // Prove the head builds (self-signed ES384).
                                match build_chain_head(&c, &key) {
                                    Ok(_) => {
                                        client_key = Some(der.as_bytes().to_vec());
                                        chain = Some(c);
                                        chain_expires_ms = now_ms() + CHAIN_MAX_AGE_MS;
                                    }
                                    Err(e) => {
                                        let _ = tx.send(LoginUpdate::Polling(format!(
                                            "session head failed: {}",
                                            e.message
                                        )));
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = tx.send(LoginUpdate::Polling(format!(
                                    "session chain unavailable: {}",
                                    e.message
                                )));
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(LoginUpdate::Polling(format!("key error: {e}")));
                    }
                }
            }
            Err(e) => {
                let _ = tx.send(LoginUpdate::Polling(format!(
                    "session XSTS unavailable: {}",
                    e.message
                )));
            }
        }

        let account = Account {
            id: profile.id.clone(),
            remark: profile.name.clone(),
            device_type: "Android".into(),
            created_ms: now_ms(),
            last_used_ms: now_ms(),
            profile: Some(profile),
            owns,
            ms_expires_ms: now_ms() + tokens.expires_in.max(60) * 1000,
            ms: Some(tokens),
            xbl: Some(xbl),
            mc: Some(mc),
            mc_expires_ms: now_ms() + 86_400_000,
            client_key,
            chain,
            chain_expires_ms,
        };

        {
            let mut doc = match self.doc.lock() {
                Ok(d) => d,
                Err(_) => return fail("account store poisoned".into()),
            };
            let new_id = account.id.clone();
            doc.accounts.retain(|a| a.id != new_id);
            doc.accounts.push(account);
            doc.current = Some(new_id);
        }
        if let Err(e) = self.save() {
            return fail(e);
        }
        let id = self
            .doc
            .lock()
            .ok()
            .and_then(|d| d.current.clone())
            .unwrap_or_default();
        let _ = tx.send(LoginUpdate::Success { account_id: id });
    }

    // -----------------------------------------------------------------
    // Refresh + session material
    // -----------------------------------------------------------------

    /// Ensures the Microsoft and Minecraft tokens are fresh (refreshing
    /// from the refresh token when needed) and persists the result.
    pub fn ensure_fresh(&self, id: &str) -> Result<Account, String> {
        let mut account = {
            let doc = self.doc.lock().map_err(|_| "account store poisoned".to_string())?;
            doc.accounts
                .iter()
                .find(|a| a.id == id)
                .cloned()
                .ok_or_else(|| "unknown account".to_string())?
        };

        if !account.ms_fresh() {
            let refresh = account
                .ms
                .as_ref()
                .and_then(|t| t.refresh_token.as_deref())
                .ok_or_else(|| "no refresh token — sign in again".to_string())?;
            let set = refresh_tokens(&CLIENT_ANDROID, refresh)
                .map_err(|e| format!("Microsoft refresh failed: {}", e.message))?;
            account.ms_expires_ms = now_ms() + set.expires_in.max(60) * 1000;
            account.ms = Some(set);
            // The old XBL/XSTS chain is derived from the old access token.
            account.xbl = None;
            account.mc = None;
        }

        if account.xbl.is_none() {
            let access = account
                .ms
                .as_ref()
                .map(|t| t.access_token.clone())
                .ok_or_else(|| "no Microsoft token".to_string())?;
            let xbl = xbox_user_token(&access)
                .map_err(|e| format!("Xbox auth failed: {}", e.message))?;
            account.xbl = Some(xbl);
        }

        if !account.mc_fresh() {
            let xbl = account.xbl.clone().ok_or_else(|| "no Xbox token".to_string())?;
            let xsts = xsts_authorize(&xbl.token, RP_MC_SERVICES)
                .map_err(|e| format!("XSTS failed: {}", e.message))?;
            let mc = minecraft_login(&xsts)
                .map_err(|e| format!("Minecraft login failed: {}", e.message))?;
            account.mc_expires_ms = now_ms() + mc.expires_in.max(60) * 1000;
            account.mc = Some(mc);
        }

        self.commit(&account)?;
        Ok(account)
    }

    /// Real session material for joining: fresh tokens, a fresh Mojang
    /// chain for our stored P-384 key, and the self-signed head.
    pub fn session_material(&self, id: &str) -> Result<SessionMaterial, String> {
        let mut account = self.ensure_fresh(id)?;
        let gamertag = account
            .profile
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_else(|| account.remark.clone());
        let uuid = account
            .profile
            .as_ref()
            .map(|p| p.id.clone())
            .unwrap_or_default();

        if !account.chain_fresh() {
            let xbl = account.xbl.clone().ok_or_else(|| "no Xbox token".to_string())?;
            let xsts_mp = xsts_authorize(&xbl.token, RP_MULTIPLAYER)
                .map_err(|e| format!("session XSTS failed: {}", e.message))?;
            let key = match account.client_key.as_ref() {
                Some(der) => SigningKey::from_pkcs8_der(der)
                    .map_err(|e| format!("stored client key invalid: {e}"))?,
                None => SigningKey::random(&mut rand::thread_rng()),
            };
            let spki = key_verifying_spki_b64(&key).map_err(|e| e.to_string())?;
            let chain = chain_request(&xsts_mp, &spki, CLIENT_VERSION)
                .map_err(|e| format!("session chain failed: {}", e.message))?;
            // Validate the head builds before declaring the session ready.
            build_chain_head(&chain, &key).map_err(|e| format!("session head failed: {}", e.message))?;
            account.client_key = Some(
                key.to_pkcs8_der()
                    .map_err(|e| format!("key encode: {e}"))?
                    .as_bytes()
                    .to_vec(),
            );
            account.chain = Some(chain);
            account.chain_expires_ms = now_ms() + CHAIN_MAX_AGE_MS;
            self.commit(&account)?;
        }

        let key = account
            .client_key
            .as_ref()
            .ok_or_else(|| "no client key".to_string())
            .and_then(|der| SigningKey::from_pkcs8_der(der).map_err(|e| e.to_string()))?;
        let chain = account.chain.clone().ok_or_else(|| "no session chain".to_string())?;
        let head = build_chain_head(&chain, &key).map_err(|e| e.message)?;
        Ok(SessionMaterial { head, chain, gamertag, uuid })
    }

    fn commit(&self, account: &Account) -> Result<(), String> {
        {
            let mut doc = self.doc.lock().map_err(|_| "account store poisoned".to_string())?;
            match doc.accounts.iter_mut().find(|a| a.id == account.id) {
                Some(slot) => *slot = account.clone(),
                None => doc.accounts.push(account.clone()),
            }
        }
        self.save()
    }
}

fn key_verifying_spki_b64(key: &SigningKey) -> Result<String, crate::AuthError> {
    use base64::Engine;
    use p384::pkcs8::EncodePublicKey;
    let spki = key
        .verifying_key()
        .to_public_key_der()
        .map_err(|e| crate::AuthError { message: format!("public key: {e}"), status: None })?;
    Ok(base64::engine::general_purpose::STANDARD.encode(spki.as_bytes()))
}

// Helpers used while finalizing a login (kept trivial on purpose).
#[allow(dead_code)]
fn profile_name(doc: &Document) -> String {
    doc.accounts.last().map(|a| a.remark.clone()).unwrap_or_default()
}
#[allow(dead_code)]
fn account_id(doc: &Document, _name: &str) -> String {
    doc.accounts.last().map(|a| a.id.clone()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn store_roundtrip_and_switch() {
        let dir = TempDir::new().unwrap();
        let mgr = AuthManager::open(dir.path()).unwrap();
        assert!(mgr.summaries().is_empty());

        // Insert an account the way the login flow would.
        {
            let mut doc = mgr.doc.lock().unwrap();
            doc.accounts.push(Account {
                id: "uuid-1".into(),
                remark: "Steve".into(),
                device_type: "Android".into(),
                created_ms: now_ms(),
                last_used_ms: now_ms(),
                profile: Some(crate::flow::Profile { id: "uuid-1".into(), name: "Steve".into() }),
                owns: vec!["game_minecraft".into()],
                ms: Some(crate::flow::TokenSet {
                    access_token: "SECRET_TOKEN".into(),
                    refresh_token: Some("SECRET_REFRESH".into()),
                    expires_in: 3600,
                }),
                ms_expires_ms: now_ms() + 3_600_000,
                xbl: None,
                mc: None,
                mc_expires_ms: 0,
                client_key: None,
                chain: None,
                chain_expires_ms: 0,
            });
            doc.current = Some("uuid-1".into());
        }
        mgr.save().unwrap();

        // The file on disk must be ciphertext, not plaintext JSON.
        let raw = std::fs::read(dir.path().join("accounts.aes")).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("SECRET_TOKEN"));

        // Reload from disk: same manager API, data intact.
        let mgr2 = AuthManager::open(dir.path()).unwrap();
        let list = mgr2.summaries();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].gamertag.as_deref(), Some("Steve"));
        assert!(list[0].selected);

        // Switch / rename / sign out.
        mgr2.deselect().unwrap();
        assert!(mgr2.current().is_none());
        mgr2.select("uuid-1").unwrap();
        assert!(mgr2.current().is_some());
        mgr2.rename("uuid-1", "Alex").unwrap();
        assert_eq!(mgr2.summaries()[0].remark, "Alex");
        mgr2.remove("uuid-1").unwrap();
        assert!(mgr2.summaries().is_empty());
        assert!(mgr2.current().is_none());
    }
}
