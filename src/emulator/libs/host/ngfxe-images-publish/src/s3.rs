// SPDX-License-Identifier: MPL-2.0

//! An S3 bucket over its REST API (Cloudflare R2, or a local stand-in such as versitygw or MinIO), addressed
//! path-style (`<endpoint>/<bucket>/<key>`). Each request is signed with AWS Signature Version 4, the payload's SHA-256
//! included so the store checks every byte, or presigned (query-string authentication, `X-Amz-Expires`) for a machine
//! without the key.
//!
//! [`sign`] and [`presign`] are pure functions of the request, the credentials and the time, tested against AWS's
//! documented examples. The secret stays in memory: a URL carries only a presigned link's signature made with it, and
//! nothing prints it.

use std::fmt;

use ngfxe_bytes::percent;
use ngfxe_digest::{Hex, hmac_sha256, sha256};

/// A store's access key, read at run time from the environment or a file. `Debug` leaves the secret out.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    /// The access key's id.
    pub key_id: String,
    /// Its secret.
    pub secret: String,
}

/// The access key's id, a variable of the host's table (`ngfxe_host::roots`).
pub const KEY_ID_VAR: &str = "NGFXE_S3_ACCESS_KEY_ID";
/// Its secret.
pub const SECRET_VAR: &str = "NGFXE_S3_SECRET_ACCESS_KEY";
/// A file holding the secret, read when [`SECRET_VAR`] is not set.
pub const SECRET_FILE_VAR: &str = "NGFXE_S3_SECRET_ACCESS_KEY_FILE";
/// The store's region, when a flag does not say.
pub const REGION_VAR: &str = "NGFXE_S3_REGION";
/// The region when nothing says: R2's.
const REGION_DEFAULT: &str = "auto";

/// `name`'s value, `None` when it is unset, blank or not UTF-8.
fn env_text(name: &str) -> Option<String> {
    ngfxe_host::roots::read_env(name)
        .and_then(|v| v.into_string().ok())
        .filter(|v| !v.trim().is_empty())
}

impl Credentials {
    /// The key from the environment: the id from [`KEY_ID_VAR`] (trimmed), the secret from [`SECRET_VAR`], else from
    /// the file [`SECRET_FILE_VAR`] names (trimmed).
    ///
    /// # Errors
    /// Not set (the message names the variables); the secret's file not read.
    pub fn from_env() -> Result<Credentials, String> {
        let key_id = env_text(KEY_ID_VAR);
        let secret = match (env_text(SECRET_VAR), env_text(SECRET_FILE_VAR)) {
            (Some(s), _) => Some(s),
            (None, Some(f)) => Some(
                std::fs::read_to_string(&f)
                    .map_err(|e| format!("{SECRET_FILE_VAR}={f}: {e}"))?
                    .trim()
                    .to_owned(),
            ),
            (None, None) => None,
        };
        match (key_id, secret) {
            (Some(key_id), Some(secret)) if !secret.is_empty() => Ok(Credentials {
                key_id: key_id.trim().to_owned(),
                secret,
            }),
            _ => Err(format!(
                "the store's key goes in {KEY_ID_VAR} and {SECRET_VAR} (or {SECRET_FILE_VAR}, a file holding the secret)"
            )),
        }
    }
}

/// The store's region: `flag`, else [`REGION_VAR`], else `auto` (R2's).
#[must_use]
pub fn region(flag: Option<&str>) -> String {
    flag.map(str::to_owned)
        .or_else(|| env_text(REGION_VAR))
        .unwrap_or_else(|| REGION_DEFAULT.to_owned())
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("key_id", &self.key_id)
            .finish_non_exhaustive()
    }
}

/// The SHA-256 of an empty payload (a `GET`'s, a `HEAD`'s).
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// A presigned request's payload, which the signature does not cover.
pub const UNSIGNED: &str = "UNSIGNED-PAYLOAD";

/// AWS's URI encoding (`UriEncode`): every byte but the unreserved (`A-Z a-z 0-9 - . _ ~`) as `%XX`, and `/` kept in a
/// path.
#[must_use]
fn uri_encode(s: &str, path: bool) -> String {
    percent::encode(s.as_bytes(), |b| percent::unreserved(b) || (path && b == b'/'))
}

/// `YYYYMMDDTHHMMSSZ` of a count of seconds since 1970.
#[must_use]
fn amz_date(unix: u64) -> String {
    let (y, mo, d, h, mi, s) = ngfxe_host::clock::civil(unix);
    format!("{y:04}{mo:02}{d:02}T{h:02}{mi:02}{s:02}Z")
}

/// The signing key of a day, region and service (`kSigning`).
fn signing_key(secret: &str, date: &str, region: &str, service: &str) -> [u8; 32] {
    let k_date = hmac_sha256(format!("AWS4{secret}").as_bytes(), date.as_bytes());
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, service.as_bytes());
    hmac_sha256(&k_service, b"aws4_request")
}

/// A request to sign: what Signature Version 4 covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request<'a> {
    /// `GET`, `PUT`, `HEAD`.
    pub method: &'a str,
    /// The `Host` header's value (with its port when it is not the scheme's).
    pub host: &'a str,
    /// The path, not yet encoded (`/bucket/files/ab.nor.gz`).
    pub path: &'a str,
    /// The query's parameters, not yet encoded.
    pub query: &'a [(&'a str, &'a str)],
    /// The headers signed besides `host`, `x-amz-content-sha256` and `x-amz-date` (names lower case).
    pub headers: &'a [(&'a str, &'a str)],
    /// The payload's SHA-256 in hexadecimal (an empty payload's for none).
    pub payload_sha256: &'a str,
}

/// The canonical query string: each name and value encoded, sorted by name then value.
fn canonical_query(q: &[(&str, &str)]) -> String {
    let mut parts: Vec<(String, String)> = q
        .iter()
        .map(|(k, v)| (uri_encode(k, false), uri_encode(v, false)))
        .collect();
    parts.sort();
    parts
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// The string to sign at `when` (`YYYYMMDDTHHMMSSZ`) and the signed headers' names.
fn string_to_sign(
    r: &Request<'_>,
    headers: &[(String, String)],
    when: &str,
    scope: &str,
    query: &str,
) -> (String, String) {
    let mut hs: Vec<(String, String)> = headers.to_vec();
    hs.sort();
    let canonical_headers: String = hs.iter().map(|(k, v)| format!("{k}:{}\n", v.trim())).collect();
    let signed: String = hs.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(";");
    let canonical = format!(
        "{}\n{}\n{query}\n{canonical_headers}\n{signed}\n{}",
        r.method,
        uri_encode(r.path, true),
        r.payload_sha256
    );
    let sts = format!(
        "AWS4-HMAC-SHA256\n{when}\n{scope}\n{}",
        Hex(&sha256(canonical.as_bytes()))
    );
    (sts, signed)
}

/// The headers [`sign`] adds to a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    /// `x-amz-date`.
    pub date: String,
    /// `x-amz-content-sha256`.
    pub content_sha256: String,
    /// `Authorization`.
    pub authorization: String,
}

/// Signs `r` for `region`'s service `s3` at `unix` (Signature Version 4, the `Authorization` header).
#[must_use]
pub fn sign(r: &Request<'_>, creds: &Credentials, region: &str, unix: u64) -> Signed {
    let when = amz_date(unix);
    let date = &when[..8];
    let scope = format!("{date}/{region}/s3/aws4_request");
    let mut headers: Vec<(String, String)> = vec![
        (String::from("host"), r.host.to_owned()),
        (String::from("x-amz-content-sha256"), r.payload_sha256.to_owned()),
        (String::from("x-amz-date"), when.clone()),
    ];
    headers.extend(r.headers.iter().map(|(k, v)| (k.to_ascii_lowercase(), (*v).to_owned())));
    let (sts, signed) = string_to_sign(r, &headers, &when, &scope, &canonical_query(r.query));
    let sig = hmac_sha256(&signing_key(&creds.secret, date, region, "s3"), sts.as_bytes());
    Signed {
        date: when.clone(),
        content_sha256: r.payload_sha256.to_owned(),
        authorization: format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={}",
            creds.key_id,
            Hex(&sig)
        ),
    }
}

/// A presigned URL's query (`X-Amz-*`, the signature last) for `method` on `path` at `host`, good for `expires`
/// seconds from `unix`; only `host` signed, the payload unsigned.
#[must_use]
pub fn presign(
    method: &str,
    host: &str,
    path: &str,
    creds: &Credentials,
    region: &str,
    unix: u64,
    expires: u32,
) -> String {
    let when = amz_date(unix);
    let date = &when[..8];
    let scope = format!("{date}/{region}/s3/aws4_request");
    let credential = format!("{}/{scope}", creds.key_id);
    let exp = expires.to_string();
    let params = [
        ("X-Amz-Algorithm", "AWS4-HMAC-SHA256"),
        ("X-Amz-Credential", credential.as_str()),
        ("X-Amz-Date", when.as_str()),
        ("X-Amz-Expires", exp.as_str()),
        ("X-Amz-SignedHeaders", "host"),
    ];
    let query = canonical_query(&params);
    let r = Request {
        method,
        host,
        path,
        query: &params,
        headers: &[],
        payload_sha256: UNSIGNED,
    };
    let (sts, _) = string_to_sign(&r, &[(String::from("host"), host.to_owned())], &when, &scope, &query);
    let sig = hmac_sha256(&signing_key(&creds.secret, date, region, "s3"), sts.as_bytes());
    format!("{query}&X-Amz-Signature={}", Hex(&sig))
}

/// Why a request to the store failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct S3Error {
    /// `PutObject`, `HeadObject` …
    pub op: &'static str,
    /// The key (or the bucket).
    pub key: String,
    /// The HTTP status; 0 when no answer came.
    pub status: u16,
    /// The store's error code, or the transport's error.
    pub code: String,
}

impl fmt::Display for S3Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.status == 0 {
            write!(f, "{} {}: no answer: {}", self.op, self.key, self.code)
        } else {
            write!(
                f,
                "{} {}: the store answered {} {}",
                self.op, self.key, self.status, self.code
            )
        }
    }
}

impl std::error::Error for S3Error {}

/// What `HeadObject` says of an object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    /// Its size.
    pub size: u64,
    /// Its `ETag`, quotes dropped (a single `PUT`'s: the MD5 of its bytes).
    pub etag: String,
    /// Its `x-amz-meta-sha256`, if it was written with one.
    pub sha256: Option<String>,
}

/// How an object is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Put<'a> {
    /// Its `Content-Type`.
    pub content_type: &'a str,
    /// Its `Cache-Control`, if any.
    pub cache_control: Option<&'a str>,
    /// Never over an object already there (`If-None-Match: *`).
    pub if_absent: bool,
}

/// What a write did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrote {
    /// The object is written.
    Written,
    /// An object is there already (`412`; the write asked `if_absent`): nothing changed.
    Exists,
}

/// The clock a bucket signs by: seconds since 1970 (the caller's: this library reads no clock).
pub type Clock = Box<dyn Fn() -> u64 + Send + Sync>;

/// A bucket at a store, and a prefix its keys are under.
pub struct Bucket {
    /// `http(s)://host[:port]`.
    origin: String,
    /// The `Host` header's value.
    host: String,
    bucket: String,
    /// Its keys' prefix, `a/b/` (empty: none).
    prefix: String,
    region: String,
    creds: Credentials,
    clock: Clock,
    agent: ureq::Agent,
}

impl fmt::Debug for Bucket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bucket")
            .field("origin", &self.origin)
            .field("bucket", &self.bucket)
            .field("prefix", &self.prefix)
            .field("region", &self.region)
            .finish_non_exhaustive()
    }
}

/// A store's location, `http(s)://host[:port]/<bucket>[/<prefix>/]`: its origin, its host, its bucket and its prefix
/// (`a/b/`, or empty).
///
/// # Errors
///
/// It is not one.
fn location(url: &str) -> Result<(String, String, String, String), String> {
    let (scheme, rest) = url
        .split_once("://")
        .filter(|(s, _)| *s == "http" || *s == "https")
        .ok_or_else(|| format!("{url}: a store's URL is http(s)://host/bucket[/prefix]"))?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if host.is_empty() || host.contains('@') {
        return Err(format!("{url}: no host"));
    }
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    let bucket = parts.next().ok_or_else(|| format!("{url}: no bucket"))?.to_owned();
    let prefix: Vec<&str> = parts.collect();
    if prefix.iter().any(|p| *p == "." || *p == "..") {
        return Err(format!("{url}: a prefix may not climb"));
    }
    let prefix = if prefix.is_empty() {
        String::new()
    } else {
        format!("{}/", prefix.join("/"))
    };
    Ok((format!("{scheme}://{host}"), host.to_owned(), bucket, prefix))
}

/// The store's answer; header names are lower case.
struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// The `<Code>` of an S3 error's XML body.
    fn code(&self) -> String {
        let t = String::from_utf8_lossy(&self.body);
        t.split_once("<Code>")
            .and_then(|(_, r)| r.split_once("</Code>"))
            .map_or_else(String::new, |(c, _)| c.chars().take(64).collect())
    }
}

/// Sends `method` to `url` with `headers` and `body`.
fn send(
    agent: &ureq::Agent,
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<Answer, String> {
    let resp = match method {
        "PUT" => {
            let mut r = agent.put(url);
            for (k, v) in headers {
                r = r.header(k.as_str(), v.as_str());
            }
            r.send(body)
        }
        "HEAD" => {
            let mut r = agent.head(url);
            for (k, v) in headers {
                r = r.header(k.as_str(), v.as_str());
            }
            r.call()
        }
        _ => {
            let mut r = agent.get(url);
            for (k, v) in headers {
                r = r.header(k.as_str(), v.as_str());
            }
            r.call()
        }
    }
    .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let headers = resp
        .headers()
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_ascii_lowercase(), v.to_owned())))
        .collect();
    let body = if method == "HEAD" {
        Vec::new()
    } else {
        resp.into_body()
            .into_with_config()
            .limit(ngfxe_images::manifest::FILE_MAX)
            .read_to_vec()
            .map_err(|e| e.to_string())?
    };
    Ok(Answer { status, headers, body })
}

impl Bucket {
    /// The bucket at `url`, path-style `http(s)://host[:port]/<bucket>[/<prefix>]` (R2's
    /// `https://<account>.r2.cloudflarestorage.com/<bucket>`), in `region`, signing with `creds` by `clock`.
    ///
    /// # Errors
    ///
    /// Not a store's URL.
    pub fn new(url: &str, region: &str, creds: Credentials, clock: Clock) -> Result<Bucket, String> {
        let (origin, host, bucket, prefix) = location(url)?;
        let agent = ngfxe_images::net::agent_for(url);
        Ok(Bucket {
            origin,
            host,
            bucket,
            prefix,
            region: region.to_owned(),
            creds,
            clock,
            agent,
        })
    }

    /// The bucket's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.bucket
    }

    /// Its keys' prefix (`a/b/`; empty: none).
    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// Where it is, for people: `http(s)://host/<bucket>/<prefix>`.
    #[must_use]
    pub fn url(&self) -> String {
        format!("{}/{}/{}", self.origin, self.bucket, self.prefix)
    }

    /// `key`'s path at the store (`/<bucket>/<prefix><key>`), not encoded.
    fn path(&self, key: &str) -> String {
        format!("/{}/{}{key}", self.bucket, self.prefix)
    }

    /// `key`'s unsigned URL, as a public bucket serves it.
    #[must_use]
    pub fn url_of(&self, key: &str) -> String {
        format!("{}{}", self.origin, uri_encode(&self.path(key), true))
    }

    /// One signed request.
    fn request(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, &str)],
        extra: &[(&str, &str)],
        body: &[u8],
    ) -> Result<Answer, String> {
        let payload = if body.is_empty() {
            EMPTY_SHA256.to_owned()
        } else {
            Hex(&sha256(body)).to_string()
        };
        let r = Request {
            method,
            host: &self.host,
            path,
            query,
            headers: extra,
            payload_sha256: &payload,
        };
        let s = sign(&r, &self.creds, &self.region, (self.clock)());
        let mut headers: Vec<(String, String)> = vec![
            (String::from("x-amz-date"), s.date),
            (String::from("x-amz-content-sha256"), s.content_sha256),
            (String::from("authorization"), s.authorization),
        ];
        headers.extend(extra.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())));
        let q = canonical_query(query);
        let url = if q.is_empty() {
            format!("{}{}", self.origin, uri_encode(path, true))
        } else {
            format!("{}{}?{q}", self.origin, uri_encode(path, true))
        };
        send(&self.agent, method, &url, &headers, body)
    }

    /// `HeadObject`: the object at `key`, if there is one.
    ///
    /// # Errors
    ///
    /// The store refused, or did not answer.
    pub fn head(&self, key: &str) -> Result<Option<Head>, S3Error> {
        let err = |status, code| S3Error {
            op: "HeadObject",
            key: key.to_owned(),
            status,
            code,
        };
        let a = self
            .request("HEAD", &self.path(key), &[], &[], &[])
            .map_err(|e| err(0, e))?;
        match a.status {
            200 => Ok(Some(Head {
                size: a.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0),
                etag: a.header("etag").unwrap_or_default().trim_matches('"').to_owned(),
                sha256: a.header("x-amz-meta-sha256").map(str::to_owned),
            })),
            404 => Ok(None),
            s => Err(err(s, a.code())),
        }
    }

    /// `GetObject`: the object at `key`, if there is one.
    ///
    /// # Errors
    ///
    /// The store refused, or did not answer.
    pub fn get(&self, key: &str) -> Result<Option<Vec<u8>>, S3Error> {
        let err = |status, code| S3Error {
            op: "GetObject",
            key: key.to_owned(),
            status,
            code,
        };
        let a = self
            .request("GET", &self.path(key), &[], &[], &[])
            .map_err(|e| err(0, e))?;
        match a.status {
            200 => Ok(Some(a.body)),
            404 => Ok(None),
            s => Err(err(s, a.code())),
        }
    }

    /// `PutObject`: `body` at `key`, with its SHA-256 in `x-amz-meta-sha256` and no `Content-Encoding`.
    ///
    /// # Errors
    ///
    /// The store refused, or did not answer.
    pub fn put(&self, key: &str, body: &[u8], how: Put<'_>) -> Result<Wrote, S3Error> {
        let err = |status, code| S3Error {
            op: "PutObject",
            key: key.to_owned(),
            status,
            code,
        };
        let sha = Hex(&sha256(body)).to_string();
        let mut extra: Vec<(&str, &str)> = vec![("content-type", how.content_type), ("x-amz-meta-sha256", &sha)];
        if let Some(c) = how.cache_control {
            extra.push(("cache-control", c));
        }
        if how.if_absent {
            extra.push(("if-none-match", "*"));
        }
        let a = self
            .request("PUT", &self.path(key), &[], &extra, body)
            .map_err(|e| err(0, e))?;
        match a.status {
            200 | 201 | 204 => Ok(Wrote::Written),
            412 if how.if_absent => Ok(Wrote::Exists),
            s => Err(err(s, a.code())),
        }
    }

    /// `CreateBucket`, for a local stand-in (OpenTofu makes the hosted buckets); a bucket we own already is no error.
    ///
    /// # Errors
    ///
    /// The store refused, or did not answer.
    #[cfg(feature = "stand-in")]
    pub fn create(&self) -> Result<(), S3Error> {
        let err = |status, code| S3Error {
            op: "CreateBucket",
            key: self.bucket.clone(),
            status,
            code,
        };
        let a = self
            .request("PUT", &format!("/{}", self.bucket), &[], &[], &[])
            .map_err(|e| err(0, e))?;
        match (a.status, a.code().as_str()) {
            (200, _) | (409, "BucketAlreadyOwnedByYou") => Ok(()),
            (s, c) => Err(err(s, c.to_owned())),
        }
    }

    /// Puts a bucket setting (`PutBucketCors`'s `cors`, `PutBucketPolicy`'s `policy`) for a local stand-in: `body` to
    /// `?<sub>`, with its `Content-MD5`.
    ///
    /// # Errors
    ///
    /// The store refused, or did not answer.
    #[cfg(feature = "stand-in")]
    pub fn configure(&self, sub: &str, body: &[u8], content_type: &str) -> Result<(), S3Error> {
        let err = |status, code| S3Error {
            op: "PutBucket",
            key: format!("{}?{sub}", self.bucket),
            status,
            code,
        };
        let md5 = ngfxe_digest::base64(&ngfxe_digest::md5(body));
        let extra = [("content-md5", md5.as_str()), ("content-type", content_type)];
        let a = self
            .request("PUT", &format!("/{}", self.bucket), &[(sub, "")], &extra, body)
            .map_err(|e| err(0, e))?;
        match a.status {
            200 | 204 => Ok(()),
            s => Err(err(s, a.code())),
        }
    }

    /// A presigned URL for `method` (`GET`, `PUT`) on `key`, good for `expires` seconds.
    #[must_use]
    pub fn presigned(&self, method: &str, key: &str, expires: u32) -> String {
        let path = self.path(key);
        let q = presign(
            method,
            &self.host,
            &path,
            &self.creds,
            &self.region,
            (self.clock)(),
            expires,
        );
        format!("{}{}?{q}", self.origin, uri_encode(&path, true))
    }
}

/// Writes `body` to a presigned `PUT` link.
///
/// # Errors
///
/// The store refused, or did not answer.
pub fn put_presigned(url: &str, body: &[u8], content_type: &str) -> Result<(), String> {
    let agent = ngfxe_images::net::agent_for(url);
    let a = send(
        &agent,
        "PUT",
        url,
        &[(String::from("content-type"), content_type.to_owned())],
        body,
    )?;
    match a.status {
        200 | 201 | 204 => Ok(()),
        s => Err(format!("the store answered {s} {}", a.code())),
    }
}

/// An answer's headers, names lower case.
#[cfg(feature = "stand-in")]
pub type Headers = Vec<(String, String)>;

/// What a presigned (or a public) `GET` link holds, and the answer's headers.
///
/// # Errors
///
/// The store refused, or did not answer.
#[cfg(feature = "stand-in")]
pub fn get_presigned(url: &str, headers: &[(String, String)]) -> Result<(Vec<u8>, Headers), String> {
    let agent = ngfxe_images::net::agent_for(url);
    let a = send(&agent, "GET", url, headers, &[])?;
    match a.status {
        200 => Ok((a.body, a.headers)),
        s => Err(format!("the store answered {s} {}", a.code())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AWS's documented example key (the S3 API reference's Signature Version 4 examples).
    fn example() -> Credentials {
        Credentials {
            key_id: String::from("AKIAIOSFODNN7EXAMPLE"),
            secret: String::from("wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"),
        }
    }

    /// 2013-05-24T00:00:00Z, the examples' time.
    const MAY_24: u64 = 1_369_353_600;

    /// The S3 API reference, "Signature Calculations for the Authorization Header", example "GET Object" \[R\].
    #[test]
    fn a_get_is_signed_as_aws_documents() {
        let r = Request {
            method: "GET",
            host: "examplebucket.s3.amazonaws.com",
            path: "/test.txt",
            query: &[],
            headers: &[("range", "bytes=0-9")],
            payload_sha256: EMPTY_SHA256,
        };
        let s = sign(&r, &example(), "us-east-1", MAY_24);
        assert_eq!(s.date, "20130524T000000Z");
        assert_eq!(
            s.authorization,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
             SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, \
             Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
    }

    /// The same page's example "PUT Object" (a body, a `Date` and a storage class signed, a `$` in the key) \[R\].
    #[test]
    fn a_put_is_signed_as_aws_documents() {
        let body = b"Welcome to Amazon S3.";
        let sha = Hex(&sha256(body)).to_string();
        let r = Request {
            method: "PUT",
            host: "examplebucket.s3.amazonaws.com",
            path: "/test$file.text",
            query: &[],
            headers: &[
                ("date", "Fri, 24 May 2013 00:00:00 GMT"),
                ("x-amz-storage-class", "REDUCED_REDUNDANCY"),
            ],
            payload_sha256: &sha,
        };
        let s = sign(&r, &example(), "us-east-1", MAY_24);
        assert!(
            s.authorization.ends_with(
                "SignedHeaders=date;host;x-amz-content-sha256;x-amz-date;x-amz-storage-class, \
                 Signature=98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd"
            ),
            "{}",
            s.authorization
        );
    }

    /// "Authenticating Requests: Using Query Parameters", its example (a GET for a day) \[R\].
    #[test]
    fn a_presigned_get_is_as_aws_documents() {
        let q = presign(
            "GET",
            "examplebucket.s3.amazonaws.com",
            "/test.txt",
            &example(),
            "us-east-1",
            MAY_24,
            86_400,
        );
        assert_eq!(
            q,
            "X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request\
             &X-Amz-Date=20130524T000000Z&X-Amz-Expires=86400&X-Amz-SignedHeaders=host\
             &X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"
        );
        assert!(
            !format!("{:?}", example()).contains("EXAMPLEKEY"),
            "the secret is never printed"
        );
        assert_eq!(uri_encode("files/a b+c.json", true), "files/a%20b%2Bc.json");
        assert_eq!(uri_encode("a/b~-._é", false), "a%2Fb~-._%C3%A9");
        for b in 0..0x80u8 {
            let s = char::from(b).to_string();
            let kept = b.is_ascii_alphanumeric() || b"-._~".contains(&b);
            let want = if kept { s.clone() } else { format!("%{b:02X}") };
            assert_eq!(uri_encode(&s, false), want, "{b:#04x}");
            let in_path = if b == b'/' { s.clone() } else { want };
            assert_eq!(uri_encode(&s, true), in_path, "{b:#04x} in a path");
        }
    }
}
