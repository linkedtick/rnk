//! The real HTTP chain: Microsoft device code → Xbox Live → XSTS →
//! Minecraft services → Bedrock session chain. Every endpoint here is the
//! production one; nothing is simulated.

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine;
use p384::ecdsa::{Signature, SigningKey};
use p384::pkcs8::EncodePublicKey;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Official Minecraft Bedrock Android title client (live-verified device
/// code flow; `scope` is the MSA `MBI_SSL` Xbox Live scope).
pub const CLIENT_ANDROID: ClientConfig = ClientConfig {
    client_id: "0000000048183522",
    scope: "service::user.auth.xboxlive.com::MBI_SSL",
    user_agent: "XAL Android 2025.04.20250326.000",
};

#[derive(Clone, Copy)]
pub struct ClientConfig {
    pub client_id: &'static str,
    pub scope: &'static str,
    pub user_agent: &'static str,
}

#[derive(Debug)]
pub struct AuthError {
    pub message: String,
    pub status: Option<u16>,
}

impl AuthError {
    pub(crate) fn msg(message: impl Into<String>) -> Self {
        AuthError { message: message.into(), status: None }
    }
    pub(crate) fn http(status: u16, message: impl Into<String>) -> Self {
        AuthError { message: message.into(), status: Some(status) }
    }
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for AuthError {}

pub(crate) fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .user_agent(CLIENT_ANDROID.user_agent)
        .build()
}

/// Percent-encode a form value (values here are tokens/codes/ids).
fn form_encode(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for c in v.chars() {
        match c {
            ' ' => out.push('+'),
            '&' => out.push_str("%26"),
            '=' => out.push_str("%3D"),
            '+' => out.push_str("%2B"),
            _ => out.push(c),
        }
    }
    out
}

fn read_json_body(resp: ureq::Response) -> serde_json::Value {
    resp.into_json().unwrap_or(serde_json::Value::Null)
}

/// First ~240 chars of a response body, whitespace-collapsed — used when a
/// server returns something we can't parse as JSON (HTML error page, empty
/// body, …) so the UI never shows a blank error again.
pub(crate) fn raw_excerpt(body: &str) -> String {
    let collapsed: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        "<empty body>".into()
    } else if collapsed.chars().count() > 240 {
        let cut: String = collapsed.chars().take(240).collect();
        format!("{cut}...")
    } else {
        collapsed
    }
}

/// Truncates arbitrary text to a safe excerpt (error bodies, page URLs).
pub(crate) fn raw_excerpt_text(text: &str, max: usize) -> String {
    text.chars().take(max).collect::<String>()
}

/// The RPS ticket ProtoHax/zuri/coelho send: always `t=`-prefixed, with a
/// stray `d=` delegation prefix stripped first (`d=` is rejected by
/// `user.auth.xboxlive.com` with `X-Err: 00000005`; `t=` and bare tokens
/// are both accepted — verified against the live endpoint).
pub(crate) fn rps_ticket(token: &str) -> String {
    let bare = token.strip_prefix("d=").unwrap_or(token);
    format!("t={bare}")
}

/// Map a failed JSON body's `error`/`error_description` to a message.
fn oauth_error(status: u16, body: &serde_json::Value) -> AuthError {
    let code = body.get("error").and_then(|v| v.as_str()).unwrap_or("");
    let desc = body
        .get("error_description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let message = match code {
        "authorization_pending" => "authorization pending".to_string(),
        "slow_down" => "slow down".to_string(),
        "authorization_declined" => "the sign-in request was declined".to_string(),
        "expired_token" => "the sign-in code expired".to_string(),
        "bad_verification_code" => "invalid verification code".to_string(),
        "" => desc,
        other => {
            if desc.is_empty() {
                other.to_string()
            } else {
                format!("{other}: {desc}")
            }
        }
    };
    AuthError::http(status, message)
}

// ---------------------------------------------------------------------------
// 1. Microsoft OAuth2 device code (login.live.com, MSA)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    #[serde(default = "default_interval")]
    pub interval: u64,
    #[serde(default = "default_expires")]
    pub expires_in: u64,
}

fn default_interval() -> u64 {
    5
}
fn default_expires() -> u64 {
    900
}

/// Step 1: request a device code for the user to enter in a browser.
pub fn device_code(cfg: &ClientConfig) -> Result<DeviceCode, AuthError> {
    let form = format!(
        "client_id={}&scope={}&response_type=device_code",
        form_encode(cfg.client_id),
        form_encode(cfg.scope),
    );
    let resp = agent()
        .post("https://login.live.com/oauth20_connect.srf")
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&form);
    match resp {
        Ok(r) => r
            .into_json::<DeviceCode>()
            .map_err(|e| AuthError::msg(format!("bad device-code response: {e}"))),
        Err(ureq::Error::Status(code, r)) => Err(oauth_error(code, &read_json_body(r))),
        Err(e) => Err(AuthError::msg(format!("device-code request failed: {e}"))),
    }
}

#[derive(Debug)]
pub enum PollOutcome {
    Token(TokenSet),
    Pending,
    SlowDown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenSet {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: u64,
}

/// Step 2: poll the token endpoint until the user approves the code.
/// `cancel` lets the UI abort; returns `Pending`/`SlowDown` so the caller
/// can pace the loop (the standard device-code protocol).
pub fn poll_token(
    cfg: &ClientConfig,
    device_code_str: &str,
    cancel: &AtomicBool,
) -> Result<PollOutcome, AuthError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(AuthError::msg("cancelled"));
    }
    let form = format!(
        "client_id={}&grant_type=urn:ietf:params:oauth:grant-type:device_code&device_code={}&scope={}",
        form_encode(cfg.client_id),
        form_encode(device_code_str),
        form_encode(cfg.scope),
    );
    let resp = agent()
        .post("https://login.live.com/oauth20_token.srf")
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&form);
    match resp {
        Ok(r) => {
            let set: TokenSet = r
                .into_json()
                .map_err(|e| AuthError::msg(format!("bad token response: {e}")))?;
            Ok(PollOutcome::Token(set))
        }
        Err(ureq::Error::Status(code, r)) => {
            let body = read_json_body(r);
            let err = oauth_error(code, &body);
            match err.message.as_str() {
                "authorization pending" => Ok(PollOutcome::Pending),
                "slow down" => Ok(PollOutcome::SlowDown),
                _ => Err(err),
            }
        }
        Err(e) => Err(AuthError::msg(format!("token poll failed: {e}"))),
    }
}

/// Refresh an expired access token from the stored refresh token.
pub fn refresh_tokens(cfg: &ClientConfig, refresh_token: &str) -> Result<TokenSet, AuthError> {
    let form = format!(
        "client_id={}&grant_type=refresh_token&refresh_token={}&scope={}",
        form_encode(cfg.client_id),
        form_encode(refresh_token),
        form_encode(cfg.scope),
    );
    let resp = agent()
        .post("https://login.live.com/oauth20_token.srf")
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&form);
    match resp {
        Ok(r) => r
            .into_json::<TokenSet>()
            .map_err(|e| AuthError::msg(format!("bad refresh response: {e}"))),
        Err(ureq::Error::Status(code, r)) => Err(oauth_error(code, &read_json_body(r))),
        Err(e) => Err(AuthError::msg(format!("refresh failed: {e}"))),
    }
}

// ---------------------------------------------------------------------------
// 2. Xbox Live user token (RPS with the MSA access token)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XblToken {
    pub token: String,
    #[serde(default)]
    pub uhs: String,
}

pub fn xbox_user_token(ms_access_token: &str) -> Result<XblToken, AuthError> {
    // Request shape matches known-good Rust implementations (azalea-auth):
    // Accept + contract-version headers, RelyingParty/TokenType body, and an
    // unprefixed MSA ticket from login.live.com.
    let body = json!({
        "Properties": {
            "AuthMethod": "RPS",
            "SiteName": "user.auth.xboxlive.com",
            "RpsTicket": rps_ticket(ms_access_token),
        },
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT",
    });
    let resp = agent()
        .post("https://user.auth.xboxlive.com/user/authenticate")
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .set("x-xbl-contract-version", "1")
        .send_json(body);
    match resp {
        Ok(r) => {
            let v: serde_json::Value = r
                .into_json()
                .map_err(|e| AuthError::msg(format!("bad Xbox auth response: {e}")))?;
            let token = v
                .get("Token")
                .and_then(|t| t.as_str())
                .ok_or_else(|| AuthError::msg("Xbox auth: missing Token"))?
                .to_string();
            let uhs = v
                .pointer("/DisplayClaims/xui/0/uhs")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            if uhs.is_empty() {
                return Err(AuthError::msg("Xbox auth: missing user hash"));
            }
            Ok(XblToken { token, uhs })
        }
        Err(ureq::Error::Status(code, r)) => {
            // Some rejections carry the reason only in the `X-Err` response
            // header with an empty body — extract every known location.
            let header_xerr = r.header("x-err").map(str::to_string);
            let raw = r.into_string().unwrap_or_default();
            let body: serde_json::Value =
                serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
            let detail = body
                .get("XErr")
                .map(|v| match v {
                    serde_json::Value::Number(n) => format!("XErr {n}"),
                    serde_json::Value::String(st) => format!("XErr {st}"),
                    _ => "XErr ?".to_string(),
                })
                .or_else(|| header_xerr.map(|h| format!("X-Err {h}")))
                .or_else(|| {
                    body.get("Message")
                        .and_then(|m| m.as_str())
                        .map(str::to_string)
                })
                .or_else(|| {
                    body.get("error")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| raw_excerpt(&raw));
            Err(AuthError::http(
                code,
                format!("Xbox Live auth failed (HTTP {code}): {detail}"),
            ))
        }
        Err(e) => Err(AuthError::msg(format!("Xbox auth failed: {e}"))),
    }
}

// ---------------------------------------------------------------------------
// 3. XSTS authorization per relying party
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct XstsToken {
    pub token: String,
    #[serde(default)]
    pub uhs: String,
}

pub fn xsts_authorize(user_token: &str, relying_party: &str) -> Result<XstsToken, AuthError> {
    let body = json!({
        "RelyingParty": relying_party,
        "TokenType": "JWT",
        "Properties": {
            "SandboxId": "RETAIL",
            "UserTokens": [user_token],
        },
    });
    let resp = agent()
        .post("https://xsts.auth.xboxlive.com/xsts/authorize")
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .set("x-xbl-contract-version", "1")
        .send_json(body);
    match resp {
        Ok(r) => {
            let v: serde_json::Value = r
                .into_json()
                .map_err(|e| AuthError::msg(format!("bad XSTS response: {e}")))?;
            let token = v
                .get("Token")
                .and_then(|t| t.as_str())
                .ok_or_else(|| AuthError::msg("XSTS: missing Token"))?
                .to_string();
            let uhs = v
                .pointer("/DisplayClaims/xui/0/uhs")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            Ok(XstsToken { token, uhs })
        }
        Err(ureq::Error::Status(code, r)) => {
            let r_header_and_body = (
                r.header("x-err").map(str::to_string),
                r.into_string().unwrap_or_default(),
            );
            let body: serde_json::Value =
                serde_json::from_str(&r_header_and_body.1).unwrap_or(serde_json::Value::Null);
            let xerr = body.get("XErr").and_then(|v| v.as_u64());
            let message = match xerr {
                Some(2148916233) => {
                    "this Microsoft account has no Xbox profile — sign in at xbox.com once".into()
                }
                Some(2148916235) => "no Xbox account is linked to this Microsoft account".into(),
                Some(2148916238) | Some(2148916239) => {
                    "the account cannot play online (age/region restrictions)".into()
                }
                Some(other) => body
                    .get("Message")
                    .and_then(|m| m.as_str())
                    .map(|m| format!("{m} (XErr {other})"))
                    .unwrap_or_else(|| format!("XSTS denied (XErr {other})")),
                None => {
                    let raw = r_header_and_body.1;
                    body.get("Message")
                        .and_then(|m| m.as_str())
                        .map(str::to_string)
                        .or_else(|| r_header_and_body.0.map(|h| format!("X-Err {h}")))
                        .unwrap_or_else(|| raw_excerpt(&raw))
                }
            };
            Err(AuthError::http(
                code,
                format!("{message} (HTTP {code})"),
            ))
        }
        Err(e) => Err(AuthError::msg(format!("XSTS request failed: {e}"))),
    }
}

// ---------------------------------------------------------------------------
// 4. Minecraft services: login, profile, entitlements
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McToken {
    pub access_token: String,
    #[serde(default)]
    pub expires_in: u64,
}

/// Relying party used for the Minecraft services login.
pub const RP_MC_SERVICES: &str = "rp://api.minecraftservices.com/";
/// Relying party used for the Bedrock session chain.
pub const RP_MULTIPLAYER: &str = "https://multiplayer.minecraft.net/";

pub fn minecraft_login(xsts: &XstsToken) -> Result<McToken, AuthError> {
    let identity = format!("XBL3.0 x={};{}", xsts.uhs, xsts.token);
    let body = json!({ "identityToken": identity });
    let resp = agent()
        .post("https://api.minecraftservices.com/authentication/login_with_xbox")
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .send_json(body);
    match resp {
        Ok(r) => {
            let v: serde_json::Value = r
                .into_json()
                .map_err(|e| AuthError::msg(format!("bad Minecraft login response: {e}")))?;
            let access_token = v
                .get("access_token")
                .and_then(|t| t.as_str())
                .ok_or_else(|| AuthError::msg("Minecraft login: missing access_token"))?
                .to_string();
            let expires_in = v.get("expires_in").and_then(|t| t.as_u64()).unwrap_or(86_400);
            Ok(McToken { access_token, expires_in })
        }
        Err(ureq::Error::Status(code, r)) => {
            let body = read_json_body(r);
            let detail = body
                .get("error")
                .and_then(|v| v.as_str())
                .or_else(|| body.get("errorType").and_then(|v| v.as_str()))
                .map(str::to_string)
                .unwrap_or_else(|| body.to_string());
            let hint = if detail.contains("Invalid app registration") || code == 403 {
                format!("{detail} — Minecraft services rejected this app registration (client id {})", CLIENT_ANDROID.client_id)
            } else if detail.is_empty() || detail == "null" {
                raw_excerpt(&body.to_string())
            } else {
                detail
            };
            Err(AuthError::http(
                code,
                format!("Minecraft login failed (HTTP {code}): {hint}"),
            ))
        }
        Err(e) => Err(AuthError::msg(format!("Minecraft login failed: {e}"))),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

pub fn minecraft_profile(mc_token: &str) -> Result<Profile, AuthError> {
    let resp = agent()
        .get("https://api.minecraftservices.com/minecraft/profile")
        .set("Authorization", &format!("Bearer {mc_token}"))
        .call();
    match resp {
        Ok(r) => r
            .into_json::<Profile>()
            .map_err(|e| AuthError::msg(format!("bad profile response: {e}"))),
        Err(ureq::Error::Status(404, _)) => Err(AuthError::msg(
            "this Microsoft account has no Minecraft profile (Minecraft is not owned/activated)",
        )),
        Err(ureq::Error::Status(code, r)) => {
            let body = read_json_body(r);
            Err(AuthError::http(
                code,
                format!("profile lookup failed: {}", body.get("errorType").and_then(|v| v.as_str()).unwrap_or("unknown")),
            ))
        }
        Err(e) => Err(AuthError::msg(format!("profile lookup failed: {e}"))),
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Entitlement {
    pub name: String,
}

/// Entitlements the account holds (`game_minecraft` = Java, etc.).
pub fn entitlements(mc_token: &str) -> Result<Vec<Entitlement>, AuthError> {
    let resp = agent()
        .get("https://api.minecraftservices.com/entitlements/mcstore")
        .set("Authorization", &format!("Bearer {mc_token}"))
        .call();
    match resp {
        Ok(r) => {
            let v: serde_json::Value = r.into_json().unwrap_or(serde_json::Value::Null);
            let items = v
                .get("items")
                .and_then(|i| i.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|it| {
                            it.get("name").and_then(|n| n.as_str()).map(|n| Entitlement { name: n.to_string() })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ok(items)
        }
        Err(ureq::Error::Status(code, r)) => {
            let body = read_json_body(r);
            Err(AuthError::http(code, format!("entitlements failed: {body}")))
        }
        Err(e) => Err(AuthError::msg(format!("entitlements failed: {e}"))),
    }
}

// ---------------------------------------------------------------------------
// 5. Bedrock session chain (multiplayer.minecraft.net)
// ---------------------------------------------------------------------------

/// Requests the Mojang-signed identity chain for our P-384 client key.
/// Returns the two JWTs (`chain` array).
pub fn chain_request(
    xsts_mp: &XstsToken,
    client_public_key_spki_b64: &str,
    client_version: &str,
) -> Result<Vec<String>, AuthError> {
    let identity = format!("XBL3.0 x={};{}", xsts_mp.uhs, xsts_mp.token);
    let body = json!({ "identityPublicKey": client_public_key_spki_b64 });
    let resp = agent()
        .post("https://multiplayer.minecraft.net/authentication")
        .set("Accept", "application/json")
        .set("User-Agent", "MCPE/Android")
        .set("Client-Version", client_version)
        .set("Content-Type", "application/json")
        .set("Authorization", &identity)
        .send_json(body);
    match resp {
        Ok(r) => {
            let v: serde_json::Value = r
                .into_json()
                .map_err(|e| AuthError::msg(format!("bad chain response: {e}")))?;
            if let Some(arr) = v.get("chain").and_then(|c| c.as_array()) {
                let chain: Vec<String> = arr
                    .iter()
                    .filter_map(|j| j.as_str().map(str::to_string))
                    .collect();
                if chain.is_empty() {
                    return Err(AuthError::msg("chain response contained no JWTs"));
                }
                return Ok(chain);
            }
            Err(AuthError::msg("chain response missing `chain` array"))
        }
        Err(ureq::Error::Status(code, r)) => {
            let body = read_json_body(r);
            Err(AuthError::http(code, format!("session chain request failed: {body}")))
        }
        Err(e) => Err(AuthError::msg(format!("session chain request failed: {e}"))),
    }
}

/// Player identity carried by the Bedrock session chain's `extraData`
/// (ProtoHax reads `displayName` the same way).
#[derive(Debug, Clone)]
pub struct ChainIdentity {
    pub display_name: String,
    pub uuid: String,
}

fn decode_jwt_payload(segment: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    if let Ok(raw) = engine.decode(segment) {
        return Some(raw);
    }
    // Some encoders pad; retry with standard-alphabet padding restored.
    let mut padded = segment.to_string();
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    base64::engine::general_purpose::STANDARD
        .decode(&padded)
        .ok()
}

/// Extracts `{ displayName, identity }` from the first chain JWT that
/// carries `extraData`.
pub fn parse_chain_identity(chain: &[String]) -> Result<ChainIdentity, AuthError> {
    for jwt in chain {
        let Some(payload) = jwt.split('.').nth(1) else {
            continue;
        };
        let Some(raw) = decode_jwt_payload(payload) else {
            continue;
        };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) else {
            continue;
        };
        if let Some(extra) = v.get("extraData") {
            let display = extra.get("displayName").and_then(|d| d.as_str()).unwrap_or("");
            let uuid = extra.get("identity").and_then(|d| d.as_str()).unwrap_or("");
            if !display.is_empty() && !uuid.is_empty() {
                return Ok(ChainIdentity {
                    display_name: display.to_string(),
                    uuid: uuid.to_string(),
                });
            }
        }
    }
    Err(AuthError::msg(
        "the session chain carries no player identity (no Xbox profile?)",
    ))
}

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Reads the `x5u` header of a JWT (the key that signed it).
pub fn jwt_x5u(jwt: &str) -> Result<String, AuthError> {
    let header_b64 = jwt
        .split('.')
        .next()
        .ok_or_else(|| AuthError::msg("malformed JWT"))?;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(header_b64)
        .map_err(|e| AuthError::msg(format!("bad JWT header: {e}")))?;
    let header: serde_json::Value = serde_json::from_slice(&raw)
        .map_err(|e| AuthError::msg(format!("bad JWT header JSON: {e}")))?;
    header
        .get("x5u")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| AuthError::msg("JWT header has no x5u"))
}

/// Builds the self-signed head JWT the Bedrock `Login` chain needs:
/// `x5u` = our client key, `identityPublicKey` = the Mojang chain's first
/// `x5u`, `certificateAuthority: true`, valid ±6 h, ES384 over P-384.
pub fn build_chain_head(mojang_chain: &[String], key: &SigningKey) -> Result<String, AuthError> {
    let first = mojang_chain
        .first()
        .ok_or_else(|| AuthError::msg("empty Mojang chain"))?;
    let mojang_x5u = jwt_x5u(first)?;
    let spki = key
        .verifying_key()
        .to_public_key_der()
        .map_err(|e| AuthError::msg(format!("public key encoding failed: {e}")))?;
    let our_x5u = base64::engine::general_purpose::STANDARD.encode(spki.as_bytes());

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let header = json!({ "alg": "ES384", "typ": "JWT", "x5u": our_x5u });
    let claims = json!({
        "nbf": now - 360 * 60,
        "exp": now + 6 * 3600,
        "identityPublicKey": mojang_x5u,
        "certificateAuthority": true,
    });
    let h = b64url(&serde_json::to_vec(&header).map_err(|e| AuthError::msg(e.to_string()))?);
    let c = b64url(&serde_json::to_vec(&claims).map_err(|e| AuthError::msg(e.to_string()))?);
    let msg = format!("{h}.{c}");
    use p384::ecdsa::signature::Signer;
    let sig: Signature = key.sign(msg.as_bytes());
    Ok(format!("{msg}.{}", b64url(&sig.to_bytes())))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rps_ticket_format() {
        // ProtoHax/zuri style: always t= prefixed.
        assert_eq!(rps_ticket("Ew0AAAabc"), "t=Ew0AAAabc");
        // A stray d= delegation prefix is stripped first (never d= reaches
        // the endpoint; d= is rejected with X-Err:00000005).
        assert_eq!(rps_ticket("d=eyJhbGciOiJSUzI1NiJ9.aa.bb"), "t=eyJhbGciOiJSUzI1NiJ9.aa.bb");
        assert_eq!(
            rps_ticket("d=eyJhbGciOiJBMjU2S3cifQ.a.b.c.d"),
            "t=eyJhbGciOiJBMjU2S3cifQ.a.b.c.d"
        );
    }

    #[test]
    fn raw_excerpt_handles_empty_and_html() {
        assert_eq!(raw_excerpt(""), "<empty body>");
        assert_eq!(raw_excerpt("  \n\t "), "<empty body>");
        let html = "<html><body>400 Bad Request</body></html>";
        assert_eq!(raw_excerpt(html), html);
        let long = "x".repeat(500);
        assert!(raw_excerpt(&long).chars().count() < 250);
    }

    #[test]
    fn chain_identity_parsed() {
        use base64::Engine;
        let payload = br#"{"extraData":{"identity":"11111111-2222-4333-8444-555555555555","displayName":"Steve"}}"#;
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload);
        let jwt = format!("eyJhbGciOiJFUzI1NiJ9.{b64}.sig");
        let id = parse_chain_identity(&[jwt]).unwrap();
        assert_eq!(id.display_name, "Steve");
        assert_eq!(id.uuid, "11111111-2222-4333-8444-555555555555");
        assert!(parse_chain_identity(&["not.a.jwt".into()]).is_err());
    }

    #[test]
    fn form_encode_escapes() {
        assert_eq!(form_encode("a b"), "a+b");
        assert_eq!(form_encode("x=y&z"), "x%3Dy%26z");
        assert_eq!(form_encode("service::user.auth.xboxlive.com::MBI_SSL"),
                   "service::user.auth.xboxlive.com::MBI_SSL");
    }

    #[test]
    fn chain_head_roundtrip() {
        // A fake "Mojang" JWT with a known x5u header.
        let header = json!({ "alg": "ES384", "x5u": "MOJANG_KEY_B64" });
        let fake = format!(
            "{}.{}.{}",
            b64url(&serde_json::to_vec(&header).unwrap()),
            b64url(b"{}"),
            b64url(b"sig")
        );
        let chain = vec![fake];
        let key = SigningKey::from_bytes((&[7u8; 48]).into()).unwrap();
        let head = build_chain_head(&chain, &key).unwrap();
        assert_eq!(jwt_x5u(&head).unwrap(), base64::engine::general_purpose::STANDARD
            .encode(key.verifying_key().to_public_key_der().unwrap().as_bytes()));
        let claims_b64 = head.split('.').nth(1).unwrap();
        let claims: serde_json::Value =
            serde_json::from_slice(&base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(claims_b64).unwrap()).unwrap();
        assert_eq!(claims["identityPublicKey"], "MOJANG_KEY_B64");
        assert_eq!(claims["certificateAuthority"], true);
        // Verify the ES384 signature over "header.claims".
        let msg = format!("{}.{}", head.split('.').nth(0).unwrap(), head.split('.').nth(1).unwrap());
        let sig_b64 = head.rsplit('.').next().unwrap();
        let sig_bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(sig_b64).unwrap();
        let sig = Signature::from_slice(&sig_bytes).unwrap();
        use p384::ecdsa::signature::Verifier;
        let verifier = p384::ecdsa::VerifyingKey::from(&key);
        assert!(verifier.verify(msg.as_bytes(), &sig).is_ok());
    }

    /// CI-only live probe: exercises the real Xbox Live RPS endpoint with a
    /// deliberately invalid ticket. It proves the endpoint is reachable and
    /// shows the exact status/body/header shape our error parser has to
    /// digest (the device UI previously showed a blank error detail).
    #[test]
    fn xbox_rps_error_probe() {
        if std::env::var("CI").is_err() {
            eprintln!("skipping live probe (not CI)");
            return;
        }
        match xbox_user_token("Ew0-invalid-probe-ticket") {
            Ok(_) => println!("PROBE xbox_rps UNEXPECTED-OK (invalid ticket accepted?)"),
            Err(e) => println!(
                "PROBE xbox_rps status={:?} err={}",
                e.status, e.message
            ),
        }
    }

    /// CI-only live probe: exercises the real device-code endpoint so the
    /// exact client id/scope combination is validated against Microsoft on
    /// every run. Prints `PROBE ...` lines the workflow surfaces as
    /// annotations.
    #[test]
    fn device_code_live_probe() {
        if std::env::var("CI").is_err() {
            eprintln!("skipping live probe (not CI)");
            return;
        }
        let cfg = CLIENT_ANDROID;
        let res = device_code(&cfg);
        match res {
            Ok(dc) => println!(
                "PROBE device_code OK client={} user_code_len={} uri={}",
                cfg.client_id,
                dc.user_code.len(),
                dc.verification_uri
            ),
            Err(e) => println!(
                "PROBE device_code FAIL client={} status={:?} err={}",
                cfg.client_id, e.status, e.message
            ),
        }
    }
}
