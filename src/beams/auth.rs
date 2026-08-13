//! Authelia OIDC integration for Beams: JWKS-based token verification
//! (server side) and client_credentials token acquisition (client
//! side).
//!
//! Server: verifies the Bearer token on every /beams/* request
//! against Authelia's published public keys (JWKS), checking
//! signature, expiry, issuer, audience, and the corten-sync scope.
//! Client: fetches a fresh access token from Authelia before each
//! `corten beams sync` run (short-lived CLI process, so no token
//! caching complexity needed -- just get a new one each time).

use once_cell::sync::Lazy;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Deserialize)]
struct OidcDiscovery {
    jwks_uri: String,
    token_endpoint: String,
}

#[derive(Deserialize, Clone)]
struct Jwk {
    kid: String,
    n: String,
    e: String,
}

#[derive(Deserialize)]
struct JwksResponse {
    keys: Vec<Jwk>,
}

#[derive(Deserialize)]
struct Claims {
    exp: usize,
    #[serde(default)]
    aud: Vec<String>,
    #[serde(default)]
    scp: Vec<String>,
}

struct CachedJwks {
    keys: HashMap<String, Jwk>,
    fetched_at: Instant,
}

static JWKS_CACHE: Lazy<Mutex<HashMap<String, CachedJwks>>> = Lazy::new(|| Mutex::new(HashMap::new()));
const JWKS_TTL: Duration = Duration::from_secs(3600);

async fn discover(issuer: &str) -> Result<OidcDiscovery, String> {
    let url = format!("{}/.well-known/openid-configuration", issuer.trim_end_matches('/'));
    reqwest::get(&url)
        .await
        .map_err(|e| format!("OIDC discovery failed: {}", e))?
        .json::<OidcDiscovery>()
        .await
        .map_err(|e| format!("OIDC discovery response invalid: {}", e))
}

/// Get the JWK matching `kid`, using the cache if fresh, otherwise
/// re-fetching from Authelia's JWKS endpoint (also the fallback when
/// a kid isn't found -- covers key rotation).
async fn get_jwk(issuer: &str, kid: &str) -> Result<Jwk, String> {
    {
        let cache = JWKS_CACHE.lock().unwrap();
        if let Some(cached) = cache.get(issuer) {
            if cached.fetched_at.elapsed() < JWKS_TTL {
                if let Some(jwk) = cached.keys.get(kid) {
                    return Ok(jwk.clone());
                }
            }
        }
    }

    let discovery = discover(issuer).await?;
    let jwks: JwksResponse = reqwest::get(&discovery.jwks_uri)
        .await
        .map_err(|e| format!("JWKS fetch failed: {}", e))?
        .json()
        .await
        .map_err(|e| format!("JWKS response invalid: {}", e))?;

    let keys: HashMap<String, Jwk> = jwks.keys.into_iter().map(|k| (k.kid.clone(), k)).collect();
    let found = keys.get(kid).cloned();

    JWKS_CACHE.lock().unwrap().insert(
        issuer.to_string(),
        CachedJwks { keys, fetched_at: Instant::now() },
    );

    found.ok_or_else(|| format!("No matching key for kid '{}'", kid))
}

/// Verify a Bearer token: signature (against Authelia's JWKS),
/// expiry, issuer, audience, and that it carries the corten-sync
/// scope. Returns Ok(()) if valid, or a description of what failed.
pub async fn verify_token(token: &str, issuer: &str, audience: &str) -> Result<(), String> {
    if issuer.is_empty() || audience.is_empty() {
        return Err("Beams auth not configured (authelia_issuer/audience empty)".to_string());
    }

    let header = jsonwebtoken::decode_header(token).map_err(|e| format!("Invalid token header: {}", e))?;
    let kid = header.kid.ok_or("Token missing kid")?;
    let jwk = get_jwk(issuer, &kid).await?;

    let decoding_key = jsonwebtoken::DecodingKey::from_rsa_components(&jwk.n, &jwk.e)
        .map_err(|e| format!("Invalid key material: {}", e))?;

    let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::RS256);
    validation.set_audience(&[audience]);
    validation.set_issuer(&[issuer]);

    let data = jsonwebtoken::decode::<Claims>(token, &decoding_key, &validation)
        .map_err(|e| format!("Token verification failed: {}", e))?;

    if !data.claims.scp.iter().any(|s| s == "corten-sync") {
        return Err("Token missing corten-sync scope".to_string());
    }

    Ok(())
}

/// Request a fresh client_credentials access token from Authelia.
/// No caching -- `corten beams sync` is a short-lived CLI invocation,
/// so a fresh token per run is simpler than managing expiry.
pub async fn get_client_token(
    issuer: &str,
    client_id: &str,
    client_secret: &str,
    audience: &str,
) -> Result<String, String> {
    let discovery = discover(issuer).await?;
    let client = reqwest::Client::new();
    let resp = client
        .post(&discovery.token_endpoint)
        .basic_auth(client_id, Some(client_secret))
        .form(&[
            ("grant_type", "client_credentials"),
            ("scope", "corten-sync"),
            ("audience", audience),
        ])
        .send()
        .await
        .map_err(|e| format!("Token request failed: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Token request failed: HTTP {} - {}", status, body));
    }

    #[derive(Deserialize)]
    struct TokenResponse {
        access_token: String,
    }
    let token: TokenResponse = resp
        .json()
        .await
        .map_err(|e| format!("Token response invalid: {}", e))?;
    Ok(token.access_token)
}
