//! TensorActivity Base: how much somebody may store in OnePDF, and telling it
//! how much they do.
//!
//! The allowance is Base's to decide, not OnePDF's. The free plan gives OnePDF
//! a cap of its own (50 MB, directory migration 0007), a paid plan gives one
//! pool across every product, and OnePDF does not need to know which: it reads
//! `products[onepdf].remaining` and nothing else, which is the one field Base
//! asks a product to enforce (TensorActivity's 08-implementation-log.md §13.4).
//!
//! It asks as itself, with the onepdf-server machine user's credential, which
//! holds `base:usage` and nothing more: record usage, read usage. Never as the
//! person, whose token this server does not keep (oidc.rs).

use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::sync::Mutex;

/// What OnePDF is called in Base: the product its usage is recorded under.
pub const PRODUCT: &str = "onepdf";

#[derive(Debug, thiserror::Error)]
pub enum BaseError {
    #[error("Base could not be reached: {0}")]
    Unreachable(String),
    /// 410: the person deleted their TensorActivity account. Everything this
    /// server keeps for them is to be deleted, and nothing more sent about
    /// them (TensorActivity's 02-api-contract.md §8.2).
    #[error("the account was deleted")]
    AccountDeleted,
    #[error("Base answered {0}")]
    Refused(u16),
    #[error("Base's answer was not understood: {0}")]
    Malformed(&'static str),
}

/// OnePDF's share of somebody's storage, as Base sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Allowance {
    pub used: i64,
    /// `None` when no plan of theirs gives OnePDF any storage.
    pub allowance: Option<i64>,
    pub remaining: Option<i64>,
}

pub struct Base {
    http: reqwest::Client,
    token_endpoint: String,
    directory_url: String,
    client_id: String,
    client_secret: String,
    scope: String,
    token: Mutex<Option<(String, Instant)>>,
}

impl Base {
    pub fn new(
        http: reqwest::Client,
        token_endpoint: String,
        directory_url: String,
        client_id: String,
        client_secret: String,
        project_id: &str,
    ) -> Self {
        Self {
            http,
            token_endpoint,
            directory_url,
            client_id,
            client_secret,
            // Both halves are needed and neither is obvious: without the
            // audience Base refuses the token before a handler runs, and
            // without roles it carries no base:usage and every call is a 404
            // (TensorActivity's 08-implementation-log.md §6.1).
            scope: format!("openid urn:zitadel:iam:org:project:id:{project_id}:aud urn:zitadel:iam:org:projects:roles"),
            token: Mutex::new(None),
        }
    }

    /// A service token, minted when there is none or it is within a minute of
    /// expiring. Held in memory only.
    async fn token(&self) -> Result<String, BaseError> {
        let mut held = self.token.lock().await;
        if let Some((token, until)) = held.as_ref()
            && Instant::now() < *until
        {
            return Ok(token.clone());
        }
        #[derive(Deserialize)]
        struct Minted {
            access_token: String,
            expires_in: Option<u64>,
        }
        let response = self
            .http
            .post(&self.token_endpoint)
            .basic_auth(
                crate::oidc::encode_component(&self.client_id),
                Some(crate::oidc::encode_component(&self.client_secret)),
            )
            .form(&[("grant_type", "client_credentials"), ("scope", &self.scope)])
            .send()
            .await
            .map_err(|e| BaseError::Unreachable(e.to_string()))?;
        if !response.status().is_success() {
            return Err(BaseError::Refused(response.status().as_u16()));
        }
        let minted: Minted = response.json().await.map_err(|_| BaseError::Malformed("token response"))?;
        let lifetime = Duration::from_secs(minted.expires_in.unwrap_or(900));
        let until = Instant::now() + lifetime.saturating_sub(Duration::from_secs(60));
        *held = Some((minted.access_token.clone(), until));
        Ok(minted.access_token)
    }

    /// Somebody's OnePDF allowance.
    pub async fn allowance(&self, account: &str) -> Result<Allowance, BaseError> {
        #[derive(Deserialize)]
        struct Usage {
            products: Vec<Product>,
        }
        #[derive(Deserialize)]
        struct Product {
            product: String,
            used: i64,
            allowance: Option<i64>,
            remaining: Option<i64>,
        }
        let token = self.token().await?;
        let response = self
            .http
            .get(format!(
                "{}/v1/internal/usage/{}",
                self.directory_url,
                crate::oidc::encode_component(account)
            ))
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| BaseError::Unreachable(e.to_string()))?;
        refused(&response)?;
        let usage: Usage = response.json().await.map_err(|_| BaseError::Malformed("usage"))?;
        // No row for OnePDF means no plan of theirs includes it: no storage,
        // which §13.4 says is how Base says so, rather than an error.
        Ok(usage
            .products
            .into_iter()
            .find(|p| p.product == PRODUCT)
            .map(|p| Allowance {
                used: p.used,
                allowance: p.allowance,
                remaining: p.remaining,
            })
            .unwrap_or(Allowance {
                used: 0,
                allowance: None,
                remaining: None,
            }))
    }

    /// Records a change in what somebody stores. `key` makes a retry safe: Base
    /// absorbs an entry it has already recorded.
    pub async fn record(&self, account: &str, delta: i64, key: &str) -> Result<(), BaseError> {
        let token = self.token().await?;
        let response = self
            .http
            .post(format!("{}/v1/internal/usage", self.directory_url))
            .bearer_auth(token)
            .json(&serde_json::json!({
                "account_subject": account,
                "product": PRODUCT,
                "metric": "storage_bytes",
                "delta": delta,
                "idempotency_key": key,
            }))
            .send()
            .await
            .map_err(|e| BaseError::Unreachable(e.to_string()))?;
        refused(&response)?;
        Ok(())
    }

    /// Whether the person deleted their TensorActivity account.
    ///
    /// Asked of an endpoint that only reads. Asking `allowance` instead would
    /// work against a Base from 2026-10-08 on, but an older one projects the
    /// account it is asked about, and would bring a deleted account back
    /// every time this asked. The older one has no such route, answers 404,
    /// and this says "could not tell" (an error), so nothing is deleted on a
    /// guess.
    pub async fn account_deleted(&self, account: &str) -> Result<bool, BaseError> {
        let token = self.token().await?;
        let response = self
            .http
            .get(format!(
                "{}/v1/internal/accounts/{}",
                self.directory_url,
                crate::oidc::encode_component(account)
            ))
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| BaseError::Unreachable(e.to_string()))?;
        match refused(&response) {
            Ok(()) => Ok(false),
            Err(BaseError::AccountDeleted) => Ok(true),
            Err(error) => Err(error),
        }
    }
}

/// A refusal, with 410 told apart from the rest: it is the one an answer is
/// owed to (deleting), where any other is retried or reported.
fn refused(response: &reqwest::Response) -> Result<(), BaseError> {
    match response.status() {
        status if status.is_success() => Ok(()),
        reqwest::StatusCode::GONE => Err(BaseError::AccountDeleted),
        status => Err(BaseError::Refused(status.as_u16())),
    }
}
