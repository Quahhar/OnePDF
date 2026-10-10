//! The server end to end, against a stand-in for the identity provider and for
//! Base's usage ledger, both served on this machine for the length of a test.
//!
//! The stand-ins are deliberately small: what is under test is this server's
//! behaviour, and the real provider and the real Base are tested where they
//! live (the provider through OnePDF's `npm run test:signin`, Base through its
//! own suite).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use base64::Engine as _;
use http_body_util::BodyExt as _;
use sha2::{Digest, Sha256};
use tower::ServiceExt as _;

use onepdf_server::base::Base;
use onepdf_server::blobs::Blobs;
use onepdf_server::config::Config;
use onepdf_server::crypto::MasterKey;
use onepdf_server::oidc::Provider;
use onepdf_server::routes::{self, AppState};
use onepdf_server::store::Store;

const CLIENT: &str = "onepdf-client";
const CLIENT_SECRET: &str = "client-secret";
const USAGE_ID: &str = "onepdf-server";
const USAGE_SECRET: &str = "usage-secret";
const ORIGIN: &str = "https://site.example";

// ------------------------------------------------------------- stand-ins --

/// What the stand-in Base knows: each account's recorded usage, the keys it
/// has seen, and whether it is answering at all.
#[derive(Default)]
struct Ledger {
    used: HashMap<String, i64>,
    keys: HashSet<String>,
    allowance: i64,
    down: bool,
    /// Subjects whose TensorActivity account was deleted: Base answers 410
    /// about them (its 02-api-contract.md §8.2).
    deleted: HashSet<String>,
    /// A Base from before 2026-10-08, with no `/v1/internal/accounts` route.
    before_tombstones: bool,
}

#[derive(Clone)]
struct Fake {
    issuer: String,
    ledger: Arc<Mutex<Ledger>>,
}

fn basic(headers: &HeaderMap) -> Option<(String, String)> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?.strip_prefix("Basic ")?;
    let decoded = String::from_utf8(base64::engine::general_purpose::STANDARD.decode(value).ok()?).ok()?;
    let (id, secret) = decoded.split_once(':')?;
    Some((id.to_owned(), secret.to_owned()))
}

async fn token(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let who = basic(&headers).ok_or(StatusCode::UNAUTHORIZED)?;
    match form.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            if who != (CLIENT.to_owned(), CLIENT_SECRET.to_owned()) {
                return Err(StatusCode::UNAUTHORIZED);
            }
            // The stand-in's codes say whom they sign in, and for which nonce.
            let (subject, nonce) = form.get("code").and_then(|c| c.split_once('~')).ok_or(StatusCode::BAD_REQUEST)?;
            let now = onepdf_server::oidc::unix_now();
            let claims = serde_json::json!({
                "iss": fake.issuer, "aud": [CLIENT, "the-project"], "azp": CLIENT, "sub": subject,
                "exp": now + 900, "nonce": nonce, "auth_time": now - 10,
                "name": format!("Person {subject}"), "given_name": "Ọlá", "email": format!("{subject}@example.com"),
            });
            let part = |v: &serde_json::Value| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v.to_string());
            Ok(Json(serde_json::json!({
                "access_token": "a-person-token",
                "id_token": format!("{}.{}.signature", part(&serde_json::json!({"alg": "RS256"})), part(&claims)),
            })))
        }
        Some("client_credentials") => {
            if who != (USAGE_ID.to_owned(), USAGE_SECRET.to_owned()) {
                return Err(StatusCode::UNAUTHORIZED);
            }
            Ok(Json(serde_json::json!({ "access_token": "service-token", "expires_in": 900 })))
        }
        _ => Err(StatusCode::BAD_REQUEST),
    }
}

fn service_caller(fake: &Fake, headers: &HeaderMap) -> Result<(), StatusCode> {
    if fake.ledger.lock().unwrap().down {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    match headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        Some("Bearer service-token") => Ok(()),
        _ => Err(StatusCode::NOT_FOUND),
    }
}

async fn read_usage(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Path(subject): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    service_caller(&fake, &headers)?;
    let ledger = fake.ledger.lock().unwrap();
    if ledger.deleted.contains(&subject) {
        return Err(StatusCode::GONE);
    }
    let used = ledger.used.get(&subject).copied().unwrap_or(0);
    Ok(Json(serde_json::json!({
        "metric": "storage_bytes", "used": used, "allowance": ledger.allowance, "remaining": ledger.allowance - used, "pooled": false,
        "products": [
            { "product": "oblix", "used": 0, "allowance": 250, "remaining": 250 },
            { "product": "onepdf", "used": used, "allowance": ledger.allowance, "remaining": ledger.allowance - used },
        ]
    })))
}

async fn record_usage(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Json(entry): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    service_caller(&fake, &headers)?;
    assert_eq!(entry["product"], "onepdf");
    assert_eq!(entry["metric"], "storage_bytes");
    let mut ledger = fake.ledger.lock().unwrap();
    if ledger.deleted.contains(entry["account_subject"].as_str().unwrap()) {
        return Err(StatusCode::GONE);
    }
    let key = entry["idempotency_key"].as_str().unwrap().to_owned();
    let recorded = ledger.keys.insert(key);
    if recorded {
        *ledger
            .used
            .entry(entry["account_subject"].as_str().unwrap().to_owned())
            .or_default() += entry["delta"].as_i64().unwrap();
    }
    Ok(Json(serde_json::json!({ "recorded": recorded })))
}

async fn account_status(State(fake): State<Fake>, headers: HeaderMap, Path(subject): Path<String>) -> StatusCode {
    if let Err(status) = service_caller(&fake, &headers) {
        return status;
    }
    let ledger = fake.ledger.lock().unwrap();
    if ledger.before_tombstones {
        StatusCode::NOT_FOUND
    } else if ledger.deleted.contains(&subject) {
        StatusCode::GONE
    } else {
        StatusCode::NO_CONTENT
    }
}

struct World {
    app: Router,
    state: Arc<AppState>,
    ledger: Arc<Mutex<Ledger>>,
    data: tempfile::TempDir,
}

async fn world(allowance: i64) -> World {
    world_with(allowance, onepdf_server::config::Storage::Disk).await
}

async fn world_with(allowance: i64, storage: onepdf_server::config::Storage) -> World {
    // The server's own log, shown for a failing test: an internal error says
    // only "something went wrong" to its client, and why to the log.
    let _ = tracing_subscriber::fmt().with_test_writer().try_init();
    let ledger = Arc::new(Mutex::new(Ledger {
        allowance,
        ..Default::default()
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer = format!("http://{}", listener.local_addr().unwrap());
    let fake = Fake {
        issuer: issuer.clone(),
        ledger: Arc::clone(&ledger),
    };
    let stand_ins = Router::new()
        .route("/oauth/v2/token", post(token))
        .route("/v1/internal/usage", post(record_usage))
        .route("/v1/internal/usage/{subject}", get(read_usage))
        .route("/v1/internal/accounts/{subject}", get(account_status))
        .with_state(fake);
    tokio::spawn(async move { axum::serve(listener, stand_ins).await.unwrap() });

    let data = tempfile::tempdir().unwrap();
    let config = Config {
        bind: "127.0.0.1:0".parse().unwrap(),
        public_origin: ORIGIN.into(),
        app_path: "/onepdf/".into(),
        api_path: "/onepdf/api/".into(),
        issuer: issuer.clone(),
        client_id: CLIENT.into(),
        client_secret: CLIENT_SECRET.into(),
        usage_client_id: USAGE_ID.into(),
        usage_client_secret: USAGE_SECRET.into(),
        base_project_id: "the-project".into(),
        directory_url: issuer.clone(),
        data_dir: data.path().to_owned(),
        master_key: MasterKey::from_base64(&MasterKey::generate_base64()).unwrap(),
        max_file_bytes: 5_000_000,
        site_cookie_domain: Some("site.example".into()),
        sign_in_lifetime: std::time::Duration::from_secs(30 * 24 * 3600),
        storage,
    };
    let http = reqwest::Client::new();
    let provider = Provider {
        issuer: issuer.clone(),
        authorization_endpoint: format!("{issuer}/oauth/v2/authorize"),
        token_endpoint: format!("{issuer}/oauth/v2/token"),
        end_session_endpoint: Some(format!("{issuer}/oidc/v1/end_session")),
    };
    let store = Store::open(&data.path().join("onepdf.sqlite3")).await.unwrap();
    let blobs = Blobs::from_config(&config, http.clone()).await.unwrap();
    let base = Base::new(
        http.clone(),
        provider.token_endpoint.clone(),
        issuer,
        USAGE_ID.into(),
        USAGE_SECRET.into(),
        "the-project",
    );
    let state = Arc::new(AppState::new(config, store, blobs, base, provider, http));
    World {
        app: routes::router(Arc::clone(&state)),
        state,
        ledger,
        data,
    }
}

// --------------------------------------------------------------- helpers --

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap_or(serde_json::Value::Null)
    }

    fn location(&self) -> String {
        self.headers.get(header::LOCATION).unwrap().to_str().unwrap().to_owned()
    }

    fn cookies(&self) -> Vec<String> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .collect()
    }
}

async fn send(world: &World, request: Request<Body>) -> Answer {
    let response = world.app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.into_body().collect().await.unwrap().to_bytes().to_vec();
    Answer { status, headers, body }
}

fn query_param(url: &str, name: &str) -> String {
    let query = url.split_once('?').unwrap().1;
    let pair = query.split('&').find(|p| p.starts_with(&format!("{name}="))).unwrap();
    pair.split_once('=').unwrap().1.to_owned()
}

/// Signs `subject` in through the server's real flow, and returns the
/// `Cookie` header a browser would then send.
async fn sign_in(world: &World, subject: &str) -> String {
    let start = send(
        world,
        Request::get("/auth/signin?back=/onepdf/merge-pdf").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(start.status, StatusCode::SEE_OTHER);
    let to = start.location();
    assert!(to.contains("code_challenge_method=S256"), "PKCE: {to}");
    let state = query_param(&to, "state");
    let nonce = query_param(&to, "nonce");

    let back = send(
        world,
        Request::get(format!("/auth/callback?code={subject}~{nonce}&state={state}"))
            .header(header::COOKIE, format!("onepdf_signin={state}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(back.status, StatusCode::SEE_OTHER);
    assert_eq!(back.location(), "/onepdf/merge-pdf", "back where the sign-in started");
    let cookies = back.cookies();
    let session = cookies
        .iter()
        .find(|c| c.starts_with("onepdf_session=") && !c.starts_with("onepdf_session=;"))
        .expect("a session cookie");
    assert!(
        session.contains("HttpOnly") && session.contains("Secure") && session.contains("Path=/onepdf/"),
        "{session}"
    );
    let site = cookies.iter().find(|c| c.starts_with("ta_signed_in=")).expect("the site's cookie");
    assert!(
        site.contains("Domain=site.example") && site.contains("Path=/") && !site.contains("HttpOnly"),
        "{site}"
    );
    let value = |c: &String| c.split(';').next().unwrap().to_owned();
    format!("{}; {}", value(session), value(site))
}

fn pdf(text: &str, len: usize) -> Vec<u8> {
    let mut bytes = format!("%PDF-1.7\n% {text}\n").into_bytes();
    bytes.resize(len, b'x');
    bytes
}

fn meta(name: &str, bytes: &[u8]) -> String {
    let hash: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    let json = serde_json::json!({ "name": name, "pages": 1, "hash": hash, "openedAt": 1_790_000_000_000_i64 });
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json.to_string())
}

fn put_file(cookies: &str, id: &str, name: &str, bytes: &[u8]) -> Request<Body> {
    Request::put(format!("/files/{id}"))
        .header(header::COOKIE, cookies)
        .header("x-onepdf", "1")
        .header(header::ORIGIN, ORIGIN)
        .header("onepdf-meta", meta(name, bytes))
        .header(header::CONTENT_LENGTH, bytes.len())
        .body(Body::from(bytes.to_vec()))
        .unwrap()
}

fn get_with(cookies: &str, path: &str) -> Request<Body> {
    Request::get(path).header(header::COOKIE, cookies).body(Body::empty()).unwrap()
}

fn write_with(cookies: &str, method: &str, path: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::COOKIE, cookies)
        .header("x-onepdf", "1")
        .body(Body::empty())
        .unwrap()
}

// ----------------------------------------------------------------- tests --

#[tokio::test]
async fn signing_in_makes_a_session_that_says_who_it_is() {
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;

    let me = send(&world, get_with(&alice, "/me")).await;
    assert_eq!(me.status, StatusCode::OK);
    let me = me.json();
    assert_eq!(me["id"], "alice");
    assert_eq!(me["email"], "alice@example.com");
    assert_eq!(me["givenName"], "Ọlá");

    let nobody = send(&world, Request::get("/me").body(Body::empty()).unwrap()).await;
    assert_eq!(nobody.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn one_accounts_file_is_not_in_another_account() {
    // The owner's words: "if I have document.pdf in one account, logging in
    // [as another], document.pdf shouldn't be in the second account."
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    let bob = sign_in(&world, "bob").await;
    let document = pdf("alice's document", 3_000);
    let id = "2f1c0d6e-0000-4000-8000-000000000001";

    assert_eq!(
        send(&world, put_file(&alice, id, "document.pdf", &document)).await.status,
        StatusCode::OK
    );

    // Bob's list does not have it.
    let listed = send(&world, get_with(&bob, "/files")).await.json();
    assert_eq!(listed["files"], serde_json::json!([]), "bob sees none of alice's files");
    // Asked for by its id, it is not there: 404, as if it never existed.
    assert_eq!(
        send(&world, get_with(&bob, &format!("/files/{id}"))).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(&world, get_with(&bob, &format!("/files/{id}/thumbnail"))).await.status,
        StatusCode::NOT_FOUND
    );
    // Nor can he change it, or delete it, by naming it.
    assert_eq!(
        send(&world, write_with(&bob, "DELETE", &format!("/files/{id}"))).await.status,
        StatusCode::NOT_FOUND
    );
    // Saving a file of his own under the same id makes his own file, and
    // leaves hers exactly as it was.
    let his = pdf("bob's own", 1_000);
    assert_eq!(send(&world, put_file(&bob, id, "mine.pdf", &his)).await.status, StatusCode::OK);
    let hers = send(&world, get_with(&alice, &format!("/files/{id}"))).await;
    assert_eq!(hers.status, StatusCode::OK);
    assert_eq!(hers.body, document, "alice's file is untouched");
    let his_back = send(&world, get_with(&bob, &format!("/files/{id}"))).await;
    assert_eq!(his_back.body, his);
    // "Delete all my files" is Bob's files.
    assert_eq!(
        send(&world, write_with(&bob, "DELETE", "/files")).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(send(&world, get_with(&alice, &format!("/files/{id}"))).await.body, document);
}

#[tokio::test]
async fn a_saved_file_comes_back_whole_and_is_stored_encrypted() {
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    // Three chunks and a bit, so the chunking is crossed both ways.
    let document = pdf("CONFIDENTIAL-MARKER", 3 * (1 << 20) + 12_345);
    let id = "file-1";

    let saved = send(&world, put_file(&alice, id, "Contract — signed.pdf", &document)).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", String::from_utf8_lossy(&saved.body));
    assert_eq!(saved.json()["size"], document.len());
    assert_eq!(saved.json()["name"], "Contract — signed.pdf");

    let back = send(&world, get_with(&alice, &format!("/files/{id}"))).await;
    assert_eq!(back.status, StatusCode::OK);
    assert_eq!(back.headers[header::CONTENT_TYPE], "application/pdf");
    assert_eq!(back.body, document);

    // On disk, nothing of it is readable.
    let mut found_plaintext = false;
    for entry in walk(&world.data.path().join("blobs")) {
        let bytes = std::fs::read(&entry).unwrap();
        found_plaintext |= bytes.windows(19).any(|w| w == b"CONFIDENTIAL-MARKER") || bytes.starts_with(b"%PDF");
    }
    assert!(!found_plaintext, "the blob store holds ciphertext only");
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() { out.extend(walk(&path)) } else { out.push(path) }
    }
    out
}

#[tokio::test]
async fn usage_reaches_base_once_per_change() {
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;

    send(&world, put_file(&alice, "a", "a.pdf", &pdf("a", 4_000))).await;
    send(&world, put_file(&alice, "b", "b.pdf", &pdf("b", 1_000))).await;
    // A new version of a, smaller: usage goes down by the difference.
    send(&world, put_file(&alice, "a", "a.pdf", &pdf("a2", 2_500))).await;
    routes::flush_usage(&world.state).await.unwrap();
    assert_eq!(world.ledger.lock().unwrap().used["alice"], 3_500);

    // Flushing again records nothing twice.
    routes::flush_usage(&world.state).await.unwrap();
    assert_eq!(world.ledger.lock().unwrap().used["alice"], 3_500);

    send(&world, write_with(&alice, "DELETE", "/files/b")).await;
    routes::flush_usage(&world.state).await.unwrap();
    assert_eq!(world.ledger.lock().unwrap().used["alice"], 2_500);

    let usage = send(&world, get_with(&alice, "/usage")).await.json();
    assert_eq!(usage["used"], 2_500);
    assert_eq!(usage["remaining"], 250_000_000 - 2_500);
}

#[tokio::test]
async fn usage_waits_out_a_base_outage_and_is_not_lost() {
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    send(&world, put_file(&alice, "a", "a.pdf", &pdf("a", 4_000))).await;

    world.ledger.lock().unwrap().down = true;
    routes::flush_usage(&world.state).await.unwrap();
    assert_eq!(
        world.ledger.lock().unwrap().used.get("alice"),
        None,
        "nothing recorded while Base is down"
    );

    world.ledger.lock().unwrap().down = false;
    routes::flush_usage(&world.state).await.unwrap();
    assert_eq!(world.ledger.lock().unwrap().used["alice"], 4_000, "recorded once it is back");
}

#[tokio::test]
async fn a_file_that_does_not_fit_is_refused_and_nothing_is_kept() {
    let world = world(10_000).await;
    let alice = sign_in(&world, "alice").await;

    assert_eq!(
        send(&world, put_file(&alice, "a", "a.pdf", &pdf("a", 6_000))).await.status,
        StatusCode::OK
    );
    // Not yet in Base: the outbox still counts against what remains.
    let refused = send(&world, put_file(&alice, "b", "b.pdf", &pdf("b", 6_000))).await;
    assert_eq!(refused.status, StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(refused.json()["error"], "quota_exceeded");
    assert_eq!(refused.json()["remaining"], 4_000);
    // Replacing a with something smaller fits: it gives back what it used.
    assert_eq!(
        send(&world, put_file(&alice, "a", "a.pdf", &pdf("a", 9_000))).await.status,
        StatusCode::OK
    );

    let listed = send(&world, get_with(&alice, "/files")).await.json();
    assert_eq!(listed["files"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn when_base_cannot_be_asked_nothing_is_saved() {
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    world.ledger.lock().unwrap().down = true;
    let refused = send(&world, put_file(&alice, "a", "a.pdf", &pdf("a", 1_000))).await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        send(&world, get_with(&alice, "/files")).await.json()["files"],
        serde_json::json!([])
    );
}

#[tokio::test]
async fn a_damaged_or_mislabelled_upload_is_refused() {
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    let document = pdf("a", 2_000);

    // The bytes do not match the hash the browser computed for them.
    let mut request = put_file(&alice, "a", "a.pdf", &document);
    *request.body_mut() = Body::from(pdf("tampered", 2_000));
    assert_eq!(send(&world, request).await.status, StatusCode::BAD_REQUEST);
    // Shorter than declared: an interrupted upload.
    let mut request = put_file(&alice, "a", "a.pdf", &document);
    *request.body_mut() = Body::from(document[..1_000].to_vec());
    assert_eq!(send(&world, request).await.status, StatusCode::BAD_REQUEST);
    // Larger than any file may be.
    let mut request = put_file(&alice, "a", "a.pdf", &document);
    request.headers_mut().insert(header::CONTENT_LENGTH, "6000000".parse().unwrap());
    assert_eq!(send(&world, request).await.status, StatusCode::PAYLOAD_TOO_LARGE);
    // An id that is not one the browser makes.
    assert_eq!(
        send(&world, put_file(&alice, "..%2Fx", "a.pdf", &document)).await.status,
        StatusCode::BAD_REQUEST
    );

    assert_eq!(
        send(&world, get_with(&alice, "/files")).await.json()["files"],
        serde_json::json!([])
    );
}

#[tokio::test]
async fn signing_out_elsewhere_ends_the_session_here() {
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    let session_only = alice.split(';').next().unwrap().to_owned();

    // The account page removed the site's cookie: this session ends.
    assert_eq!(send(&world, get_with(&session_only, "/me")).await.status, StatusCode::UNAUTHORIZED);
    // And it stays ended, even if the cookie came back.
    assert_eq!(send(&world, get_with(&alice, "/me")).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn signing_out_ends_the_session_and_says_where_to_end_the_providers() {
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    let out = send(&world, write_with(&alice, "POST", "/auth/signout")).await;
    assert_eq!(out.status, StatusCode::OK);
    let end = out.json()["endSession"].as_str().unwrap().to_owned();
    assert!(
        end.contains("post_logout_redirect_uri=https%3A%2F%2Fsite.example%2Fonepdf%2F"),
        "{end}"
    );
    assert!(
        out.cookies()
            .iter()
            .any(|c| c.starts_with("onepdf_session=;") && c.contains("Max-Age=0"))
    );
    assert!(
        out.cookies()
            .iter()
            .any(|c| c.starts_with("ta_signed_in=;") && c.contains("Domain=site.example"))
    );
    assert_eq!(send(&world, get_with(&alice, "/me")).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_write_from_another_site_is_refused() {
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    send(&world, put_file(&alice, "a", "a.pdf", &pdf("a", 1_000))).await;

    // Without the header a page on another site cannot send unasked.
    let mut bare = write_with(&alice, "DELETE", "/files/a");
    bare.headers_mut().remove("x-onepdf");
    assert_eq!(send(&world, bare).await.status, StatusCode::FORBIDDEN);
    // From another origin.
    let mut foreign = write_with(&alice, "DELETE", "/files/a");
    foreign
        .headers_mut()
        .insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    assert_eq!(send(&world, foreign).await.status, StatusCode::FORBIDDEN);

    assert_eq!(
        send(&world, get_with(&alice, "/files/a")).await.status,
        StatusCode::OK,
        "still there"
    );
}

#[tokio::test]
async fn a_callback_this_browser_did_not_start_signs_nobody_in() {
    let world = world(250_000_000).await;
    let start = send(&world, Request::get("/auth/signin?back=/onepdf/").body(Body::empty()).unwrap()).await;
    let to = start.location();
    let state = query_param(&to, "state");
    let nonce = query_param(&to, "nonce");

    // The right state, but no binding cookie: somebody else's link.
    let forged = send(
        &world,
        Request::get(format!("/auth/callback?code=mallory~{nonce}&state={state}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(forged.status, StatusCode::SEE_OTHER);
    assert!(forged.location().contains("signin=failed"));
    assert!(
        !forged
            .cookies()
            .iter()
            .any(|c| c.starts_with("onepdf_session=") && !c.starts_with("onepdf_session=;"))
    );
}

#[tokio::test]
async fn signing_in_returns_only_to_the_app() {
    let world = world(250_000_000).await;
    for back in ["//evil.example/onepdf/", "https://evil.example/", "/other/", "/onepdf\\..\\x"] {
        let start = send(
            &world,
            Request::get(format!("/auth/signin?back={}", onepdf_server::oidc::encode_component(back)))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        let to = start.location();
        let state = query_param(&to, "state");
        let nonce = query_param(&to, "nonce");
        let back_here = send(
            &world,
            Request::get(format!("/auth/callback?code=alice~{nonce}&state={state}"))
                .header(header::COOKIE, format!("onepdf_signin={state}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(back_here.location(), "/onepdf/", "{back}");
    }
}

#[tokio::test]
async fn thumbnails_are_kept_and_belong_to_their_file() {
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    let bob = sign_in(&world, "bob").await;
    send(&world, put_file(&alice, "a", "a.pdf", &pdf("a", 1_000))).await;

    let png = b"\x89PNG\r\n\x1a\nnot really".to_vec();
    let put = Request::put("/files/a/thumbnail")
        .header(header::COOKIE, &alice)
        .header("x-onepdf", "1")
        .header(header::CONTENT_TYPE, "image/png")
        .body(Body::from(png.clone()))
        .unwrap();
    assert_eq!(send(&world, put).await.status, StatusCode::NO_CONTENT);
    let back = send(&world, get_with(&alice, "/files/a/thumbnail")).await;
    assert_eq!(back.headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(back.body, png);
    assert_eq!(
        send(&world, get_with(&bob, "/files/a/thumbnail")).await.status,
        StatusCode::NOT_FOUND
    );
    assert!(
        send(&world, get_with(&alice, "/files")).await.json()["files"][0]["hasThumbnail"]
            .as_bool()
            .unwrap()
    );
}

#[tokio::test]
async fn a_silent_sign_in_asks_with_prompt_none_and_signs_in_like_any_other() {
    let world = world(250_000_000).await;
    let start = send(
        &world,
        Request::get("/auth/signin?back=/onepdf/merge-pdf&silent=1")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let to = start.location();
    assert!(to.ends_with("&prompt=none"), "{to}");
    let state = query_param(&to, "state");
    let nonce = query_param(&to, "nonce");
    let back = send(
        &world,
        Request::get(format!("/auth/callback?code=alice~{nonce}&state={state}"))
            .header(header::COOKIE, format!("onepdf_signin={state}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(back.location(), "/onepdf/merge-pdf");
    assert!(
        back.cookies()
            .iter()
            .any(|c| c.starts_with("onepdf_session=") && !c.starts_with("onepdf_session=;"))
    );
}

#[tokio::test]
async fn a_silent_sign_in_the_provider_refuses_comes_back_quietly() {
    // Several accounts in the browser, or the password due again: the
    // provider will not answer without the person, and nothing is wrong.
    let world = world(250_000_000).await;
    for (silent, expect_failed) in [(true, false), (false, true)] {
        let start = send(
            &world,
            Request::get(format!("/auth/signin?back=/onepdf/{}", if silent { "&silent=1" } else { "" }))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        let state = query_param(&start.location(), "state");
        let back = send(
            &world,
            Request::get(format!("/auth/callback?error=interaction_required&state={state}"))
                .header(header::COOKIE, format!("onepdf_signin={state}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(
            back.location().contains("signin=failed"),
            expect_failed,
            "silent: {silent}, {}",
            back.location()
        );
        assert!(
            !back
                .cookies()
                .iter()
                .any(|c| c.starts_with("onepdf_session=") && !c.starts_with("onepdf_session=;"))
        );
    }
}

// ------------------------------------------- a deleted TensorActivity account --

/// Every file under the data folder, read whole: the database, its WAL, the
/// blobs. What "gone from the server" is checked against.
fn everything_on_disk(world: &World) -> Vec<u8> {
    walk(world.data.path())
        .into_iter()
        .flat_map(|p| std::fs::read(p).unwrap_or_default())
        .collect()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[tokio::test]
async fn a_deleted_accounts_files_and_sessions_are_deleted_here() {
    // Until 2026-10-08 deleting a TensorActivity account left its OnePDF
    // files on this server for good, readable with the keys it holds.
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    let bob = sign_in(&world, "bob").await;
    send(&world, put_file(&alice, "a", "alices-only-copy.pdf", &pdf("a", 4_000))).await;
    send(&world, put_file(&alice, "b", "b.pdf", &pdf("b", 1_000))).await;
    send(&world, put_file(&bob, "c", "c.pdf", &pdf("c", 2_000))).await;
    routes::flush_usage(&world.state).await.unwrap();
    let blobs_before = walk(&world.data.path().join("blobs")).len();

    world.ledger.lock().unwrap().deleted.insert("alice".into());
    assert_eq!(routes::forget_deleted(&world.state).await.unwrap(), 1);
    routes::sweep(&world.state, std::time::Duration::ZERO).await.unwrap();

    assert_eq!(
        walk(&world.data.path().join("blobs")).len(),
        blobs_before - 2,
        "alice's two blobs, and only those"
    );
    assert_eq!(
        send(&world, get_with(&alice, "/files")).await.status,
        StatusCode::UNAUTHORIZED,
        "her session went too"
    );
    let files = send(&world, get_with(&bob, "/files")).await.json();
    assert_eq!(files["files"].as_array().map(Vec::len), Some(1), "bob keeps his");
    assert!(
        !contains(&everything_on_disk(&world), b"alices-only-copy.pdf"),
        "her file's name is nowhere on disk: not in the database, not in its WAL"
    );

    // No usage is sent for them: Base deleted her ledger with the account.
    routes::flush_usage(&world.state).await.unwrap();
    assert_eq!(world.ledger.lock().unwrap().used["alice"], 5_000);
}

#[tokio::test]
async fn a_deleted_accounts_usage_does_not_hold_up_everybody_elses() {
    // Alice's record is first in the queue and Base will never take it. The
    // queue used to stop at the first refusal, so nobody's was sent again.
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    let bob = sign_in(&world, "bob").await;
    send(&world, put_file(&alice, "a", "a.pdf", &pdf("a", 4_000))).await;
    send(&world, put_file(&bob, "b", "b.pdf", &pdf("b", 1_000))).await;

    world.ledger.lock().unwrap().deleted.insert("alice".into());
    routes::flush_usage(&world.state).await.unwrap();

    let (bobs, alices) = {
        let ledger = world.ledger.lock().unwrap();
        (ledger.used.get("bob").copied(), ledger.used.get("alice").copied())
    };
    assert_eq!(bobs, Some(1_000));
    assert_eq!(alices, None);
    // And alice's entry is gone, not retried for ever.
    routes::flush_usage(&world.state).await.unwrap();
    assert_eq!(world.state.store.outbox(100).await.unwrap().len(), 0);
}

#[tokio::test]
async fn a_base_that_cannot_say_whether_an_account_was_deleted_deletes_nothing() {
    // A Base from before 2026-10-08 has no route to ask, and its usage route
    // would re-create a deleted account if asked. Nothing is deleted on a
    // guess.
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    send(&world, put_file(&alice, "a", "a.pdf", &pdf("a", 4_000))).await;
    world.ledger.lock().unwrap().before_tombstones = true;

    assert_eq!(routes::forget_deleted(&world.state).await.unwrap(), 0);
    let files = send(&world, get_with(&alice, "/files")).await.json();
    assert_eq!(files["files"].as_array().map(Vec::len), Some(1));
}

#[tokio::test]
async fn a_deleted_file_is_gone_from_the_disk_not_only_from_the_list() {
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    send(&world, put_file(&alice, "a", "a-name-nobody-else-has.pdf", &pdf("a", 4_000))).await;
    assert!(contains(&everything_on_disk(&world), b"a-name-nobody-else-has.pdf"));

    send(&world, write_with(&alice, "DELETE", "/files/a")).await;
    routes::sweep(&world.state, std::time::Duration::ZERO).await.unwrap();
    assert!(!contains(&everything_on_disk(&world), b"a-name-nobody-else-has.pdf"));
}


// ---------------------------------------------------------------- thumbnails --

fn put_thumbnail(cookies: &str, id: &str, picture: &[u8]) -> Request<Body> {
    Request::put(format!("/files/{id}/thumbnail"))
        .header(header::COOKIE, cookies)
        .header("x-onepdf", "1")
        .header(header::CONTENT_TYPE, "image/png")
        .body(Body::from(picture.to_vec()))
        .unwrap()
}

fn blob_count(world: &World) -> usize {
    walk(&world.data.path().join("blobs")).len()
}

#[tokio::test]
async fn a_thumbnail_is_an_object_and_goes_with_its_file() {
    // Kept as an object of its own since 2026-10-08, not in the database.
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    send(&world, put_file(&alice, "a", "a.pdf", &pdf("a", 1_000))).await;
    assert_eq!(blob_count(&world), 1, "the file");

    assert_eq!(send(&world, put_thumbnail(&alice, "a", b"first")).await.status, StatusCode::NO_CONTENT);
    assert_eq!(blob_count(&world), 2, "the file and its thumbnail");
    assert_eq!(send(&world, put_thumbnail(&alice, "a", b"second")).await.status, StatusCode::NO_CONTENT);
    assert_eq!(blob_count(&world), 2, "a replaced thumbnail's object is deleted");
    assert_eq!(send(&world, get_with(&alice, "/files/a/thumbnail")).await.body, b"second");

    send(&world, write_with(&alice, "DELETE", "/files/a")).await;
    assert_eq!(blob_count(&world), 0, "deleting the file deletes its thumbnail too");

    // A thumbnail for a file that is not there is refused, and what it stored
    // is left loose, for the sweeper.
    assert_eq!(send(&world, put_thumbnail(&alice, "gone", b"x")).await.status, StatusCode::NOT_FOUND);
    assert_eq!(blob_count(&world), 1, "stored, and loose");
    // The sweeper takes what has been loose for longer than it is told, in
    // whole seconds: a moment has to pass.
    tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;
    routes::sweep(&world.state, std::time::Duration::ZERO).await.unwrap();
    assert_eq!(blob_count(&world), 0);
}

#[tokio::test]
async fn a_thumbnail_kept_in_the_database_is_served_and_then_moved() {
    // As every thumbnail was before 2026-10-08.
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    send(&world, put_file(&alice, "a", "a.pdf", &pdf("a", 1_000))).await;
    assert_eq!(send(&world, put_thumbnail(&alice, "a", b"old picture")).await.status, StatusCode::NO_CONTENT);
    // Put it back where it used to be: sealed bytes in the column, no key.
    let db = sqlx::sqlite::SqlitePoolOptions::new()
        .connect(&format!("sqlite://{}", world.data.path().join("onepdf.sqlite3").display()))
        .await
        .unwrap();
    let key: String = sqlx::query_scalar("SELECT thumbnail_key FROM files").fetch_one(&db).await.unwrap();
    let sealed = world.state.blobs.read_small(&key).await.unwrap();
    sqlx::query("UPDATE files SET thumbnail = ?, thumbnail_key = NULL").bind(&sealed).execute(&db).await.unwrap();
    world.state.blobs.delete(&key).await.unwrap();
    assert_eq!(send(&world, get_with(&alice, "/files/a/thumbnail")).await.body, b"old picture", "served from the column");

    // Moved, as `move-to-s3` does, here into a second folder standing in for
    // the bucket.
    let bucket_dir = tempfile::tempdir().unwrap();
    let bucket = Blobs::disk(bucket_dir.path()).await.unwrap();
    let first = onepdf_server::moving::move_all(&world.state.store, &world.state.blobs, &bucket, 0).await.unwrap();
    assert!(first.problems.is_empty(), "{:?}", first.problems);
    assert_eq!((first.files, first.thumbnails), (1, 1));
    let in_column: Option<Vec<u8>> = sqlx::query_scalar("SELECT thumbnail FROM files").fetch_one(&db).await.unwrap();
    assert_eq!(in_column, None, "the column is emptied once the copy is checked");

    // Run again: nothing moved twice, nothing reported.
    let again = onepdf_server::moving::move_all(&world.state.store, &world.state.blobs, &bucket, 0).await.unwrap();
    assert!(again.problems.is_empty(), "{:?}", again.problems);
    assert_eq!((again.files, again.already, again.thumbnails), (0, 1, 0));

    // And the copy is what it should be: the file's contents byte for byte.
    let key: String = sqlx::query_scalar("SELECT blob_key FROM files").fetch_one(&db).await.unwrap();
    let local = std::fs::read(walk(&world.data.path().join("blobs")).into_iter().find(|p| p.ends_with(key.rsplit('/').next().unwrap())).unwrap()).unwrap();
    let copied = std::fs::read(bucket_dir.path().join(&key)).unwrap();
    assert_eq!(local, copied);
}

#[tokio::test]
async fn contents_found_nowhere_are_reported_not_skipped() {
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    send(&world, put_file(&alice, "a", "a.pdf", &pdf("a", 1_000))).await;
    for blob in walk(&world.data.path().join("blobs")) {
        std::fs::remove_file(blob).unwrap();
    }
    let bucket_dir = tempfile::tempdir().unwrap();
    let bucket = Blobs::disk(bucket_dir.path()).await.unwrap();
    let moved = onepdf_server::moving::move_all(&world.state.store, &world.state.blobs, &bucket, 0).await.unwrap();
    assert_eq!(moved.problems.len(), 1, "{:?}", moved.problems);
    assert!(!moved.problems[0].contains("alice"), "reports name no subject: {}", moved.problems[0]);
}


// ------------------------------------------------- against the real bucket --
//
//   ONEPDF_TEST_S3_ENDPOINT=https://s3.us-east-005.backblazeb2.com \
//   ONEPDF_TEST_S3_REGION=us-east-005 ONEPDF_TEST_S3_BUCKET=tensoractivity-cloud \
//   ONEPDF_TEST_S3_KEY_ID_FILE=… ONEPDF_TEST_S3_SECRET_FILE=… \
//     cargo test --test api -- --ignored live_
//
// Each run works under a prefix of its own, `_test/<random>/`, and checks it
// is empty at the end: these tests are also what shows that deleting leaves
// nothing behind in a bucket that keeps versions.

async fn sqlx_thumbnail_key(world: &World) -> String {
    let db = sqlx::sqlite::SqlitePoolOptions::new()
        .connect(&format!("sqlite://{}", world.data.path().join("onepdf.sqlite3").display()))
        .await
        .unwrap();
    sqlx::query_scalar("SELECT thumbnail_key FROM files").fetch_one(&db).await.unwrap()
}

fn live_storage(prefix: &str) -> onepdf_server::config::Storage {
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    let file = |name: &str| std::fs::read_to_string(var(name)).unwrap().trim().to_owned();
    onepdf_server::config::Storage::S3(onepdf_server::config::S3Config {
        endpoint: var("ONEPDF_TEST_S3_ENDPOINT"),
        region: var("ONEPDF_TEST_S3_REGION"),
        bucket: var("ONEPDF_TEST_S3_BUCKET"),
        prefix: prefix.to_owned(),
        key_id: file("ONEPDF_TEST_S3_KEY_ID_FILE"),
        secret: file("ONEPDF_TEST_S3_SECRET_FILE"),
    })
}

fn live_bucket() -> onepdf_server::s3::Bucket {
    let onepdf_server::config::Storage::S3(c) = live_storage("") else { unreachable!() };
    let signer = onepdf_server::s3::Signer::new(&c.key_id, &c.secret, &c.region);
    onepdf_server::s3::Bucket::new(reqwest::Client::new(), &c.endpoint, &c.bucket, signer).unwrap()
}

async fn empty_prefix(prefix: &str) -> usize {
    let bucket = live_bucket();
    let left = bucket.versions_under(prefix).await.unwrap();
    for (key, version) in &left {
        bucket.delete_version(key, version).await.unwrap();
    }
    left.len()
}

#[tokio::test]
#[ignore = "needs ONEPDF_TEST_S3_* and the network"]
async fn live_bucket_end_to_end() {
    let prefix = format!("_test/{}/", uuid::Uuid::new_v4().simple());
    let world = world_with(250_000_000, live_storage(&prefix)).await;
    let alice = sign_in(&world, "alice").await;

    // Three megabytes: several of the encryption's chunks, streamed up.
    let big = pdf("a", 3_000_000);
    assert_eq!(send(&world, put_file(&alice, "a", "a.pdf", &big)).await.status, StatusCode::OK);
    assert_eq!(send(&world, get_with(&alice, "/files/a")).await.body, big, "comes back whole from the bucket");
    let bucket = live_bucket();
    assert_eq!(bucket.versions_under(&prefix).await.unwrap().len(), 1, "one object, ciphertext");

    assert_eq!(send(&world, put_thumbnail(&alice, "a", b"picture")).await.status, StatusCode::NO_CONTENT);
    assert_eq!(send(&world, get_with(&alice, "/files/a/thumbnail")).await.body, b"picture");
    assert_eq!(bucket.versions_under(&prefix).await.unwrap().len(), 2, "the file and its thumbnail");

    // A new version of the file: the old object goes, every version of it.
    let smaller = pdf("a2", 200_000);
    assert_eq!(send(&world, put_file(&alice, "a", "a.pdf", &smaller)).await.status, StatusCode::OK);
    assert_eq!(send(&world, get_with(&alice, "/files/a")).await.body, smaller);
    assert_eq!(bucket.versions_under(&prefix).await.unwrap().len(), 2, "the replaced file left nothing");

    // Deleting leaves nothing: no object, no hidden version, no hide marker.
    assert_eq!(send(&world, write_with(&alice, "DELETE", "/files/a")).await.status, StatusCode::NO_CONTENT);
    assert_eq!(bucket.versions_under(&prefix).await.unwrap(), vec![], "nothing left under the prefix");

    // And a deleted account's files go the same way.
    send(&world, put_file(&alice, "b", "b.pdf", &pdf("b", 10_000))).await;
    send(&world, put_thumbnail(&alice, "b", b"p")).await;
    world.ledger.lock().unwrap().deleted.insert("alice".into());
    assert_eq!(routes::forget_deleted(&world.state).await.unwrap(), 1);
    assert_eq!(bucket.versions_under(&prefix).await.unwrap(), vec![]);

    assert_eq!(empty_prefix(&prefix).await, 0);
}

#[tokio::test]
#[ignore = "needs ONEPDF_TEST_S3_* and the network"]
async fn live_move_to_bucket() {
    let prefix = format!("_test/{}/", uuid::Uuid::new_v4().simple());
    let world = world(250_000_000).await;
    let alice = sign_in(&world, "alice").await;
    let original = pdf("a", 1_500_000);
    send(&world, put_file(&alice, "a", "a.pdf", &original)).await;
    send(&world, put_thumbnail(&alice, "a", b"picture")).await;

    let onepdf_server::config::Storage::S3(c) = live_storage(&prefix) else { unreachable!() };
    let signer = onepdf_server::s3::Signer::new(&c.key_id, &c.secret, &c.region);
    let bucket = onepdf_server::s3::Bucket::new(reqwest::Client::new(), &c.endpoint, &c.bucket, signer).unwrap();
    let staging = tempfile::tempdir().unwrap();
    let to = Blobs::s3(bucket, &prefix, staging.path().join("staging")).await.unwrap();

    let moved = onepdf_server::moving::move_all(&world.state.store, &world.state.blobs, &to, 0).await.unwrap();
    assert!(moved.problems.is_empty(), "{:?}", moved.problems);
    assert_eq!((moved.files, moved.thumbnails), (1, 1), "the file, and its thumbnail object");
    let again = onepdf_server::moving::move_all(&world.state.store, &world.state.blobs, &to, 0).await.unwrap();
    assert_eq!((again.files, again.already, again.thumbnails), (0, 1, 0), "a second run finds both there, the same");
    let thumbnail = sqlx_thumbnail_key(&world).await;
    assert_eq!(
        to.read_small(&thumbnail).await.unwrap(),
        world.state.blobs.read_small(&thumbnail).await.unwrap(),
        "the thumbnail too, byte for byte"
    );

    // The moved file decrypts: read the bucket's copy back through the
    // server's own path.
    let db = sqlx::sqlite::SqlitePoolOptions::new()
        .connect(&format!("sqlite://{}", world.data.path().join("onepdf.sqlite3").display()))
        .await
        .unwrap();
    let key: String = sqlx::query_scalar("SELECT blob_key FROM files").fetch_one(&db).await.unwrap();
    let mut from_bucket = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut to.open(&key).await.unwrap().body, &mut from_bucket).await.unwrap();
    let mut from_disk = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut world.state.blobs.open(&key).await.unwrap().body, &mut from_disk).await.unwrap();
    assert_eq!(from_bucket, from_disk, "the bucket holds exactly the disk's ciphertext");

    assert_eq!(empty_prefix(&prefix).await, 2, "the test's two objects, now removed");
    assert_eq!(live_bucket().versions_under(&prefix).await.unwrap(), vec![]);
}
