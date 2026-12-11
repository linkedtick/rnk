//! Microsoft / Xbox / Minecraft authentication in pure Rust.
//!
//! The complete real chain, no mocking:
//!
//! 1. **Microsoft OAuth2 device-code flow** (`login.microsoftonline.com`) —
//!    scopes `XboxLive.signin offline_access` (refresh token included).
//! 2. **Xbox Live user token** (`user.auth.xboxlive.com`, RPS ticket).
//! 3. **XSTS authorization** (`xsts.auth.xboxlive.com`, sandbox RETAIL,
//!    relying party `rp://api.minecraftservices.com/`).
//! 4. **Minecraft services login** (`api.minecraftservices.com/authentication/login_with_xbox`).
//! 5. **Minecraft profile + entitlements** (real gamertag, UUID, ownership).
//! 6. **Bedrock session chain** (`multiplayer.minecraft.net/authentication`
//!    with a fresh P-384 identity key) — the JWT chain a Bedrock `Login`
//!    packet carries when joining an authenticated server.
//!
//! Tokens are refreshed silently from the stored refresh token; the whole
//! account file is encrypted at rest (AES-256-GCM) with a per-install key
//! kept in app-private storage. Tokens are never logged.

mod flow;
mod manager;
mod store;

pub use flow::{
    build_chain_head, chain_request, device_code, entitlements, jwt_x5u, minecraft_login,
    minecraft_profile, poll_token, refresh_tokens, xbox_user_token, xsts_authorize, AuthError,
    ClientConfig, DeviceCode, Entitlement, McToken, PollOutcome, Profile, TokenSet, XblToken,
    XstsToken, CLIENT_ANDROID, RP_MC_SERVICES, RP_MULTIPLAYER,
};
pub use manager::{AuthManager, LoginHandle, LoginUpdate};
pub use store::{Account, AccountSummary, TokenBlob};

/// The identity chain is only good while our XSTS/MC tokens are alive;
/// request a fresh one when older than this.
pub const CHAIN_MAX_AGE_MS: u64 = 4 * 60 * 60 * 1000;

/// Game version reported in the `Client-Version` header of the session
/// request (must match `relay_engine::protocol::MINECRAFT_VERSION`).
pub const CLIENT_VERSION: &str = "1.26.66";
