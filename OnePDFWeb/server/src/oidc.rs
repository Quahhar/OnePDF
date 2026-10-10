//! Signing in with a TensorActivity account, from the server's side.
//!
//! The authorization-code flow with PKCE, as a confidential client: the code
//! the browser brings back is exchanged here, with this server's secret, and
//! the tokens never reach the browser. The person's session is this server's
//! own (store.rs), named by an `HttpOnly` cookie a page's scripts cannot read.
//!
//! Why the server and not the page, when the page did it alone until
//! 2026-10-02: once files are kept, something has to know who is asking for
//! them on every request. A page holding a token would hold a credential Base
//! accepts (TensorActivity's 08-implementation-log.md §17.6), readable by
//! every script on tensoractivity.com, and could not renew it, because the
//! provider is another origin. A session cookie has neither problem.
//!
//! No token is kept past the sign-in. The ID token is read for who signed in
//! and then dropped; the access token is never used.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
pub enum OidcError {
    #[error("the provider could not be reached: {0}")]
    Unreachable(String),
    #[error("the provider answered {0}")]
    Refused(u16),
    #[error("the provider's answer was not what OpenID Connect describes: {0}")]
    Malformed(&'static str),
    #[error("the ID token does not name this sign-in: {0}")]
    WrongToken(&'static str),
}

/// The provider's addresses, from its discovery document.
#[derive(Debug, Clone, Deserialize)]
pub struct Provider {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    #[serde(default)]
    pub end_session_endpoint: Option<String>,
}

impl Provider {
    /// Fetched once at start. A server that cannot find its provider cannot
    /// sign anybody in, and should say so at start rather than at the first
    /// sign-in — the rule Base follows for the same reason.
    pub async fn discover(http: &reqwest::Client, issuer: &str) -> Result<Self, OidcError> {
        let response = http
            .get(format!("{issuer}/.well-known/openid-configuration"))
            .send()
            .await
            .map_err(|e| OidcError::Unreachable(e.to_string()))?;
        if !response.status().is_success() {
            return Err(OidcError::Refused(response.status().as_u16()));
        }
        let provider: Self = response.json().await.map_err(|_| OidcError::Malformed("discovery document"))?;
        // OpenID Connect Discovery §4.3: a document naming another issuer is
        // not this issuer's, whatever URL it came from.
        if provider.issuer != issuer {
            return Err(OidcError::Malformed("the discovery document names another issuer"));
        }
        Ok(provider)
    }
}

/// A sign-in being started: what goes to the provider, and what stays here.
pub struct Started {
    pub state: String,
    pub verifier: String,
    pub nonce: String,
}

pub fn random_token(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    rand::rng().fill_bytes(&mut buffer);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buffer)
}

pub fn start() -> Started {
    Started {
        state: random_token(16),
        verifier: random_token(32),
        nonce: random_token(16),
    }
}

/// The authorize address. Who the person is, and nothing more: OnePDF calls
/// no service as them.
///
/// `silent` asks with `prompt=none`: the provider answers at once, with a code
/// if the person is signed in to TensorActivity and it can tell which account,
/// and with an error (`login_required`, `interaction_required`) if it would
/// need to ask them anything. Nothing is shown either way.
pub fn authorize_url(provider: &Provider, client_id: &str, redirect: &str, started: &Started, silent: bool) -> String {
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(started.verifier.as_bytes()));
    let query = [
        ("client_id", client_id),
        ("response_type", "code"),
        ("redirect_uri", redirect),
        ("scope", "openid profile email"),
        ("state", &started.state),
        ("nonce", &started.nonce),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
    ];
    let mut url = format!("{}?{}", provider.authorization_endpoint, encode_query(&query));
    if silent {
        url.push_str("&prompt=none");
    }
    url
}

/// The provider's sign-out, ending the session there too, and returning to
/// the app. No `id_token_hint`: none is kept, so every TensorActivity session
/// in the browser ends, which is the safe side (07-product-onboarding.md §8.4).
pub fn end_session_url(provider: &Provider, client_id: &str, signed_out: &str) -> Option<String> {
    let endpoint = provider.end_session_endpoint.as_deref()?;
    let query = [
        ("client_id", client_id),
        ("post_logout_redirect_uri", signed_out),
        ("state", "signed-out"),
    ];
    Some(format!("{endpoint}?{}", encode_query(&query)))
}

/// Who signed in.
#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    /// The provider's subject: the account, as Base names it.
    pub subject: String,
    pub name: String,
    pub given_name: String,
    pub email: String,
    /// When the password was last typed, seconds since the epoch.
    pub auth_time: i64,
}

#[derive(Deserialize)]
struct TokenResponse {
    id_token: Option<String>,
}

/// Exchanges the code for the ID token, and reads who it names.
pub async fn redeem(
    http: &reqwest::Client,
    provider: &Provider,
    client_id: &str,
    client_secret: &str,
    redirect: &str,
    code: &str,
    started: &Started,
) -> Result<Person, OidcError> {
    let response = http
        .post(&provider.token_endpoint)
        // client_secret_basic: RFC 6749 §2.3.1 form-encodes both halves first.
        .basic_auth(encode_component(client_id), Some(encode_component(client_secret)))
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect),
            ("code_verifier", &started.verifier),
        ])
        .send()
        .await
        .map_err(|e| OidcError::Unreachable(e.to_string()))?;
    if !response.status().is_success() {
        return Err(OidcError::Refused(response.status().as_u16()));
    }
    let tokens: TokenResponse = response.json().await.map_err(|_| OidcError::Malformed("token response"))?;
    let id_token = tokens.id_token.ok_or(OidcError::Malformed("no ID token"))?;
    person_from_id_token(&id_token, &provider.issuer, client_id, &started.nonce, unix_now())
}

/// Reads an ID token's claims and checks they belong to this sign-in.
///
/// The signature is not checked, and need not be: the token came straight
/// from the provider's token endpoint, over TLS, in answer to this server's
/// own authenticated request. OpenID Connect Core §3.1.3.7, item 6, allows
/// exactly that in place of validating the signature. What is checked is that
/// it is this provider's, for this client, for this sign-in, and current.
pub fn person_from_id_token(token: &str, issuer: &str, client_id: &str, nonce: &str, now: i64) -> Result<Person, OidcError> {
    #[derive(Deserialize)]
    struct Claims {
        iss: String,
        aud: Audience,
        #[serde(default)]
        azp: Option<String>,
        sub: String,
        exp: i64,
        #[serde(default)]
        nonce: Option<String>,
        #[serde(default)]
        auth_time: Option<i64>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        given_name: Option<String>,
        #[serde(default)]
        family_name: Option<String>,
        #[serde(default)]
        preferred_username: Option<String>,
        #[serde(default)]
        email: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Audience {
        One(String),
        Many(Vec<String>),
    }

    let payload = token.split('.').nth(1).ok_or(OidcError::Malformed("an ID token is three parts"))?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .map_err(|_| OidcError::Malformed("ID token payload"))?;
    let claims: Claims = serde_json::from_slice(&bytes).map_err(|_| OidcError::Malformed("ID token claims"))?;

    if claims.iss != issuer {
        return Err(OidcError::WrongToken("another issuer"));
    }
    let audiences = match claims.aud {
        Audience::One(one) => vec![one],
        Audience::Many(many) => many,
    };
    if !audiences.iter().any(|a| a == client_id) {
        return Err(OidcError::WrongToken("another client"));
    }
    // Core §3.1.3.7, items 4 and 5: with several audiences, the party it was
    // issued to is named, and must be this one.
    if audiences.len() > 1 && claims.azp.as_deref().is_some_and(|azp| azp != client_id) {
        return Err(OidcError::WrongToken("issued to another client"));
    }
    if claims.nonce.as_deref() != Some(nonce) {
        return Err(OidcError::WrongToken("another sign-in"));
    }
    if claims.exp <= now {
        return Err(OidcError::WrongToken("expired"));
    }
    let subject = claims.sub.trim().to_owned();
    if subject.is_empty() {
        return Err(OidcError::WrongToken("no subject"));
    }

    let clean = |value: Option<String>| value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let given_name = clean(claims.given_name);
    let email = clean(claims.email).unwrap_or_default();
    let name = clean(claims.name)
        .or_else(|| {
            let joined = [given_name.clone(), clean(claims.family_name)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            (!joined.is_empty()).then_some(joined)
        })
        .or_else(|| clean(claims.preferred_username))
        .unwrap_or_else(|| email.clone());
    let given_name = given_name.unwrap_or_else(|| name.split_whitespace().next().unwrap_or_default().to_owned());

    Ok(Person {
        subject,
        name,
        given_name,
        email,
        auth_time: claims.auth_time.unwrap_or(now),
    })
}

pub fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs() as i64
}

/// `encodeURIComponent`, as browsers do it: what the cookie and the query
/// strings here use.
pub fn encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn encode_query(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode_component(k), encode_component(v)))
        .collect::<Vec<_>>()
        .join("&")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISSUER: &str = "https://accounts.example";
    const CLIENT: &str = "393367170249195523";
    const NOW: i64 = 1_800_000_000;

    fn token(claims: serde_json::Value) -> String {
        let part = |v: &serde_json::Value| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v.to_string());
        format!("{}.{}.sig", part(&serde_json::json!({"alg":"RS256"})), part(&claims))
    }

    fn good() -> serde_json::Value {
        serde_json::json!({
            "iss": ISSUER, "aud": ["389017375900499972", CLIENT, "389017373887168516"], "azp": CLIENT,
            "sub": "393000000000000001", "exp": NOW + 900, "nonce": "n", "auth_time": NOW - 60,
            "name": "Ọlá Adébáyọ̀", "given_name": "Ọlá", "email": "ola@example.com"
        })
    }

    #[test]
    fn reads_who_signed_in() {
        let person = person_from_id_token(&token(good()), ISSUER, CLIENT, "n", NOW).unwrap();
        assert_eq!(
            person,
            Person {
                subject: "393000000000000001".into(),
                name: "Ọlá Adébáyọ̀".into(),
                given_name: "Ọlá".into(),
                email: "ola@example.com".into(),
                auth_time: NOW - 60
            }
        );
    }

    #[test]
    fn refuses_a_token_that_is_not_this_sign_ins() {
        let with = |key: &str, value: serde_json::Value| {
            let mut claims = good();
            claims[key] = value;
            person_from_id_token(&token(claims), ISSUER, CLIENT, "n", NOW)
        };
        assert!(with("iss", "https://elsewhere.example".into()).is_err());
        assert!(with("aud", serde_json::json!(["389017375900499972"])).is_err());
        assert!(with("azp", "389017375900499972".into()).is_err());
        assert!(with("nonce", "other".into()).is_err());
        assert!(with("exp", (NOW - 1).into()).is_err());
        assert!(with("sub", " ".into()).is_err());
    }

    #[test]
    fn the_authorize_address_carries_pkce_and_asks_only_who() {
        let provider = Provider {
            issuer: ISSUER.into(),
            authorization_endpoint: format!("{ISSUER}/oauth/v2/authorize"),
            token_endpoint: format!("{ISSUER}/oauth/v2/token"),
            end_session_endpoint: None,
        };
        let started = start();
        let url = authorize_url(&provider, CLIENT, "https://site.example/onepdf/api/auth/callback", &started, false);
        assert!(url.contains("code_challenge_method=S256"));
        assert!(!url.contains("prompt="), "an ordinary sign-in lets the provider ask");
        assert!(authorize_url(&provider, CLIENT, "https://x/cb", &started, true).ends_with("&prompt=none"));
        assert!(url.contains("scope=openid%20profile%20email&"));
        assert!(url.contains("redirect_uri=https%3A%2F%2Fsite.example%2Fonepdf%2Fapi%2Fauth%2Fcallback"));
        assert!(!url.contains(&started.verifier), "the verifier stays on the server");
    }

    #[test]
    fn encodes_like_a_browser() {
        assert_eq!(encode_component("Ọlá"), "%E1%BB%8Cl%C3%A1");
        assert_eq!(encode_component("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
    }
}
