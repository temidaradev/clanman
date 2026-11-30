//! Clerk sign-in ("Sign in with Google/GitHub/…") for the device-approval page.
//!
//! Enabled when `CLERK_PUBLISHABLE_KEY` is set. The approval page loads Clerk's
//! browser SDK from your instance's Frontend API, the user signs in with whatever
//! providers you enabled in the Clerk dashboard, and the page posts the Clerk
//! session token (a short-lived RS256 JWT) to `/oauth/approve-clerk`. We verify
//! it against the instance's JWKS, then mint our own long-lived device token, so
//! daemons and apps never deal with Clerk directly.
//!
//! Optional `CLERK_SECRET_KEY` lets us read the user's email and name from the
//! Clerk Backend API. Without it, the account is identified by the Clerk user id.

use anyhow::{Context, Result, anyhow};
use base64::Engine;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;
use std::sync::RwLock;
use std::time::{Duration, Instant};

pub struct ClerkConfig {
    pub publishable_key: String,
    /// Frontend API host, e.g. `happy-cat-12.clerk.accounts.dev`.
    pub frontend_api: String,
    secret_key: Option<String>,
    http: reqwest::Client,
    jwks: RwLock<Option<(Jwks, Instant)>>,
}

#[derive(Clone, Deserialize)]
struct Jwks {
    keys: Vec<Jwk>,
}

#[derive(Clone, Deserialize)]
struct Jwk {
    kid: Option<String>,
    n: String,
    e: String,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
}

/// Verified Clerk identity.
pub struct ClerkUser {
    pub id: String,
    pub email: Option<String>,
    pub name: Option<String>,
}

impl ClerkConfig {
    /// Read `CLERK_PUBLISHABLE_KEY` (+ optional `CLERK_SECRET_KEY`) from the env.
    pub fn from_env() -> Option<Self> {
        let publishable_key = std::env::var("CLERK_PUBLISHABLE_KEY")
            .ok()?
            .trim()
            .to_string();
        let frontend_api = std::env::var("CLERK_FRONTEND_API")
            .ok()
            .or_else(|| frontend_api_from_publishable_key(&publishable_key))?;
        Some(Self {
            publishable_key,
            frontend_api: frontend_api
                .trim_end_matches('/')
                .trim_start_matches("https://")
                .to_string(),
            secret_key: std::env::var("CLERK_SECRET_KEY")
                .ok()
                .filter(|s| !s.trim().is_empty()),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(8))
                .build()
                .ok()?,
            jwks: RwLock::new(None),
        })
    }

    fn issuer(&self) -> String {
        format!("https://{}", self.frontend_api)
    }

    async fn jwks(&self, force: bool) -> Result<Jwks> {
        if !force
            && let Some((jwks, at)) = self.jwks.read().unwrap().as_ref()
            && at.elapsed() < Duration::from_secs(3600)
        {
            return Ok(jwks.clone());
        }
        let jwks: Jwks = self
            .http
            .get(format!("{}/.well-known/jwks.json", self.issuer()))
            .send()
            .await
            .context("fetching Clerk JWKS")?
            .error_for_status()?
            .json()
            .await?;
        *self.jwks.write().unwrap() = Some((jwks.clone(), Instant::now()));
        Ok(jwks)
    }

    /// Verify a Clerk session token and return who it belongs to.
    pub async fn verify(&self, token: &str) -> Result<ClerkUser> {
        let header = decode_header(token).context("malformed Clerk token")?;
        let kid = header.kid.clone();
        let find = |jwks: &Jwks| {
            jwks.keys
                .iter()
                .find(|k| kid.is_none() || k.kid == kid)
                .cloned()
        };
        // Refetch once on an unknown key id (Clerk rotated its signing key).
        let key = match find(&self.jwks(false).await?) {
            Some(k) => k,
            None => find(&self.jwks(true).await?).ok_or_else(|| anyhow!("unknown signing key"))?,
        };
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_issuer(&[self.issuer()]);
        validation.leeway = 30;
        let data = decode::<Claims>(
            token,
            &DecodingKey::from_rsa_components(&key.n, &key.e)?,
            &validation,
        )
        .context("Clerk token failed verification")?;

        let (email, name) = self.profile(&data.claims.sub).await.unwrap_or((None, None));
        Ok(ClerkUser {
            id: data.claims.sub,
            email,
            name,
        })
    }

    /// Email + display name from the Clerk Backend API (needs the secret key).
    async fn profile(&self, user_id: &str) -> Result<(Option<String>, Option<String>)> {
        let Some(secret) = &self.secret_key else {
            return Ok((None, None));
        };
        let user: serde_json::Value = self
            .http
            .get(format!("https://api.clerk.com/v1/users/{user_id}"))
            .bearer_auth(secret)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let primary = user
            .get("primary_email_address_id")
            .and_then(|v| v.as_str());
        let email = user
            .get("email_addresses")
            .and_then(|a| a.as_array())
            .and_then(|list| {
                list.iter()
                    .find(|e| e.get("id").and_then(|v| v.as_str()) == primary)
                    .or_else(|| list.first())
            })
            .and_then(|e| e.get("email_address"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let first = user
            .get("first_name")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let last = user.get("last_name").and_then(|v| v.as_str()).unwrap_or("");
        let full = format!("{first} {last}").trim().to_string();
        let name = (!full.is_empty()).then_some(full).or_else(|| {
            user.get("username")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        });
        Ok((email, name))
    }
}

/// `pk_test_<base64("happy-cat-12.clerk.accounts.dev$")>` → the Frontend API host.
fn frontend_api_from_publishable_key(pk: &str) -> Option<String> {
    let encoded = pk
        .strip_prefix("pk_test_")
        .or_else(|| pk.strip_prefix("pk_live_"))?;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(encoded))
        .ok()?;
    let host = String::from_utf8(decoded).ok()?;
    let host = host.trim_end_matches('$').to_string();
    (!host.is_empty()).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::frontend_api_from_publishable_key;
    use base64::Engine;

    #[test]
    fn decodes_publishable_key() {
        let enc =
            base64::engine::general_purpose::STANDARD.encode("happy-cat-12.clerk.accounts.dev$");
        assert_eq!(
            frontend_api_from_publishable_key(&format!("pk_test_{enc}")).as_deref(),
            Some("happy-cat-12.clerk.accounts.dev")
        );
        assert!(frontend_api_from_publishable_key("sk_test_nope").is_none());
    }
}
