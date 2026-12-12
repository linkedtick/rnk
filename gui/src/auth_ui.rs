//! UI-side Microsoft authentication state: the device-code login dialog,
//! token/session workers, and the account summaries the Accounts screen
//! renders. All network work runs on worker threads.

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

use mc_auth::{AccountSummary, AuthManager, LoginHandle, LoginUpdate};

pub struct LoginDialog {
    pub open: bool,
    pub user_code: String,
    pub url: String,
    pub status: String,
    pub error: Option<String>,
}

impl Default for LoginDialog {
    fn default() -> Self {
        LoginDialog {
            open: false,
            user_code: String::new(),
            url: String::new(),
            status: String::new(),
            error: None,
        }
    }
}

pub struct AuthUi {
    pub manager: Option<Arc<AuthManager>>,
    pub load_error: Option<String>,
    pub summaries: Vec<AccountSummary>,
    pub dialog: LoginDialog,
    handle: Option<LoginHandle>,
    /// Worker results for refresh/session checks: message for the UI.
    op_rx: Option<Receiver<String>>,
    pub op_status: String,
    pub op_busy: bool,
    /// Rename dialog state.
    pub rename_id: Option<String>,
    pub rename_text: String,
}

impl AuthUi {
    pub fn new(dir: &Path) -> Self {
        match AuthManager::open(dir) {
            Ok(manager) => {
                let summaries = manager.summaries();
                AuthUi {
                    manager: Some(manager),
                    load_error: None,
                    summaries,
                    dialog: LoginDialog::default(),
                    handle: None,
                    op_rx: None,
                    op_status: String::new(),
                    op_busy: false,
                    rename_id: None,
                    rename_text: String::new(),
                }
            }
            Err(e) => AuthUi {
                manager: None,
                load_error: Some(e),
                summaries: Vec::new(),
                dialog: LoginDialog::default(),
                handle: None,
                op_rx: None,
                op_status: String::new(),
                op_busy: false,
                rename_id: None,
                rename_text: String::new(),
            },
        }
    }

    pub fn current(&self) -> Option<&AccountSummary> {
        self.summaries.iter().find(|a| a.selected)
    }

    pub fn refresh_summaries(&mut self) {
        if let Some(m) = &self.manager {
            self.summaries = m.summaries();
        }
    }

    pub fn begin_login(&mut self) {
        let Some(m) = &self.manager else {
            self.dialog = LoginDialog {
                open: true,
                user_code: String::new(),
                url: String::new(),
                status: String::new(),
                error: self
                    .load_error
                    .clone()
                    .or_else(|| Some("account store unavailable".to_string())),
            };
            return;
        };
        self.handle = Some(m.begin_login());
        self.dialog = LoginDialog {
            open: true,
            user_code: String::new(),
            url: String::new(),
            status: "requesting a code from Microsoft…".into(),
            error: None,
        };
    }

    pub fn cancel_login(&mut self) {
        if let Some(h) = &self.handle {
            h.cancel();
        }
        self.handle = None;
        self.dialog.open = false;
    }

    /// Drains login-worker updates into the dialog state.
    pub fn poll(&mut self) {
        let Some(mut handle) = self.handle.take() else { return };
        let mut finished = false;
        while let Some(update) = handle.poll() {
            match update {
                LoginUpdate::AwaitingUser { user_code, url } => {
                    self.dialog.user_code = user_code;
                    self.dialog.url = url;
                    self.dialog.status =
                        "enter the code at the URL below (any browser on this device)".into();
                }
                LoginUpdate::Polling(msg) => {
                    if self.dialog.error.is_none() {
                        self.dialog.status = msg;
                    }
                }
                LoginUpdate::Success { .. } => {
                    self.dialog.open = false;
                    finished = true;
                    self.op_status = "signed in".into();
                }
                LoginUpdate::Failed { message } => {
                    relay_engine::log_error!("auth", "microsoft sign-in failed: {message}");
                    self.dialog.error = Some(message);
                    finished = true;
                }
            }
        }
        if finished {
            self.refresh_summaries();
        } else {
            self.handle = Some(handle);
        }
    }

    fn spawn_op<F>(&mut self, label: &str, f: F)
    where
        F: FnOnce(&Arc<AuthManager>) -> Result<String, String> + Send + 'static,
    {
        let Some(m) = self.manager.clone() else {
            self.op_status = "account store unavailable".into();
            return;
        };
        if self.op_busy {
            return;
        }
        self.op_busy = true;
        self.op_status = format!("{label}…");
        let (tx, rx) = mpsc::channel();
        self.op_rx = Some(rx);
        thread::Builder::new()
            .name("mc-auth-op".into())
            .spawn(move || {
                let msg = match f(&m) {
                    Ok(ok) => ok,
                    Err(err) => format!("error: {err}"),
                };
                let _ = tx.send(msg);
            })
            .ok();
    }

    /// Re-validates stored tokens against the real endpoints.
    pub fn start_refresh(&mut self, id: String) {
        self.spawn_op("refreshing tokens", move |m| {
            let acc = m.ensure_fresh(&id)?;
            let name = acc
                .profile
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or(acc.remark.clone());
            Ok(format!("tokens refreshed for {name}"))
        });
    }

    /// Requests a real Bedrock session chain (Mojang-signed) for the account.
    pub fn start_session_check(&mut self, id: String) {
        self.spawn_op("requesting session", move |m| {
            let s = m.session_material(&id)?;
            Ok(format!(
                "session ready for {} — identity chain has {} JWTs ({})",
                s.gamertag,
                s.chain.len() + 1,
                &s.uuid[..s.uuid.len().min(8)]
            ))
        });
    }

    pub fn poll_op(&mut self) {
        let Some(rx) = &self.op_rx else { return };
        match rx.try_recv() {
            Ok(msg) => {
                self.op_status = msg;
                self.op_busy = false;
                self.op_rx = None;
                self.refresh_summaries();
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.op_status = "worker failed".into();
                self.op_busy = false;
                self.op_rx = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    // --- direct (local, fast) account operations ---

    pub fn select(&mut self, id: &str) {
        if let Some(m) = &self.manager {
            let _ = m.select(id);
            self.refresh_summaries();
        }
    }

    pub fn deselect(&mut self) {
        if let Some(m) = &self.manager {
            let _ = m.deselect();
            self.refresh_summaries();
        }
    }

    pub fn remove(&mut self, id: &str) {
        if let Some(m) = &self.manager {
            let _ = m.remove(id);
            self.refresh_summaries();
        }
    }

    pub fn rename(&mut self, id: &str, remark: &str) {
        if let Some(m) = &self.manager {
            let _ = m.rename(id, remark);
            self.refresh_summaries();
        }
    }
}
