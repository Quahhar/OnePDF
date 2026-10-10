//! The server's HTTP surface. nginx mounts it at `/onepdf/api/` on
//! tensoractivity.com, so the page calls it same-origin, and strips that
//! prefix: these paths are what follows it.
//!
//! | | |
//! |---|---|
//! | `GET /auth/signin?back=` | Off to the provider to sign in, and back to `back` |
//! | `GET /auth/callback` | The provider's return: a session, and the cookies |
//! | `POST /auth/signout` | Ends the session; answers where to end the provider's |
//! | `GET /me` | Who is signed in, or 401 |
//! | `GET /usage` | OnePDF's share of their storage, from Base |
//! | `GET /files` | Their files |
//! | `PUT /files/{id}` | Saves a file: the PDF as the body, the rest in `OnePDF-Meta` |
//! | `PATCH /files/{id}` | Renames, stars, or marks it opened |
//! | `GET /files/{id}` | The PDF |
//! | `PUT`/`GET /files/{id}/thumbnail` | Its first page, small |
//! | `DELETE /files/{id}`, `DELETE /files` | One file, or all of them |
//!
//! **Whose files.** The account a request acts for comes from its session and
//! from nowhere else: no route takes an account, and every query is scoped to
//! the session's (store.rs). Another account's file is not forbidden, it is
//! not there — 404, the same as a file that never existed, so ids cannot be
//! probed either.
//!
//! **Requests from other sites.** The session cookie is `SameSite=Lax`, so
//! another site cannot send it with a POST, PUT, PATCH or DELETE. Every one
//! of those must also carry `X-OnePDF: 1`, which a page on another site can
//! only send after a CORS preflight this server never answers, and an
//! `Origin` of this site when the browser sends one. Three locks on one door,
//! because a forged DELETE would be the one request here that destroys
//! something.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{FromRequestParts, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use base64::Engine as _;
use bytes::Bytes;
use futures::StreamExt as _;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt as _;
use tokio::sync::Notify;

use crate::base::{Base, BaseError};
use crate::blobs::{self, Blobs};
use crate::config::Config;
use crate::crypto::{self, Decryptor, Encryptor, FileKey};
use crate::oidc::{self, Provider};
use crate::store::{self, FileMeta, Session, Store};

const SESSION_COOKIE: &str = "onepdf_session";
const SIGNIN_COOKIE: &str = "onepdf_signin";
/// The site's own "somebody is signed in" cookie, shared with the account page
/// on accounts.tensoractivity.com (TensorActivity's 08-implementation-log.md
/// §14.1). Set here on signing in, cleared on signing out; its absence means
/// the person signed out somewhere else, and this session ends with it.
const SITE_COOKIE: &str = "ta_signed_in";
/// The header every request that changes something must carry.
const WRITE_HEADER: &str = "x-onepdf";
/// What a file's metadata travels in, beside its bytes: base64url JSON.
const META_HEADER: &str = "onepdf-meta";
const MAX_THUMBNAIL: usize = 512 * 1024;
const THUMBNAIL_TYPES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

pub struct AppState {
    pub config: Config,
    pub store: Store,
    pub blobs: Blobs,
    pub base: Base,
    pub provider: Provider,
    pub http: reqwest::Client,
    /// One write at a time per account, so two uploads cannot both pass the
    /// quota check with room for only one.
    locks: std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Wakes the usage outbox as soon as there is something in it.
    pub outbox_wake: Notify,
}

impl AppState {
    pub fn new(config: Config, store: Store, blobs: Blobs, base: Base, provider: Provider, http: reqwest::Client) -> Self {
        Self {
            config,
            store,
            blobs,
            base,
            provider,
            http,
            locks: Default::default(),
            outbox_wake: Notify::new(),
        }
    }

    fn lock_for(&self, account: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.locks.lock().expect("the lock table is never poisoned");
        Arc::clone(locks.entry(account.to_owned()).or_default())
    }
}

type Shared = Arc<AppState>;

pub fn router(state: Shared) -> Router {
    Router::new()
        .route("/healthz", get(|| async { StatusCode::NO_CONTENT }))
        .route("/auth/signin", get(sign_in))
        .route("/auth/callback", get(callback))
        .route("/auth/signout", post(sign_out))
        .route("/me", get(me))
        .route("/usage", get(usage))
        .route("/files", get(list).delete(delete_all))
        .route("/files/{id}", put(save).get(download).patch(change).delete(delete_one))
        .route("/files/{id}/thumbnail", put(save_thumbnail).get(thumbnail))
        .layer(middleware::from_fn_with_state(Arc::clone(&state), only_from_this_site))
        // Bodies: a file is streamed as the raw body and limited by hand
        // (`save`), which axum's default limit does not apply to; everything
        // else — JSON, a thumbnail — keeps that default, 2 MB.
        .with_state(state)
}

// ------------------------------------------------------------------ errors --

#[derive(Debug)]
pub enum ApiError {
    Unauthenticated,
    NotFound,
    Forbidden,
    BadRequest(String),
    LengthRequired,
    TooLarge(String),
    /// No room in their OnePDF storage for this.
    Quota {
        remaining: i64,
    },
    /// No plan of theirs includes OnePDF storage.
    NoStorage,
    /// Base could not be asked; nothing was saved.
    Unavailable,
    Internal(String),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = match &self {
            Self::Unauthenticated => (StatusCode::UNAUTHORIZED, "signed_out", "You're not signed in.".to_owned()),
            Self::NotFound => (
                StatusCode::NOT_FOUND,
                "not_found",
                "There's no such file in your account.".to_owned(),
            ),
            Self::Forbidden => (
                StatusCode::FORBIDDEN,
                "forbidden",
                "That request didn't come from OnePDF.".to_owned(),
            ),
            Self::BadRequest(message) => (StatusCode::BAD_REQUEST, "bad_request", message.clone()),
            Self::LengthRequired => (
                StatusCode::LENGTH_REQUIRED,
                "length_required",
                "The file's size must be sent with it.".to_owned(),
            ),
            Self::TooLarge(message) => (StatusCode::PAYLOAD_TOO_LARGE, "too_large", message.clone()),
            Self::Quota { .. } => (
                StatusCode::INSUFFICIENT_STORAGE,
                "quota_exceeded",
                "Your OnePDF storage is full. Delete files from your account to make room.".to_owned(),
            ),
            Self::NoStorage => (
                StatusCode::INSUFFICIENT_STORAGE,
                "no_storage",
                "Your TensorActivity plan doesn't include OnePDF storage.".to_owned(),
            ),
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "Your account's storage can't be reached right now. The file is still on this device.".to_owned(),
            ),
            Self::Internal(cause) => {
                tracing::error!(%cause, "internal error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "Something went wrong saving to your account.".to_owned(),
                )
            }
        };
        let mut body = serde_json::json!({ "error": code, "message": message });
        if let Self::Quota { remaining } = self {
            body["remaining"] = remaining.max(0).into();
        }
        let mut response = (status, Json(body)).into_response();
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        Self::Internal(format!("database: {error}"))
    }
}

impl From<blobs::BlobError> for ApiError {
    fn from(error: blobs::BlobError) -> Self {
        Self::Internal(error.to_string())
    }
}

impl From<crypto::CryptoError> for ApiError {
    fn from(error: crypto::CryptoError) -> Self {
        Self::Internal(error.to_string())
    }
}

impl From<BaseError> for ApiError {
    fn from(error: BaseError) -> Self {
        if let BaseError::AccountDeleted = error {
            // Signed out, to the page, which then forgets the account's files
            // in this browser; the sweeper deletes them here (`forget_deleted`).
            return Self::Unauthenticated;
        }
        tracing::warn!(%error, "Base did not answer about usage");
        Self::Unavailable
    }
}

// ----------------------------------------------------------------- cookies --

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_owned())
}

struct CookieSpec<'a> {
    name: &'a str,
    value: &'a str,
    path: &'a str,
    domain: Option<&'a str>,
    http_only: bool,
    /// Seconds; zero clears it.
    max_age: i64,
}

fn set_cookie(config: &Config, spec: CookieSpec<'_>) -> HeaderValue {
    let mut text = format!(
        "{}={}; Path={}; SameSite=Lax; Max-Age={}",
        spec.name,
        spec.value,
        spec.path,
        spec.max_age.max(0)
    );
    if let Some(domain) = spec.domain {
        text.push_str(&format!("; Domain={domain}"));
    }
    if spec.http_only {
        text.push_str("; HttpOnly");
    }
    if config.secure_cookies() {
        text.push_str("; Secure");
    }
    HeaderValue::from_str(&text).expect("cookie values here are ASCII")
}

/// The site cookie, as the account page writes it: a first name, percent
/// encoded, or `-` for somebody without one.
fn site_cookie(config: &Config, given_name: &str, max_age: i64) -> HeaderValue {
    let first: String = given_name.chars().take(40).collect();
    let value = if first.trim().is_empty() {
        "-".to_owned()
    } else {
        oidc::encode_component(first.trim())
    };
    set_cookie(
        config,
        CookieSpec {
            name: SITE_COOKIE,
            value: &value,
            path: "/",
            domain: config.site_cookie_domain.as_deref(),
            http_only: false,
            max_age,
        },
    )
}

fn clear(config: &Config, name: &str, path: &str, domain: Option<&str>, http_only: bool) -> HeaderValue {
    set_cookie(
        config,
        CookieSpec {
            name,
            value: "",
            path,
            domain,
            http_only,
            max_age: 0,
        },
    )
}

// ------------------------------------------------- requests from this site --

async fn only_from_this_site(State(state): State<Shared>, request: Request, next: Next) -> Response {
    let safe = matches!(*request.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if !safe {
        let marked = request.headers().get(WRITE_HEADER).is_some_and(|v| v.as_bytes() == b"1");
        let origin_ok = request
            .headers()
            .get(header::ORIGIN)
            .is_none_or(|origin| origin.as_bytes() == state.config.public_origin.as_bytes());
        if !marked || !origin_ok {
            return ApiError::Forbidden.into_response();
        }
    }
    next.run(request).await
}

// ----------------------------------------------------------------- session --

/// The signed-in account a request acts for.
pub struct Signed {
    pub session: Session,
}

impl FromRequestParts<Shared> for Signed {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut axum::http::request::Parts, state: &Shared) -> Result<Self, Self::Rejection> {
        let id = cookie(&parts.headers, SESSION_COOKIE).ok_or(ApiError::Unauthenticated)?;
        // Signed out somewhere else: the account page, or deleting the account
        // there, takes the site cookie away. The session ends with it.
        if cookie(&parts.headers, SITE_COOKIE).is_none() {
            state.store.end_session(&id).await?;
            return Err(ApiError::Unauthenticated);
        }
        let session = state.store.session(&id, oidc::unix_now()).await?.ok_or(ApiError::Unauthenticated)?;
        Ok(Self { session })
    }
}

// ----------------------------------------------------------------- sign-in --

#[derive(Deserialize)]
struct SignInQuery {
    back: Option<String>,
    /// `1`: the person is signed in to TensorActivity already (the site's
    /// cookie says so), so ask the provider without showing anything.
    silent: Option<String>,
}

/// Where to return to after signing in: a page of the app, and nothing else.
/// Anything else — another site, `//evil.example`, a backslash some browser
/// reads as a slash — becomes the app's front page.
fn safe_back(config: &Config, back: Option<&str>) -> String {
    match back {
        Some(back)
            if back.starts_with(&config.app_path)
                && !back.starts_with("//")
                && !back.contains('\\')
                && back.len() <= 2000
                && !back.chars().any(char::is_control) =>
        {
            back.to_owned()
        }
        _ => config.app_path.clone(),
    }
}

fn with_param(back: &str, param: &str) -> String {
    let (path, hash) = back.split_once('#').map_or((back, None), |(p, h)| (p, Some(h)));
    let joiner = if path.contains('?') { '&' } else { '?' };
    match hash {
        Some(hash) => format!("{path}{joiner}{param}#{hash}"),
        None => format!("{path}{joiner}{param}"),
    }
}

fn redirect(to: &str, cookies: Vec<HeaderValue>) -> Response {
    let mut response = Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, to)
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::empty())
        .expect("a redirect is a valid response");
    for value in cookies {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

async fn sign_in(State(state): State<Shared>, Query(query): Query<SignInQuery>) -> Result<Response, ApiError> {
    let config = &state.config;
    let back = safe_back(config, query.back.as_deref());
    let silent = query.silent.as_deref() == Some("1");
    let started = oidc::start();
    state
        .store
        .begin_sign_in(&started.state, &started.verifier, &started.nonce, &back, silent, oidc::unix_now())
        .await?;
    let to = oidc::authorize_url(&state.provider, &config.client_id, &config.callback_url(), &started, silent);
    // Binds the return to this browser: a callback carrying a state this
    // browser did not start is refused, so nobody can sign somebody else in to
    // an account of their choosing by sending them a link.
    let binding = set_cookie(
        config,
        CookieSpec {
            name: SIGNIN_COOKIE,
            value: &started.state,
            path: &format!("{}auth/", config.api_path),
            domain: None,
            http_only: true,
            max_age: 600,
        },
    );
    Ok(redirect(&to, vec![binding]))
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

async fn callback(State(state): State<Shared>, headers: HeaderMap, Query(query): Query<CallbackQuery>) -> Result<Response, ApiError> {
    let config = &state.config;
    let now = oidc::unix_now();
    let unbind = clear(config, SIGNIN_COOKIE, &format!("{}auth/", config.api_path), None, true);
    let failed = |back: &str, cookies: Vec<HeaderValue>| redirect(&with_param(back, "signin=failed"), cookies);

    let Some(returned) = query.state.as_deref() else {
        return Ok(failed(&config.app_path, vec![unbind]));
    };
    if cookie(&headers, SIGNIN_COOKIE).as_deref() != Some(returned) {
        return Ok(failed(&config.app_path, vec![unbind]));
    }
    let Some(store::Pending {
        verifier,
        nonce,
        back,
        silent,
    }) = state.store.take_sign_in(returned, now).await?
    else {
        return Ok(failed(&config.app_path, vec![unbind]));
    };
    // A silent sign-in that did not work is nothing to report: the person
    // never asked for it, and "Sign in" is still there for them to press.
    let failed = |back: &str, cookies: Vec<HeaderValue>| if silent { redirect(back, cookies) } else { failed(back, cookies) };
    if let Some(error) = query.error.as_deref() {
        // Pressing Cancel is not a failure to apologise for either.
        if error == "access_denied" || silent {
            return Ok(redirect(&back, vec![unbind]));
        }
        tracing::warn!(%error, "the provider refused a sign-in");
        return Ok(failed(&back, vec![unbind]));
    }
    let Some(code) = query.code.as_deref() else {
        return Ok(failed(&back, vec![unbind]));
    };

    let started = oidc::Started {
        state: returned.to_owned(),
        verifier,
        nonce,
    };
    let person = match oidc::redeem(
        &state.http,
        &state.provider,
        &config.client_id,
        &config.client_secret,
        &config.callback_url(),
        code,
        &started,
    )
    .await
    {
        Ok(person) => person,
        Err(error) => {
            tracing::warn!(%error, "a sign-in could not be completed");
            return Ok(failed(&back, vec![unbind]));
        }
    };

    // No longer than the provider would let the password stand.
    let expires_at = person.auth_time + config.sign_in_lifetime.as_secs() as i64;
    if expires_at <= now {
        return Ok(failed(&back, vec![unbind]));
    }
    let id = oidc::random_token(32);
    let session = Session {
        account: person.subject.clone(),
        name: person.name.clone(),
        given_name: person.given_name.clone(),
        email: person.email.clone(),
        expires_at,
    };
    state.store.create_session(&id, &session, now).await?;
    tracing::info!(account = %store::account_digest(&person.subject), "signed in");

    let max_age = expires_at - now;
    let session_cookie = set_cookie(
        config,
        CookieSpec {
            name: SESSION_COOKIE,
            value: &id,
            path: &config.app_path,
            domain: None,
            http_only: true,
            max_age,
        },
    );
    Ok(redirect(
        &back,
        vec![unbind, session_cookie, site_cookie(config, &person.given_name, max_age)],
    ))
}

async fn sign_out(State(state): State<Shared>, headers: HeaderMap) -> Result<Response, ApiError> {
    let config = &state.config;
    if let Some(id) = cookie(&headers, SESSION_COOKIE) {
        state.store.end_session(&id).await?;
    }
    let end_session = oidc::end_session_url(&state.provider, &config.client_id, &config.signed_out_url());
    let mut response = Json(serde_json::json!({ "endSession": end_session })).into_response();
    let cookies = [
        clear(config, SESSION_COOKIE, &config.app_path, None, true),
        clear(config, SITE_COOKIE, "/", config.site_cookie_domain.as_deref(), false),
    ];
    for value in cookies {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

async fn me(signed: Signed) -> Response {
    let s = signed.session;
    let mut response = Json(serde_json::json!({
        "id": s.account,
        "name": s.name,
        "givenName": s.given_name,
        "email": s.email,
        "until": s.expires_at * 1000,
    }))
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

// ------------------------------------------------------------------- usage --

/// OnePDF's share as Base sees it, with what is still on its way to Base.
async fn current_allowance(state: &AppState, account: &str) -> Result<crate::base::Allowance, ApiError> {
    let mut allowance = state.base.allowance(account).await?;
    let unrecorded = state.store.unrecorded(account).await?;
    allowance.used += unrecorded;
    allowance.remaining = allowance.remaining.map(|r| r - unrecorded);
    Ok(allowance)
}

async fn usage(State(state): State<Shared>, signed: Signed) -> Result<Response, ApiError> {
    let allowance = current_allowance(&state, &signed.session.account).await?;
    let mut response = Json(allowance).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

// ------------------------------------------------------------------- files --

/// A file id, as the browser makes them: letters, digits, `-` and `_`.
fn valid_id(id: &str) -> Result<(), ApiError> {
    if !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        Ok(())
    } else {
        Err(ApiError::NotFound)
    }
}

async fn list(State(state): State<Shared>, signed: Signed) -> Result<Response, ApiError> {
    let files = state.store.list(&signed.session.account).await?;
    let mut response = Json(serde_json::json!({ "files": files })).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IncomingMeta {
    name: String,
    pages: i64,
    #[serde(default)]
    starred: bool,
    #[serde(default)]
    scanned: bool,
    #[serde(default)]
    signed: bool,
    hash: String,
    opened_at: i64,
}

fn read_meta(headers: &HeaderMap) -> Result<IncomingMeta, ApiError> {
    let bad = || ApiError::BadRequest("The file's details are missing or malformed.".into());
    let encoded = headers.get(META_HEADER).and_then(|v| v.to_str().ok()).ok_or_else(bad)?;
    let json = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(encoded.trim_end_matches('='))
        .map_err(|_| bad())?;
    let meta: IncomingMeta = serde_json::from_slice(&json).map_err(|_| bad())?;
    let name = meta.name.trim();
    if name.is_empty() || name.chars().count() > 255 || name.chars().any(char::is_control) {
        return Err(ApiError::BadRequest("A file name must be 1 to 255 characters.".into()));
    }
    if !(0..=100_000).contains(&meta.pages) {
        return Err(bad());
    }
    if meta.hash.len() != 64 || !meta.hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    Ok(meta)
}

fn key_context(account: &str, id: &str, blob_key: &str) -> String {
    format!("onepdf/file/v1|{account}|{id}|{blob_key}")
}

fn thumbnail_context(account: &str, id: &str) -> String {
    format!("onepdf/thumbnail/v1|{account}|{id}")
}

/// Saves a file: new, or a new version of one already here.
async fn save(
    State(state): State<Shared>,
    signed: Signed,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, ApiError> {
    valid_id(&id).map_err(|_| ApiError::BadRequest("That file id is not one OnePDF makes.".into()))?;
    let account = signed.session.account;
    let incoming = read_meta(&headers)?;
    let declared: u64 = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .ok_or(ApiError::LengthRequired)?;
    let max = state.config.max_file_bytes;
    if declared > max {
        return Err(ApiError::TooLarge(format!(
            "Files up to {} MB can be saved to your account.",
            max / 1_000_000
        )));
    }

    let lock = state.lock_for(&account);
    let _one_at_a_time = lock.lock().await;

    // Room for what this adds: a replaced file gives back what it used.
    let old_size = state.store.size_of(&account, &id).await?.unwrap_or(0);
    let delta = declared as i64 - old_size;
    if delta > 0 {
        let allowance = current_allowance(&state, &account).await?;
        let remaining = allowance.remaining.ok_or(ApiError::NoStorage)?;
        if delta > remaining {
            return Err(ApiError::Quota { remaining });
        }
    }

    let now = oidc::unix_now();
    let blob_key = blobs::new_key(&store::account_digest(&account), &id);
    state.store.note_loose_blob(&blob_key, now).await?;
    let key = FileKey::generate();
    let (mut encryptor, header_bytes) = Encryptor::new(&key);
    let mut writer = state.blobs.create(&blob_key).await?;

    let written = async {
        writer.write(&header_bytes).await?;
        let mut hasher = Sha256::new();
        let mut received: u64 = 0;
        let mut stream = body.into_data_stream();
        while let Some(piece) = stream.next().await {
            let piece = piece.map_err(|_| ApiError::BadRequest("The upload was interrupted.".into()))?;
            received += piece.len() as u64;
            if received > declared {
                return Err(ApiError::BadRequest("The file was longer than its declared size.".into()));
            }
            hasher.update(&piece);
            let sealed = encryptor.push(&piece);
            if !sealed.is_empty() {
                writer.write(&sealed).await?;
            }
        }
        if received != declared {
            return Err(ApiError::BadRequest("The upload was interrupted.".into()));
        }
        let digest: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if !digest.eq_ignore_ascii_case(&incoming.hash) {
            return Err(ApiError::BadRequest("The file arrived damaged. Nothing was saved.".into()));
        }
        writer.write(&encryptor.finish()).await?;
        Ok::<_, ApiError>(())
    }
    .await;
    if let Err(error) = written {
        writer.abandon().await;
        return Err(error);
    }
    writer.finish().await?;

    let meta = FileMeta {
        id: id.clone(),
        name: incoming.name.trim().to_owned(),
        size: declared as i64,
        pages: incoming.pages,
        starred: incoming.starred,
        scanned: incoming.scanned,
        signed: incoming.signed,
        hash: incoming.hash.to_ascii_lowercase(),
        opened_at: incoming.opened_at,
        updated_at: now * 1000,
        has_thumbnail: false,
    };
    let wrapped = state.config.master_key.wrap(&key, &key_context(&account, &id, &blob_key));
    let usage_key = format!("onepdf:put:{}", uuid::Uuid::new_v4());
    let replaced = state.store.put(&account, &meta, &blob_key, &wrapped, &usage_key, now).await?;
    state.outbox_wake.notify_one();
    if let Some(old_blob) = replaced.old_blob {
        // Unreferenced since the commit. If this fails the sweeper retries.
        if state.blobs.delete(&old_blob).await.is_ok() {
            state.store.forget_loose_blob(&old_blob).await?;
        }
    }
    let saved = state.store.meta(&account, &id).await?.ok_or(ApiError::NotFound)?;
    Ok(Json(saved).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Change {
    name: Option<String>,
    starred: Option<bool>,
    opened_at: Option<i64>,
}

async fn change(
    State(state): State<Shared>,
    signed: Signed,
    Path(id): Path<String>,
    Json(change): Json<Change>,
) -> Result<StatusCode, ApiError> {
    valid_id(&id)?;
    let name = change.name.as_deref().map(str::trim);
    if let Some(name) = name
        && (name.is_empty() || name.chars().count() > 255 || name.chars().any(char::is_control))
    {
        return Err(ApiError::BadRequest("A file name must be 1 to 255 characters.".into()));
    }
    let found = state
        .store
        .update(
            &signed.session.account,
            &id,
            name,
            change.starred,
            change.opened_at,
            oidc::unix_now(),
        )
        .await?;
    if found {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::NotFound)
    }
}

async fn download(State(state): State<Shared>, signed: Signed, Path(id): Path<String>) -> Result<Response, ApiError> {
    valid_id(&id)?;
    let account = signed.session.account;
    let meta = state.store.meta(&account, &id).await?.ok_or(ApiError::NotFound)?;
    let contents = state.store.contents(&account, &id).await?.ok_or(ApiError::NotFound)?;
    let key = state
        .config
        .master_key
        .unwrap(&contents.wrapped_key, &key_context(&account, &id, &contents.blob_key))?;
    let mut blob = state.blobs.open(&contents.blob_key).await?;
    let mut header_bytes = [0u8; crypto::HEADER];
    blob.body
        .read_exact(&mut header_bytes)
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let decryptor = Decryptor::new(&key, &header_bytes, blob.len)?;

    // A chunk at a time, so a large file never sits in memory whole. A chunk
    // that fails to decrypt ends the response early, which the browser sees
    // as a failed download rather than a damaged file.
    let stream = futures::stream::try_unfold((blob.body, decryptor), |(mut body, mut decryptor)| async move {
        let Some(len) = decryptor.next_len() else { return Ok(None) };
        let mut chunk = vec![0u8; len];
        body.read_exact(&mut chunk).await?;
        let plain = decryptor
            .open(&chunk)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        Ok::<_, std::io::Error>(Some((Bytes::from(plain), (body, decryptor))))
    });

    let disposition = format!("attachment; filename*=UTF-8''{}", oidc::encode_component(&meta.name));
    Response::builder()
        .header(header::CONTENT_TYPE, "application/pdf")
        .header(header::CONTENT_LENGTH, contents.size)
        .header(header::CONTENT_DISPOSITION, disposition)
        .header(header::CACHE_CONTROL, "private, no-store")
        .header("x-content-type-options", "nosniff")
        .body(Body::from_stream(stream))
        .map_err(|e| ApiError::Internal(e.to_string()))
}

async fn save_thumbnail(
    State(state): State<Shared>,
    signed: Signed,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    valid_id(&id)?;
    let kind = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let Some(kind) = THUMBNAIL_TYPES.iter().find(|t| **t == kind) else {
        return Err(ApiError::BadRequest("A thumbnail is a PNG, JPEG or WebP picture.".into()));
    };
    if body.len() > MAX_THUMBNAIL {
        return Err(ApiError::TooLarge("A thumbnail is at most 512 KB.".into()));
    }
    let account = signed.session.account;
    // The type first, then the picture, sealed together.
    let mut plain = Vec::with_capacity(1 + kind.len() + body.len());
    plain.push(kind.len() as u8);
    plain.extend_from_slice(kind.as_bytes());
    plain.extend_from_slice(&body);
    let sealed = state.config.master_key.seal(&plain, &thumbnail_context(&account, &id));
    // Stored like a file's contents, under a key of its own, and noted loose
    // first: a crash before the row points at it leaves it for the sweeper.
    let now = oidc::unix_now();
    let key = blobs::new_key(&store::account_digest(&account), &id);
    state.store.note_loose_blob(&key, now).await?;
    state.blobs.put_small(&key, sealed).await?;
    match state.store.set_thumbnail(&account, &id, &key, now).await? {
        // The file went meanwhile: the new key stays loose, and is swept.
        None => Err(ApiError::NotFound),
        Some(replaced) => {
            if let Some(old) = replaced
                && state.blobs.delete(&old).await.is_ok()
            {
                state.store.forget_loose_blob(&old).await?;
            }
            Ok(StatusCode::NO_CONTENT)
        }
    }
}

async fn thumbnail(State(state): State<Shared>, signed: Signed, Path(id): Path<String>) -> Result<Response, ApiError> {
    valid_id(&id)?;
    let account = signed.session.account;
    let sealed = match state.store.thumbnail(&account, &id).await?.ok_or(ApiError::NotFound)? {
        store::Thumbnail::Stored(key) => state.blobs.read_small(&key).await?,
        store::Thumbnail::InDatabase(sealed) => sealed,
    };
    let plain = state.config.master_key.open(&sealed, &thumbnail_context(&account, &id))?;
    let kind_len = *plain.first().ok_or_else(|| ApiError::Internal("an empty thumbnail".into()))? as usize;
    let kind = std::str::from_utf8(plain.get(1..1 + kind_len).unwrap_or_default())
        .unwrap_or("application/octet-stream")
        .to_owned();
    let picture = plain.get(1 + kind_len..).unwrap_or_default().to_vec();
    Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header(header::CACHE_CONTROL, "private, no-cache")
        .header("x-content-type-options", "nosniff")
        .body(Body::from(picture))
        .map_err(|e| ApiError::Internal(e.to_string()))
}

async fn delete_one(State(state): State<Shared>, signed: Signed, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    valid_id(&id)?;
    let removed = remove(&state, &signed.session.account, Some(&id)).await?;
    if removed == 0 {
        Err(ApiError::NotFound)
    } else {
        Ok(StatusCode::NO_CONTENT)
    }
}

async fn delete_all(State(state): State<Shared>, signed: Signed) -> Result<StatusCode, ApiError> {
    remove(&state, &signed.session.account, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove(state: &AppState, account: &str, id: Option<&str>) -> Result<usize, ApiError> {
    let lock = state.lock_for(account);
    let _one_at_a_time = lock.lock().await;
    let usage_key = format!("onepdf:delete:{}", uuid::Uuid::new_v4());
    let blobs = state.store.delete(account, id, &usage_key, oidc::unix_now()).await?;
    state.outbox_wake.notify_one();
    for blob in &blobs {
        if state.blobs.delete(blob).await.is_ok() {
            state.store.forget_loose_blob(blob).await?;
        }
    }
    Ok(blobs.len())
}

// ------------------------------------------------------------ background --

/// Tells Base what it has not been told yet. Returns how many entries it
/// recorded; stops at the first failure, since the next would fail the same
/// way, and they are retried in order next time.
pub async fn flush_usage(state: &AppState) -> Result<usize, sqlx::Error> {
    let mut done = 0;
    for (key, account, delta) in state.store.outbox(100).await? {
        match state.base.record(&account, delta, &key).await {
            Ok(()) => {
                state.store.recorded(&key).await?;
                done += 1;
            }
            // The account was deleted: Base will never take this, and has
            // nothing left to count it against. Kept, it stood at the head of
            // the queue for good, and nobody's usage after it was recorded
            // again (TensorActivity's 08-implementation-log.md §22).
            Err(BaseError::AccountDeleted) => {
                state.store.recorded(&key).await?;
            }
            // Refused for something about this one entry (a 400, say): kept
            // for a later look, and the rest of the queue goes on.
            Err(BaseError::Refused(status)) if (400..500).contains(&status) && !matches!(status, 401 | 403 | 404 | 429) => {
                tracing::warn!(status, "Base refused one usage entry; it stays in the outbox");
                state.store.not_recorded(&key).await?;
            }
            Err(error) => {
                tracing::warn!(%error, "usage not recorded yet; will retry");
                state.store.not_recorded(&key).await?;
                break;
            }
        }
    }
    Ok(done)
}

/// Deletes everything kept for anybody who deleted their TensorActivity
/// account. Returns how many accounts that was.
///
/// Base sends no notice of a deletion, deliberately (its 02-api-contract.md
/// §8.2): this asks, about every account it keeps anything for, each time the
/// sweeper runs, so a deletion made while this server was down is found when
/// it is back. Until 2026-10-08 nothing here asked, and a deleted account's
/// files stayed, encrypted under keys this server holds, for good.
///
/// Costs one small request to Base per account per run. When that is too
/// many, the answer is a list of deletions since a time, from Base, not
/// asking less often.
pub async fn forget_deleted(state: &AppState) -> Result<usize, sqlx::Error> {
    let mut forgotten = 0;
    for account in state.store.accounts().await? {
        match state.base.account_deleted(&account).await {
            Ok(true) => {
                let lock = state.lock_for(&account);
                let _one_at_a_time = lock.lock().await;
                let blobs = state.store.forget_account(&account, oidc::unix_now()).await?;
                for blob in &blobs {
                    if state.blobs.delete(blob).await.is_ok() {
                        state.store.forget_loose_blob(blob).await?;
                    }
                }
                tracing::info!(
                    account = %crate::store::account_digest(&account),
                    files = blobs.len(),
                    "deleted what was kept for a deleted TensorActivity account"
                );
                forgotten += 1;
            }
            Ok(false) => {}
            // Base down, or too old to say: nothing is deleted on a guess, and
            // the next run asks again.
            Err(error) => {
                tracing::warn!(%error, "could not ask Base whether accounts were deleted");
                break;
            }
        }
    }
    Ok(forgotten)
}

/// Deletes blobs nothing refers to, left by a crash between writing a blob
/// and committing its row, or by a delete whose cleanup failed. Also clears
/// ended sessions and abandoned sign-ins (`Store::purge_expired`), and empties
/// the database's write-ahead log, so what was deleted is gone from the disk
/// within one run (`Store::compact`).
pub async fn sweep(state: &AppState, older_than: Duration) -> Result<usize, sqlx::Error> {
    state.store.purge_expired(oidc::unix_now()).await?;
    let before = oidc::unix_now() - older_than.as_secs() as i64;
    let mut swept = 0;
    for blob in state.store.loose_blobs(before).await? {
        if state.blobs.delete(&blob).await.is_ok() {
            state.store.forget_loose_blob(&blob).await?;
            swept += 1;
        }
    }
    state.store.compact().await?;
    Ok(swept)
}

pub fn spawn_background(state: Shared) {
    let outbox = Arc::clone(&state);
    tokio::spawn(async move {
        loop {
            if let Err(error) = flush_usage(&outbox).await {
                tracing::error!(%error, "the usage outbox could not be read");
            }
            // Woken by every write, and every 15 seconds regardless, which is
            // how a failed entry is retried after Base comes back.
            let _ = tokio::time::timeout(Duration::from_secs(15), outbox.outbox_wake.notified()).await;
        }
    });
    tokio::spawn(async move {
        loop {
            if let Err(error) = forget_deleted(&state).await {
                tracing::error!(%error, "deleted accounts could not be looked for");
            }
            if let Err(error) = sweep(&state, Duration::from_secs(600)).await {
                tracing::error!(%error, "the sweeper could not run");
            }
            tokio::time::sleep(Duration::from_secs(600)).await;
        }
    });
}
