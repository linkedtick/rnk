//! Microsoft / Xbox authentication in pure Rust — the ProtoHax login,
//! restructured: no Minecraft-services steps at all (that endpoint rejects
//! third-party app registrations with HTTP 403).
//!
//! The complete real chain, no mocking:
//!
//! 1. **Microsoft OAuth2 device-code flow** (`login.microsoftonline.com`) —
//!    scopes `XboxLive.signin offline_access` (refresh token included).
//! 2. **Xbox identity** — either a P-256 proof-key device token + signed
//!    SISU authorize (ProtoHax/zuri), or the plain user-token RPS fallback,
//!    ending in an XSTS token for `https://multiplayer.minecraft.net/`.
//! 3. **Bedrock session chain** (`multiplayer.minecraft.net/authentication`
//!    with a fresh P-384 identity key) — the JWT chain a Bedrock `Login`
//!    packet carries; `extraData.displayName`/`identity` give the gamertag
//!    and UUID (same as ProtoHax reads them).
//!
//! Tokens are refreshed silently from the stored refresh token; the whole
//! account file is encrypted at rest (AES-256-GCM) with a per-install key
//! kept in app-private storage. Tokens are never logged.

mod flow;
mod manager;
mod store;
mod xbox;

pub use flow::{
    build_chain_head, chain_request, device_code, entitlements, jwt_x5u, minecraft_login,
    minecraft_profile, poll_token, refresh_tokens, xbox_user_token, xsts_authorize, AuthError,
    ClientConfig, DeviceCode, Entitlement, McToken, PollOutcome, Profile, TokenSet, XblToken,
    XstsToken, CLIENT_ANDROID, RP_MC_SERVICES, RP_MULTIPLAYER,
};
pub use flow::{parse_chain_identity, ChainIdentity};
pub use manager::{AuthManager, LoginHandle, LoginUpdate};
pub use xbox::fetch_xbox_identity;
pub use store::{Account, AccountSummary, TokenBlob};

/// The identity chain is only good while our XSTS/MC tokens are alive;
/// request a fresh one when older than this.
pub const CHAIN_MAX_AGE_MS: u64 = 4 * 60 * 60 * 1000;

/// Game version reported in the `Client-Version` header of the session
/// request (must match `relay_engine::protocol::MINECRAFT_VERSION`).
pub const CLIENT_VERSION: &str = "1.26.66.1";
