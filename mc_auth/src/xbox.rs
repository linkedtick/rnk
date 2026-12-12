//! Xbox identity the way the proven implementations do it — a P-256
//! proof-key device token plus a *signed* SISU authorize that returns the
//! user, title and XSTS tokens in one response (zuri's Rust flow, which is
//! what ProtoHax's `fetchIdentityToken` mirrors on Android), with a plain
//! `user.auth` + XSTS fallback.
//!
//! The result is the `XBL3.0 x=…` identity the Bedrock session chain needs.
//! No Minecraft-services `login_with_xbox` is involved: that endpoint is
//! only reachable by the official client's app registration and rejects
//! third-party flows with HTTP 403 "Invalid app registration".

use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL};
use base64::Engine;
use p256::ecdsa::signature::hazmat::PrehashSigner;
use p256::ecdsa::Signature;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::SecretKey;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::flow::{
    agent, rps_ticket, xbox_user_token, xsts_authorize, AuthError, XblToken, XstsToken,
    RP_MULTIPLAYER,
};

/// `XBL3.0` identity for the session chain plus the raw user token for
/// reuse.
pub struct XboxIdentity {
    /// The XSTS token scoped to `https://multiplayer.minecraft.net/`.
    pub xsts: XstsToken,
    /// The underlying user token (when one was obtained directly).
    pub user: Option<XblToken>,
}

// ---------------------------------------------------------------- proof key

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "lowercase")]
struct ProofKey {
    alg: String,
    crv: String,
    kty: String,
    #[serde(rename = "use")]
    usage: String,
    x: String,
    y: String,
}

impl ProofKey {
    fn new(key: &SecretKey) -> Self {
        let point = key.public_key().to_encoded_point(false);
        ProofKey {
            alg: "ES256".into(),
            crv: "P-256".into(),
            kty: "EC".into(),
            usage: "sig".into(),
            x: B64URL.encode(point.x().expect("uncompressed point has x")),
            y: B64URL.encode(point.y().expect("uncompressed point has y")),
        }
    }
}

// ----------------------------------------------------------------- signing

/// Port of zuri's request signature: SHA-256 over `policy | method | path |
/// authorization | body` (each NUL-terminated), ECDSA-P256 prehash signed,
/// wrapped back into `[i32 policy | i64 timestamp | r‖s]` base64.
fn sign_request(
    method: &str,
    path: &str,
    authorization: &str,
    body: &[u8],
    key: &SecretKey,
) -> Result<String, AuthError> {
    // Windows timestamp:100-ns ticks since1601-01-01.
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| AuthError::msg("system clock before1970"))?
        .as_secs() as i64;
    let timestamp = (unix + 11_644_473_600) * 10_000_000;

    let mut digest = Sha256::new();
    digest.update(1i32.to_be_bytes()); // signature policy version
    digest.update([0u8]);
    digest.update(timestamp.to_be_bytes());
    digest.update([0u8]);
    digest.update(method.as_bytes());
    digest.update([0u8]);
    digest.update(path.as_bytes());
    digest.update([0u8]);
    digest.update(authorization.as_bytes());
    digest.update([0u8]);
    digest.update(body);
    digest.update([0u8]);

    let signing_key = p256::ecdsa::SigningKey::from(key);
    let signature: Signature = signing_key
        .sign_prehash(&digest.finalize())
        .map_err(|e| AuthError::msg(format!("proof-key signing failed: {e}")))?;

    let mut out = Vec::with_capacity(4 + 8 + 64);
    out.extend_from_slice(&1i32.to_be_bytes());
    out.extend_from_slice(&timestamp.to_be_bytes());
    out.extend_from_slice(signature.to_bytes().as_slice());
    Ok(B64.encode(out))
}

fn random_uuid_v4() -> String {
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40; // version 4
    b[8] = (b[8] & 0x3f) | 0x80; // RFC4122 variant
    let hex = |s: &[u8]| s.iter().map(|x| format!("{x:02x}")).collect::<String>();
    format!(
        "{}-{}-{}-{}-{}",
        &hex(&b[0..4]),
        &hex(&b[4..6]),
        &hex(&b[6..8]),
        &hex(&b[8..10]),
        &hex(&b[10..16])
    )
}

// ------------------------------------------------------------ device token

#[derive(Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
struct DeviceTokenRequest {
    properties: DeviceTokenProperties,
    relying_party: String,
    token_type: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
struct DeviceTokenProperties {
    auth_method: String,
    device_type: String,
    id: String,
    proof_key: ProofKey,
    version: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DeviceTokenResponse {
    token: String,
}

fn obtain_device_token(key: &SecretKey) -> Result<String, AuthError> {
    let body = serde_json::to_vec(&DeviceTokenRequest {
        properties: DeviceTokenProperties {
            auth_method: "ProofOfPossession".into(),
            device_type: "Android".into(),
            id: format!("{{{}}}", random_uuid_v4()),
            proof_key: ProofKey::new(key),
            version: "10".into(),
        },
        relying_party: "http://auth.xboxlive.com".into(),
        token_type: "JWT".into(),
    })
    .map_err(|e| AuthError::msg(format!("device request encode: {e}")))?;
    let signature = sign_request("POST", "/device/authenticate", "", &body, key)?;

    let resp = agent()
        .post("https://device.auth.xboxlive.com/device/authenticate")
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .set("x-xbl-contract-version", "1")
        .set("signature", &signature)
        .send_bytes(&body);
    match resp {
        Ok(r) => r
            .into_json::<DeviceTokenResponse>()
            .map(|d| d.token)
            .map_err(|e| AuthError::msg(format!("device token response: {e}"))),
        Err(ureq::Error::Status(code, r)) => Err(AuthError::http(
            code,
            format!(
                "device token failed (HTTP {code}): {}",
                crate::flow::raw_excerpt(&r.into_string().unwrap_or_default())
            ),
        )),
        Err(e) => Err(AuthError::msg(format!("device token request: {e}"))),
    }
}

// ------------------------------------------------------------------- SISU

#[derive(Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
struct SisuRequest {
    access_token: String,
    app_id: String,
    proof_key: ProofKey,
    relying_party: String,
    sandbox: String,
    site_name: String,
    #[serde(rename = "UseModernGamertag")]
    use_modern_gamertag: bool,
    #[serde(rename = "deviceToken")]
    device_token: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
struct UhsClaims {
    #[serde(default)]
    xui: Vec<UhsClaim>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
struct UhsClaim {
    uhs: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SisuToken {
    token: String,
    #[serde(default)]
    display_claims: UhsClaims,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SisuResponse {
    #[serde(default)]
    user_token: Option<SisuToken>,
    #[serde(default)]
    authorization_token: Option<SisuToken>,
    #[serde(default)]
    web_page: String,
}

fn uhs(token: &SisuToken) -> Option<String> {
    token.display_claims.xui.first().map(|c| c.uhs.clone())
}

fn sisu_authorize(
    ms_access_token: &str,
    device_token: &str,
    key: &SecretKey,
    relying_party: &str,
) -> Result<SisuResponse, AuthError> {
    let body = serde_json::to_vec(&SisuRequest {
        access_token: rps_ticket(ms_access_token),
        app_id: crate::flow::CLIENT_ANDROID.client_id.into(),
        proof_key: ProofKey::new(key),
        relying_party: relying_party.into(),
        sandbox: "RETAIL".into(),
        site_name: "user.auth.xboxlive.com".into(),
        use_modern_gamertag: true,
        device_token: device_token.into(),
    })
    .map_err(|e| AuthError::msg(format!("SISU request encode: {e}")))?;
    let signature = sign_request("POST", "/authorize", "", &body, key)?;

    let resp = agent()
        .post("https://sisu.xboxlive.com/authorize")
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .set("x-xbl-contract-version", "1")
        .set("signature", &signature)
        .send_bytes(&body);
    match resp {
        Ok(r) => r
            .into_json::<SisuResponse>()
            .map_err(|e| AuthError::msg(format!("SISU response: {e}"))),
        Err(ureq::Error::Status(code, r)) => Err(AuthError::http(
            code,
            format!(
                "SISU authorize failed (HTTP {code}): {}",
                crate::flow::raw_excerpt(&r.into_string().unwrap_or_default())
            ),
        )),
        Err(e) => Err(AuthError::msg(format!("SISU authorize request: {e}"))),
    }
}

// -------------------------------------------------------------- entrypoint

/// Fetches an XSTS identity for `RP_MULTIPLAYER`.
///
/// 1. **SISU path** (ProtoHax/zuri): P-256 device token → signed
///    `sisu.xboxlive.com/authorize` → `AuthorizationToken` is already the
///    XSTS token for the requested relying party.
/// 2. **Fallback**: plain `user.auth.xboxlive.com/user/authenticate` RPS →
///    `xsts.auth.xboxlive.com/xsts/authorize` (azalea/wiki.vg shape).
///
/// Both failures are reported together so the error tells the whole story.
pub fn fetch_xbox_identity(ms_access_token: &str) -> Result<XboxIdentity, AuthError> {
    let mut errors: Vec<String> = Vec::new();

    let key = SecretKey::random(&mut rand::thread_rng());
    match obtain_device_token(&key) {
        Ok(device_token) => match sisu_authorize(ms_access_token, &device_token, &key, RP_MULTIPLAYER)
        {
            Ok(resp) => {
                if let Some(auth) = resp.authorization_token.as_ref() {
                    let auth_uhs = uhs(auth);
                    let user = resp.user_token.as_ref().and_then(uhs).map(|u| XblToken {
                        token: resp
                            .user_token
                            .as_ref()
                            .map(|t| t.token.clone())
                            .unwrap_or_default(),
                        uhs: u,
                    });
                    if let Some(uhs) = auth_uhs {
                        return Ok(XboxIdentity {
                            xsts: XstsToken {
                                token: auth.token.clone(),
                                uhs,
                            },
                            user,
                        });
                    }
                    errors.push("SISU returned a token without display claims".to_string());
                } else if !resp.web_page.is_empty() {
                    errors.push(format!(
                        "SISU needs interactive sign-in ({})",
                        crate::flow::raw_excerpt_text(&resp.web_page, 120)
                    ));
                } else {
                    errors.push("SISU returned no authorization token".to_string());
                }
            }
            Err(e) => errors.push(e.message),
        },
        Err(e) => errors.push(e.message),
    }

    // Fallback: user token + XSTS directly.
    match xbox_user_token(ms_access_token) {
        Ok(user) => match xsts_authorize(&user.token, RP_MULTIPLAYER) {
            Ok(xsts) => {
                return Ok(XboxIdentity {
                    xsts,
                    user: Some(user),
                })
            }
            Err(e) => errors.push(e.message),
        },
        Err(e) => errors.push(e.message),
    }

    Err(AuthError::msg(format!(
        "Xbox identity failed: {}",
        errors.join(" | ")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_header_shape() {
        let key = SecretKey::random(&mut rand::thread_rng());
        let sig = sign_request("POST", "/authorize", "", b"{\"a\":1}", &key)
            .expect("signing works offline");
        let raw = B64.decode(sig).expect("valid base64");
        // [i32 policy | i64 timestamp | r‖s (64 bytes)]
        assert_eq!(raw.len(), 4 + 8 + 64);
        assert_eq!(&raw[0..4], &1i32.to_be_bytes());
    }

    #[test]
    fn proof_key_coordinates() {
        let key = SecretKey::random(&mut rand::thread_rng());
        let pk = ProofKey::new(&key);
        assert_eq!(pk.crv, "P-256");
        assert_eq!(pk.alg, "ES256");
        // P-256 coordinates are32 bytes →43 base64url chars, unpadded.
        assert_eq!(pk.x.len(), 43);
        assert_eq!(pk.y.len(), 43);
        assert!(!pk.x.contains('='));
    }

    #[test]
    fn uuid_v4_shape() {
        let u = random_uuid_v4();
        let parts: Vec<&str> = u.split('-').collect();
        assert_eq!(parts.len(), 5);
        assert_eq!(parts[0].len(), 8);
        assert_eq!(parts[3].len(), 4);
        assert_eq!(parts[4].len(), 12);
        assert_eq!(&parts[2][0..1], "4"); // version nibble
    }
}
