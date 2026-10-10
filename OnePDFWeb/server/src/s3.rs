//! An S3 client with what blobs.rs needs from Backblaze B2, and nothing more:
//! put an object, get it, list one key's versions, delete a version.
//!
//! Hand-written rather than `aws-sdk-s3`. Signing is one HMAC chain over a
//! canonical request (AWS Signature Version 4), and the tests below check it
//! against the examples AWS publishes, byte for byte. The SDK is some two
//! hundred crates to compile on a two-core server whose disk filled during an
//! ordinary build on 2026-10-08, for four requests.
//!
//! Two things about B2 shape this file, both seen against the real bucket
//! before any of it was written (TensorActivity's 08-implementation-log.md §23):
//!
//! - **A plain DELETE does not delete.** The bucket keeps only the last
//!   version, and an S3 DELETE without a version id only hides an object. On
//!   a key that does not exist it even leaves a "hide marker" behind. So an
//!   object is deleted by listing its versions and deleting each by id, and
//!   nothing here sends a DELETE without one.
//! - **A missing object answers 403, not 404**, to a key restricted to one
//!   bucket ("Cannot access bucket"). Nothing here takes a 403 to mean
//!   "missing": it is reported as what it is.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

/// SHA-256 of nothing: the payload hash of a GET, HEAD or DELETE.
pub const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// How long a whole object may take to go up or come down. Files are up to
/// 100 MB; the client's own 30 seconds is for small requests.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, thiserror::Error)]
pub enum S3Error {
    #[error("S3 could not be reached: {0}")]
    Transport(String),
    #[error("S3 answered {status}: {code}")]
    Status { status: u16, code: String },
    #[error("S3's answer was not understood: {0}")]
    Malformed(&'static str),
    #[error("S3: {0}")]
    Io(#[from] std::io::Error),
}

// ---------------------------------------------------------------- signing --

/// Signs requests with AWS Signature Version 4, for the `s3` service.
pub struct Signer {
    key_id: String,
    secret: String,
    region: String,
}

impl Signer {
    pub fn new(key_id: impl Into<String>, secret: impl Into<String>, region: impl Into<String>) -> Self {
        Self {
            key_id: key_id.into(),
            secret: secret.into(),
            region: region.into(),
        }
    }

    /// The headers that sign a request: `x-amz-date`, `x-amz-content-sha256`
    /// and `authorization`, to send with `extra` (which they also sign).
    ///
    /// `path` is the request's path as sent, `/bucket/key`; `query` is its
    /// parameters, unencoded. Both are encoded here exactly as `request_url`
    /// encodes them, so what is signed is what is sent.
    #[allow(clippy::too_many_arguments)]
    pub fn sign(
        &self,
        method: &str,
        host: &str,
        path: &str,
        query: &[(&str, &str)],
        extra: &[(&str, &str)],
        payload_sha256: &str,
        now: SystemTime,
    ) -> Vec<(String, String)> {
        self.sign_at(method, host, path, query, extra, payload_sha256, &amz_date(now))
    }

    #[allow(clippy::too_many_arguments)]
    fn sign_at(
        &self,
        method: &str,
        host: &str,
        path: &str,
        query: &[(&str, &str)],
        extra: &[(&str, &str)],
        payload_sha256: &str,
        amz_date: &str,
    ) -> Vec<(String, String)> {
        let date = &amz_date[..8];
        let mut headers: Vec<(String, String)> = extra
            .iter()
            .map(|(name, value)| (name.to_ascii_lowercase(), canonical_value(value)))
            .collect();
        headers.push(("host".into(), host.to_owned()));
        headers.push(("x-amz-content-sha256".into(), payload_sha256.to_owned()));
        headers.push(("x-amz-date".into(), amz_date.to_owned()));
        headers.sort();
        let signed_headers = headers.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(";");
        let canonical_headers: String = headers.iter().map(|(n, v)| format!("{n}:{v}\n")).collect();

        let canonical_request = format!(
            "{method}\n{}\n{}\n{canonical_headers}\n{signed_headers}\n{payload_sha256}",
            canonical_path(path),
            canonical_query(query),
        );
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let string_to_sign = format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}", hex(&Sha256::digest(canonical_request.as_bytes())));

        let k_date = hmac(format!("AWS4{}", self.secret).as_bytes(), date.as_bytes());
        let k_region = hmac(&k_date, self.region.as_bytes());
        let k_service = hmac(&k_region, b"s3");
        let k_signing = hmac(&k_service, b"aws4_request");
        let signature = hex(&hmac(&k_signing, string_to_sign.as_bytes()));

        vec![
            ("x-amz-date".into(), amz_date.to_owned()),
            ("x-amz-content-sha256".into(), payload_sha256.to_owned()),
            (
                "authorization".into(),
                format!(
                    "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
                    self.key_id
                ),
            ),
        ]
    }
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes a key of any length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// RFC 3986 encoding as SigV4 wants it: unreserved characters as they are,
/// everything else `%XX` in capitals, `/` kept only in a path.
fn uri_encode(text: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b'/' if keep_slash => out.push('/'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn canonical_path(path: &str) -> String {
    uri_encode(path, true)
}

fn canonical_query(query: &[(&str, &str)]) -> String {
    let mut pairs: Vec<(String, String)> = query.iter().map(|(k, v)| (uri_encode(k, false), uri_encode(v, false))).collect();
    pairs.sort();
    pairs.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&")
}

/// A header value as SigV4 signs it: trimmed, inner runs of spaces as one.
fn canonical_value(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `20130524T000000Z`, in UTC.
fn amz_date(now: SystemTime) -> String {
    let secs = now.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days as i64);
    format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// Days since 1970-01-01 to a date, by Howard Hinnant's `civil_from_days`.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

// ----------------------------------------------------------------- bucket --

/// One bucket, addressed path-style: `https://<host>/<bucket>/<key>`.
pub struct Bucket {
    http: reqwest::Client,
    endpoint: String,
    host: String,
    bucket: String,
    signer: Signer,
}

impl Bucket {
    /// `endpoint` is `https://s3.us-east-005.backblazeb2.com`, no path.
    pub fn new(http: reqwest::Client, endpoint: &str, bucket: &str, signer: Signer) -> Result<Self, S3Error> {
        let endpoint = endpoint.trim_end_matches('/').to_owned();
        let host = endpoint
            .strip_prefix("https://")
            .or_else(|| endpoint.strip_prefix("http://"))
            .filter(|h| !h.is_empty() && !h.contains('/'))
            .ok_or(S3Error::Malformed("the endpoint is not an origin such as https://host"))?
            .to_owned();
        Ok(Self {
            http,
            endpoint,
            host,
            bucket: bucket.to_owned(),
            signer,
        })
    }

    fn path_of(&self, key: &str) -> String {
        format!("/{}/{key}", self.bucket)
    }

    fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, &str)],
        extra: &[(&str, &str)],
        payload_sha256: &str,
    ) -> reqwest::RequestBuilder {
        let mut url = format!("{}{}", self.endpoint, canonical_path(path));
        if !query.is_empty() {
            url.push('?');
            url.push_str(&canonical_query(query));
        }
        let signed = self
            .signer
            .sign(method.as_str(), &self.host, path, query, extra, payload_sha256, SystemTime::now());
        let mut builder = self.http.request(method, url);
        for (name, value) in extra.iter().copied() {
            builder = builder.header(name, value);
        }
        for (name, value) in signed {
            builder = builder.header(name, value);
        }
        builder
    }

    async fn send(builder: reqwest::RequestBuilder) -> Result<reqwest::Response, S3Error> {
        let response = builder.send().await.map_err(|e| S3Error::Transport(e.to_string()))?;
        if response.status().is_success() {
            return Ok(response);
        }
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        let code = between(&body, "<Code>", "</Code>").unwrap_or("").to_owned();
        let message = between(&body, "<Message>", "</Message>").unwrap_or("").to_owned();
        Err(S3Error::Status {
            status,
            code: if message.is_empty() { code } else { format!("{code}: {message}") },
        })
    }

    /// Uploads a file from disk, in one request. Its SHA-256 is signed, so a
    /// body changed or cut short on the way is refused rather than stored.
    pub async fn put_file(&self, key: &str, file: &Path, len: u64, sha256: &str) -> Result<(), S3Error> {
        let opened = tokio::fs::File::open(file).await?;
        let body = reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(opened));
        let length = len.to_string();
        let builder = self
            .request(reqwest::Method::PUT, &self.path_of(key), &[], &[("content-length", &length)], sha256)
            .timeout(TRANSFER_TIMEOUT)
            .body(body);
        Self::send(builder).await.map(|_| ())
    }

    /// Uploads a few bytes, held in memory: a thumbnail.
    pub async fn put_bytes(&self, key: &str, bytes: Vec<u8>) -> Result<(), S3Error> {
        let sha256 = hex(&Sha256::digest(&bytes));
        let length = bytes.len().to_string();
        let builder = self
            .request(reqwest::Method::PUT, &self.path_of(key), &[], &[("content-length", &length)], &sha256)
            .body(bytes);
        Self::send(builder).await.map(|_| ())
    }

    /// The object, its body still to be read.
    pub async fn get(&self, key: &str) -> Result<reqwest::Response, S3Error> {
        let builder = self
            .request(reqwest::Method::GET, &self.path_of(key), &[], &[], EMPTY_SHA256)
            .timeout(TRANSFER_TIMEOUT);
        Self::send(builder).await
    }

    /// The version ids of exactly this key, delete markers included.
    pub async fn versions(&self, key: &str) -> Result<Vec<String>, S3Error> {
        let builder = self.request(
            reqwest::Method::GET,
            &format!("/{}", self.bucket),
            &[("versions", ""), ("prefix", key)],
            &[],
            EMPTY_SHA256,
        );
        let body = Self::send(builder).await?.text().await.map_err(|e| S3Error::Transport(e.to_string()))?;
        Ok(versions_of(&body, key))
    }

    /// Every version of every key under `prefix`, as (key, version id). For
    /// checking that a prefix is empty, and emptying one a test made.
    pub async fn versions_under(&self, prefix: &str) -> Result<Vec<(String, String)>, S3Error> {
        let mut found = Vec::new();
        let (mut key_marker, mut version_marker) = (String::new(), String::new());
        for _ in 0..1000 {
            let mut query = vec![("versions", ""), ("prefix", prefix)];
            if !key_marker.is_empty() {
                query.push(("key-marker", &key_marker));
                query.push(("version-id-marker", &version_marker));
            }
            let builder = self.request(reqwest::Method::GET, &format!("/{}", self.bucket), &query, &[], EMPTY_SHA256);
            let body = Self::send(builder).await?.text().await.map_err(|e| S3Error::Transport(e.to_string()))?;
            found.extend(all_versions(&body));
            if between(&body, "<IsTruncated>", "</IsTruncated>") != Some("true") {
                return Ok(found);
            }
            key_marker = between(&body, "<NextKeyMarker>", "</NextKeyMarker>").unwrap_or("").to_owned();
            version_marker = between(&body, "<NextVersionIdMarker>", "</NextVersionIdMarker>").unwrap_or("").to_owned();
            if key_marker.is_empty() {
                return Err(S3Error::Malformed("a truncated listing with no marker to go on from"));
            }
        }
        Err(S3Error::Malformed("a listing that never ended"))
    }

    /// Deletes one version for good. 204 whether or not it was there.
    pub async fn delete_version(&self, key: &str, version: &str) -> Result<(), S3Error> {
        let builder = self.request(reqwest::Method::DELETE, &self.path_of(key), &[("versionId", version)], &[], EMPTY_SHA256);
        Self::send(builder).await.map(|_| ())
    }

    /// Deletes every version of a key, which is what deleting an object means
    /// in a bucket that keeps versions. Nothing there is not an error.
    pub async fn delete_all_versions(&self, key: &str) -> Result<(), S3Error> {
        // A key here has one version, or two while a replacement is in flight;
        // the loop is for a listing cut short, and stops either way.
        for _ in 0..10 {
            let versions = self.versions(key).await?;
            if versions.is_empty() {
                return Ok(());
            }
            for version in &versions {
                self.delete_version(key, version).await?;
            }
        }
        Err(S3Error::Malformed("versions kept appearing after being deleted"))
    }
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    let end = text[start..].find(close)? + start;
    Some(&text[start..end])
}

/// Every (key, version id) in a ListObjectVersions answer.
fn all_versions(xml: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for tag in ["Version", "DeleteMarker"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let mut rest = xml;
        while let Some(start) = rest.find(&open) {
            let after = &rest[start + open.len()..];
            let Some(end) = after.find(&close) else { break };
            let entry = &after[..end];
            if let (Some(key), Some(version)) = (between(entry, "<Key>", "</Key>"), between(entry, "<VersionId>", "</VersionId>")) {
                found.push((key.to_owned(), version.to_owned()));
            }
            rest = &after[end + close.len()..];
        }
    }
    found
}

/// The version ids in a ListObjectVersions answer, for exactly `key`. Keys and
/// version ids here are letters, digits, `-`, `_` and `/`, so no XML escaping
/// can stand between them and a plain search.
fn versions_of(xml: &str, key: &str) -> Vec<String> {
    let mut found = Vec::new();
    for tag in ["Version", "DeleteMarker"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let mut rest = xml;
        while let Some(start) = rest.find(&open) {
            let after = &rest[start + open.len()..];
            let Some(end) = after.find(&close) else { break };
            let entry = &after[..end];
            if between(entry, "<Key>", "</Key>") == Some(key)
                && let Some(version) = between(entry, "<VersionId>", "</VersionId>")
            {
                found.push(version.to_owned());
            }
            rest = &after[end + close.len()..];
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    // The examples in AWS's "Signature Calculations for the Authorization
    // Header: Transferring Payload in a Single Chunk", Amazon S3 API
    // Reference: same keys, same request, same signature.
    fn example() -> Signer {
        Signer::new("AKIAIOSFODNN7EXAMPLE", "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", "us-east-1")
    }

    fn signature(headers: &[(String, String)]) -> String {
        let auth = &headers.iter().find(|(n, _)| n == "authorization").unwrap().1;
        auth.rsplit("Signature=").next().unwrap().to_owned()
    }

    #[test]
    fn get_object_matches_aws_example() {
        let h = example().sign_at(
            "GET",
            "examplebucket.s3.amazonaws.com",
            "/test.txt",
            &[],
            &[("Range", "bytes=0-9")],
            EMPTY_SHA256,
            "20130524T000000Z",
        );
        assert_eq!(signature(&h), "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41");
    }

    #[test]
    fn put_object_matches_aws_example() {
        let payload = hex(&Sha256::digest(b"Welcome to Amazon S3."));
        assert_eq!(payload, "44ce7dd67c959e0d3524ffac1771dfbba87d2b6b4b4e99e42034a8b803f8b072");
        let h = example().sign_at(
            "PUT",
            "examplebucket.s3.amazonaws.com",
            "/test$file.text",
            &[],
            &[("Date", "Fri, 24 May 2013 00:00:00 GMT"), ("x-amz-storage-class", "REDUCED_REDUNDANCY")],
            &payload,
            "20130524T000000Z",
        );
        assert_eq!(signature(&h), "98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd");
    }

    #[test]
    fn a_bare_query_parameter_matches_aws_example() {
        let h = example().sign_at("GET", "examplebucket.s3.amazonaws.com", "/", &[("lifecycle", "")], &[], EMPTY_SHA256, "20130524T000000Z");
        assert_eq!(signature(&h), "fea454ca298b7da1c68078a5d1bdbfbbe0d65c699e0f91ac7a200a0136783543");
    }

    #[test]
    fn query_parameters_are_sorted_and_match_aws_example() {
        let h = example().sign_at(
            "GET",
            "examplebucket.s3.amazonaws.com",
            "/",
            &[("prefix", "J"), ("max-keys", "2")],
            &[],
            EMPTY_SHA256,
            "20130524T000000Z",
        );
        assert_eq!(signature(&h), "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7");
    }

    #[test]
    fn dates_are_utc_and_right_across_leap_years() {
        let at = |secs: u64| amz_date(UNIX_EPOCH + Duration::from_secs(secs));
        assert_eq!(at(0), "19700101T000000Z");
        assert_eq!(at(1_369_353_600), "20130524T000000Z");
        assert_eq!(at(951_782_400), "20000229T000000Z");
        assert_eq!(at(1_791_456_215), "20261008T104335Z");
        assert_eq!(at(4_102_444_799), "20991231T235959Z");
    }

    #[test]
    fn versions_are_read_for_exactly_the_key() {
        let xml = "<ListVersionsResult><Version><Key>a/b/c</Key><VersionId>v1</VersionId></Version>\
                   <Version><Key>a/b/cd</Key><VersionId>other</VersionId></Version>\
                   <DeleteMarker><Key>a/b/c</Key><VersionId>m1</VersionId></DeleteMarker></ListVersionsResult>";
        assert_eq!(versions_of(xml, "a/b/c"), vec!["v1".to_owned(), "m1".to_owned()]);
        assert!(versions_of("<ListVersionsResult></ListVersionsResult>", "a/b/c").is_empty());
    }
}
