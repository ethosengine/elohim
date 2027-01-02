//! Who is calling, said by this doorway and signed: the `X-Elohim-Caller`
//! header on a write this doorway sends to a storage node.
//!
//! A name in a plain header is only a claim. A statement is checkable: it is a
//! compact JWS made with this doorway's node key, for one request, to one node,
//! for one minute. It says what this doorway verified itself (a sign-in it
//! issued, its operator credential, the seed key) and nothing else: a caller who
//! proved nothing is stated as nobody, never guessed from where they connected.
//!
//! The statement, exactly:
//! - three base64url segments without padding, `header.claims.signature`; the
//!   signed bytes are the ASCII of `header.claims`;
//! - header `{"typ":"elohim-caller+jwt","alg":"EdDSA","kid":…}`. `typ` keeps it
//!   apart from a session's `dpop+jwt` proof, so neither passes for the other.
//!   `kid` is the doorway's public key itself, base64url, the same text as `x`
//!   in `/.well-known/doorway-keys`;
//! - claims `{aud, sub, key?, role?, htm, htu, bsh?, iat, jti}`: `aud` the
//!   `peerId` the node states at `/p2p/status`; `sub` the person's id or null;
//!   `key` a person's agent key; `role` `seed` or `operator`; `htm`, `htu`,
//!   `bsh`, `iat`, `jti` as `consent_grant::dpop` defines them. `bsh` is left
//!   out only for blob and shard bytes, which their own address already binds.
//!
//! Method, path and body are read from the request that is about to be sent,
//! not from what the caller sent, so a rewritten path is stated as the node
//! receives it.
//!
//! Nothing is stored. A statement is passing state; without one (no node key, a
//! node that does not say who it is) the write goes as it did before.

use std::time::{Duration, Instant};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use dashmap::DashMap;
use ed25519_dalek::{Signer as _, SigningKey};
use hyper::Method;
use reqwest::header::{HeaderName, HeaderValue, FORWARDED};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tracing::{debug, warn};

/// The header a statement travels in. Only this doorway writes it.
pub const CALLER_HEADER: HeaderName = HeaderName::from_static("x-elohim-caller");
/// The statement's own JWS type.
pub const STATEMENT_TYP: &str = "elohim-caller+jwt";

/// How long a node's stated id is used before it is asked again.
const PEER_ID_FRESH: Duration = Duration::from_secs(300);
/// How long to leave a node alone after it did not say who it is.
const PEER_ID_RETRY: Duration = Duration::from_secs(30);
/// The longest a write waits for a node to say who it is.
const PEER_ID_TIMEOUT: Duration = Duration::from_secs(2);

/// A standing the caller proved with a credential, beside being a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CallerRole {
    Seed,
    Operator,
}

/// What this doorway verified about a caller. The default is nobody.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Caller {
    /// The person's id, as their sign-in states it.
    pub person: Option<String>,
    /// The person's agent key.
    pub agent_key: Option<String>,
    pub role: Option<CallerRole>,
}

/// Everything needed to state one caller to any storage node.
#[derive(Debug, Clone)]
pub struct Voucher<'a> {
    pub key: &'a SigningKey,
    pub peers: &'a PeerIds,
    pub caller: Caller,
}

/// Is this a method a statement goes with? Reads carry none.
pub fn states_caller(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// The ids storage nodes state for themselves, by origin. In memory only:
/// rebuilt by asking.
#[derive(Debug, Default)]
pub struct PeerIds {
    known: DashMap<String, std::sync::Arc<tokio::sync::Mutex<PeerId>>>,
}

#[derive(Debug, Default)]
struct PeerId {
    id: Option<String>,
    ask_again: Option<Instant>,
}

impl PeerIds {
    /// The id of the node `url` reaches, asking it when it is not known or no
    /// longer fresh. One caller asks; the others wait for that answer.
    async fn of(&self, url: &reqwest::Url) -> Option<String> {
        let origin = url.origin().ascii_serialization();
        // Cloned out so no map lock is held across the wait.
        let slot = self.known.entry(origin.clone()).or_default().clone();
        let mut peer = slot.lock().await;
        if peer.ask_again.is_some_and(|at| Instant::now() < at) {
            return peer.id.clone();
        }
        let wait = match ask_peer_id(&origin).await {
            Ok(id) => {
                let wait = if id.is_some() {
                    PEER_ID_FRESH
                } else {
                    PEER_ID_RETRY
                };
                peer.id = id;
                wait
            }
            // Unreachable is not a changed identity: the last answer stands.
            Err(e) => {
                warn!(origin = %origin, error = %e, "storage did not say which node it is");
                PEER_ID_RETRY
            }
        };
        peer.ask_again = Some(Instant::now() + wait);
        peer.id.clone()
    }
}

/// `Ok(None)` is a node that answered and has no id (its p2p side is off).
async fn ask_peer_id(origin: &str) -> Result<Option<String>, reqwest::Error> {
    let status: serde_json::Value = reqwest::Client::new()
        .get(format!("{origin}/p2p/status"))
        .timeout(PEER_ID_TIMEOUT)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(status["peerId"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_string))
}

#[derive(Serialize)]
struct Header<'a> {
    typ: &'a str,
    alg: &'a str,
    kid: &'a str,
}

#[derive(Serialize)]
struct Claims<'a> {
    aud: &'a str,
    sub: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<CallerRole>,
    htm: &'a str,
    htu: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    bsh: Option<String>,
    iat: i64,
    jti: String,
}

/// What a request states about itself.
struct Act<'a> {
    method: &'a str,
    path: &'a str,
    body_hash: Option<String>,
}

/// Do these bytes carry their own address in the path?
fn is_addressed_bytes(path: &str) -> bool {
    path.starts_with("/blob/") || path.starts_with("/shard/")
}

fn act_of(request: &reqwest::Request) -> Option<Act<'_>> {
    let path = request.url().path();
    let body_hash = if is_addressed_bytes(path) {
        None
    } else {
        // A body that is not in memory cannot be bound, so it is not vouched for.
        let bytes = match request.body() {
            Some(body) => body.as_bytes()?,
            None => &[],
        };
        Some(URL_SAFE_NO_PAD.encode(Sha256::digest(bytes)))
    };
    Some(Act {
        method: request.method().as_str(),
        path,
        body_hash,
    })
}

fn sign(key: &SigningKey, caller: &Caller, aud: &str, act: Act<'_>) -> Option<String> {
    let segment = |json: serde_json::Result<Vec<u8>>| json.ok().map(|j| URL_SAFE_NO_PAD.encode(j));
    let kid = URL_SAFE_NO_PAD.encode(key.verifying_key().as_bytes());
    let header = segment(serde_json::to_vec(&Header {
        typ: STATEMENT_TYP,
        alg: "EdDSA",
        kid: &kid,
    }))?;
    let claims = segment(serde_json::to_vec(&Claims {
        aud,
        sub: caller.person.as_deref(),
        key: caller.agent_key.as_deref(),
        role: caller.role,
        htm: act.method,
        htu: act.path,
        bsh: act.body_hash,
        iat: chrono::Utc::now().timestamp(),
        jti: uuid::Uuid::new_v4().to_string(),
    }))?;
    let signed = format!("{header}.{claims}");
    let signature = URL_SAFE_NO_PAD.encode(key.sign(signed.as_bytes()).to_bytes());
    Some(format!("{signed}.{signature}"))
}

/// Make a request ready for a storage node: whatever it carried as a statement
/// is dropped, and a write gets this doorway's own.
///
/// Call it last, when the body and every header are in place. Each target and
/// each attempt needs its own call: a statement names one node and is used once.
pub async fn state_caller(
    builder: reqwest::RequestBuilder,
    voucher: Option<&Voucher<'_>>,
) -> Result<reqwest::RequestBuilder, reqwest::Error> {
    let (client, request) = builder.build_split();
    let mut request = request?;
    request.headers_mut().remove(CALLER_HEADER);
    if let Some(voucher) = voucher.filter(|_| states_caller(request.method())) {
        match statement_for(&request, voucher).await {
            Some(statement) => {
                request.headers_mut().insert(CALLER_HEADER, statement);
            }
            None => debug!(
                method = %request.method(),
                path = %request.url().path(),
                "write sent without a caller statement"
            ),
        }
    }
    Ok(reqwest::RequestBuilder::from_parts(client, request))
}

/// Send a request to a storage node with the caller stated.
pub async fn send(
    builder: reqwest::RequestBuilder,
    voucher: Option<&Voucher<'_>>,
) -> Result<reqwest::Response, reqwest::Error> {
    state_caller(builder, voucher).await?.send().await
}

/// Send on a request somebody else made: as [`send`], and marked with the
/// standard `Forwarded` header (RFC 7239), so a node on this machine does not
/// take a visitor's request for one made here. Who the visitor is stays out of
/// it: `unknown` is the standard's word for that. What the doorway does of its
/// own accord goes through [`send`].
pub async fn forward(
    builder: reqwest::RequestBuilder,
    voucher: Option<&Voucher<'_>>,
) -> Result<reqwest::Response, reqwest::Error> {
    let (client, request) = builder.build_split();
    let mut request = request?;
    request
        .headers_mut()
        .insert(FORWARDED, HeaderValue::from_static("for=unknown"));
    send(
        reqwest::RequestBuilder::from_parts(client, request),
        voucher,
    )
    .await
}

async fn statement_for(request: &reqwest::Request, voucher: &Voucher<'_>) -> Option<HeaderValue> {
    let act = act_of(request)?;
    let aud = voucher.peers.of(request.url()).await?;
    let statement = sign(voucher.key, &voucher.caller, &aud, act)?;
    let mut value = HeaderValue::from_str(&statement).ok()?;
    value.set_sensitive(true);
    Some(value)
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use ed25519_dalek::{Signature, VerifyingKey};
    use http_body_util::{BodyExt, Full};
    use hyper::body::Bytes;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    pub(crate) struct Received {
        pub method: String,
        pub path: String,
        pub headers: hyper::HeaderMap,
        pub body: Bytes,
    }

    /// A storage node that says who it is and keeps what it is sent.
    #[derive(Clone)]
    pub(crate) struct Node {
        pub url: String,
        pub status_asked: Arc<AtomicUsize>,
        pub received: Arc<Mutex<Vec<Received>>>,
    }

    impl Node {
        /// `peer_id`: what `/p2p/status` answers; `None` answers 503.
        pub(crate) async fn start(peer_id: Option<&'static str>) -> Self {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let node = Self {
                url: format!("http://{}", listener.local_addr().unwrap()),
                status_asked: Arc::default(),
                received: Arc::default(),
            };
            let served = node.clone();
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    let node = served.clone();
                    tokio::spawn(async move {
                        let service = hyper::service::service_fn(
                            move |req: hyper::Request<hyper::body::Incoming>| {
                                let node = node.clone();
                                async move {
                                    Ok::<_, std::convert::Infallible>(
                                        node.answer(req, peer_id).await,
                                    )
                                }
                            },
                        );
                        let _ = hyper::server::conn::http1::Builder::new()
                            .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                            .await;
                    });
                }
            });
            node
        }

        async fn answer(
            &self,
            req: hyper::Request<hyper::body::Incoming>,
            peer_id: Option<&str>,
        ) -> hyper::Response<Full<Bytes>> {
            if req.uri().path() == "/p2p/status" {
                self.status_asked.fetch_add(1, Ordering::SeqCst);
                let (status, body) = match peer_id {
                    Some(id) => (200, serde_json::json!({ "peerId": id }).to_string()),
                    None => (503, "{}".to_string()),
                };
                return hyper::Response::builder()
                    .status(status)
                    .body(Full::new(Bytes::from(body)))
                    .unwrap();
            }
            let (parts, body) = req.into_parts();
            let body = body.collect().await.unwrap().to_bytes();
            self.received.lock().unwrap().push(Received {
                method: parts.method.to_string(),
                path: parts.uri.path().to_string(),
                headers: parts.headers,
                body,
            });
            hyper::Response::builder()
                .status(200)
                .header("content-type", "application/json")
                .body(Full::new(Bytes::from("{}")))
                .unwrap()
        }

        /// The one write received since the last look.
        pub(crate) fn take_write(&self) -> Received {
            let mut writes: Vec<Received> = std::mem::take(&mut *self.received.lock().unwrap())
                .into_iter()
                .filter(|r| r.method != "GET")
                .collect();
            assert_eq!(writes.len(), 1, "exactly one write");
            writes.remove(0)
        }

        pub(crate) fn last(&self) -> Received {
            self.received.lock().unwrap().pop().expect("a request")
        }
    }

    /// Check a received request's statement the way a node would, and return
    /// its claims.
    pub(crate) fn read(
        received: &Received,
        key: &VerifyingKey,
        aud: &str,
    ) -> Result<serde_json::Value, &'static str> {
        let mut all = received.headers.get_all(CALLER_HEADER).iter();
        let statement = all.next().ok_or("no statement")?;
        if all.next().is_some() {
            return Err("two statements");
        }
        let parts: Vec<&str> = statement.to_str().unwrap().split('.').collect();
        let [h, c, s] = parts[..] else {
            return Err("segments");
        };
        let json = |t: &str| -> serde_json::Value {
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(t).unwrap()).unwrap()
        };
        let (header, claims) = (json(h), json(c));
        if header["typ"] != STATEMENT_TYP || header["alg"] != "EdDSA" {
            return Err("typ");
        }
        if header["kid"] != URL_SAFE_NO_PAD.encode(key.as_bytes()) {
            return Err("kid");
        }
        let signature: [u8; 64] = URL_SAFE_NO_PAD.decode(s).unwrap().try_into().unwrap();
        key.verify_strict(
            format!("{h}.{c}").as_bytes(),
            &Signature::from_bytes(&signature),
        )
        .map_err(|_| "signature")?;
        if claims["aud"] != aud {
            return Err("aud");
        }
        if claims["htm"] != received.method.as_str() {
            return Err("method");
        }
        if claims["htu"] != received.path.as_str() {
            return Err("path");
        }
        match claims.get("bsh") {
            None if is_addressed_bytes(&received.path) => {}
            Some(b) if *b == URL_SAFE_NO_PAD.encode(Sha256::digest(&received.body)) => {}
            _ => return Err("body"),
        }
        if (claims["iat"].as_i64().unwrap() - chrono::Utc::now().timestamp()).abs() > 60 {
            return Err("age");
        }
        Ok(claims)
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{read, Node};
    use super::*;
    use std::sync::atomic::Ordering;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn susan() -> Caller {
        Caller {
            person: Some("human-susan".into()),
            agent_key: Some("uhCAkSusan".into()),
            role: None,
        }
    }

    async fn send(builder: reqwest::RequestBuilder, voucher: Option<&Voucher<'_>>) {
        state_caller(builder, voucher)
            .await
            .unwrap()
            .send()
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_write_states_the_person_the_node_and_the_exact_request() {
        let node = Node::start(Some("12D3KooWNode")).await;
        let (key, peers) = (key(), PeerIds::default());
        let voucher = Voucher {
            key: &key,
            peers: &peers,
            caller: susan(),
        };
        let client = reqwest::Client::new();
        let url = format!("{}/db/a%20b/c?x=1", node.url);
        send(client.post(url).body(r#"{"a":1}"#), Some(&voucher)).await;

        let received = node.last();
        let claims = read(&received, &key.verifying_key(), "12D3KooWNode").unwrap();
        assert_eq!(claims["sub"], "human-susan");
        assert_eq!(claims["key"], "uhCAkSusan");
        assert_eq!(claims["htu"], "/db/a%20b/c", "as received, no query");
        assert!(claims.get("role").is_none());
    }

    #[tokio::test]
    async fn nobody_is_stated_as_nobody() {
        let node = Node::start(Some("12D3KooWNode")).await;
        let (key, peers) = (key(), PeerIds::default());
        let voucher = Voucher {
            key: &key,
            peers: &peers,
            caller: Caller::default(),
        };
        let request = reqwest::Client::new().delete(format!("{}/db/x", node.url));
        send(request, Some(&voucher)).await;

        let claims = read(&node.last(), &key.verifying_key(), "12D3KooWNode").unwrap();
        assert!(claims["sub"].is_null() && claims.as_object().unwrap().contains_key("sub"));
        assert!(claims.get("key").is_none() && claims.get("role").is_none());
    }

    #[tokio::test]
    async fn a_statement_holds_for_its_own_request_only() {
        let node = Node::start(Some("12D3KooWNode")).await;
        let (key, peers) = (key(), PeerIds::default());
        let voucher = Voucher {
            key: &key,
            peers: &peers,
            caller: susan(),
        };
        let request = reqwest::Client::new()
            .put(format!("{}/db/x", node.url))
            .body("one");
        send(request, Some(&voucher)).await;
        let sent = node.last();
        let vk = key.verifying_key();
        let but = |change: fn(&mut super::test_support::Received)| {
            let mut other = super::test_support::Received {
                method: sent.method.clone(),
                path: sent.path.clone(),
                headers: sent.headers.clone(),
                body: sent.body.clone(),
            };
            change(&mut other);
            read(&other, &vk, "12D3KooWNode").unwrap_err()
        };
        assert_eq!(but(|r| r.method = "DELETE".into()), "method");
        assert_eq!(but(|r| r.path = "/db/y".into()), "path");
        assert_eq!(but(|r| r.body = "two".into()), "body");
        assert_eq!(read(&sent, &vk, "12D3KooWOther").unwrap_err(), "aud");
        let stranger = SigningKey::from_bytes(&[8; 32]).verifying_key();
        assert_eq!(read(&sent, &stranger, "12D3KooWNode").unwrap_err(), "kid");
    }

    #[tokio::test]
    async fn every_send_is_a_new_statement() {
        let node = Node::start(Some("12D3KooWNode")).await;
        let (key, peers) = (key(), PeerIds::default());
        let voucher = Voucher {
            key: &key,
            peers: &peers,
            caller: susan(),
        };
        let mut seen = Vec::new();
        for _ in 0..2 {
            let request = reqwest::Client::new().post(format!("{}/db/x", node.url));
            send(request, Some(&voucher)).await;
            let claims = read(&node.last(), &key.verifying_key(), "12D3KooWNode").unwrap();
            seen.push(claims["jti"].as_str().unwrap().to_string());
        }
        assert_ne!(seen[0], seen[1]);
        assert_eq!(
            node.status_asked.load(Ordering::SeqCst),
            1,
            "asked once, kept"
        );
    }

    #[tokio::test]
    async fn a_statement_already_on_the_request_never_survives() {
        let node = Node::start(Some("12D3KooWNode")).await;
        let (key, peers) = (key(), PeerIds::default());
        let voucher = Voucher {
            key: &key,
            peers: &peers,
            caller: susan(),
        };
        let client = reqwest::Client::new();
        let forged = |b: reqwest::RequestBuilder| {
            b.header("X-Elohim-Caller", "a.b.c")
                .header("x-elohim-caller", "d.e.f")
        };
        let url = format!("{}/db/x", node.url);

        send(forged(client.post(&url)), Some(&voucher)).await;
        read(&node.last(), &key.verifying_key(), "12D3KooWNode").unwrap();
        for request in [client.post(&url), client.get(&url)] {
            send(forged(request), None).await;
            assert!(!node.last().headers.contains_key(CALLER_HEADER));
        }
        send(forged(client.get(&url)), Some(&voucher)).await;
        assert!(!node.last().headers.contains_key(CALLER_HEADER), "a read");
    }

    #[tokio::test]
    async fn a_forwarded_request_is_marked_once_and_names_nobody() {
        let node = Node::start(Some("12D3KooWNode")).await;
        let client = reqwest::Client::new();
        let url = format!("{}/db/x", node.url);
        for request in [client.get(&url), client.post(&url)] {
            let request = request.header("Forwarded", "for=192.0.2.7;proto=https");
            forward(request, None).await.unwrap();
            let received = node.last();
            let marks: Vec<_> = received.headers.get_all("forwarded").iter().collect();
            assert_eq!(marks, ["for=unknown"]);
        }
        super::send(client.post(&url), None).await.unwrap();
        assert!(
            !node.last().headers.contains_key("forwarded"),
            "its own act"
        );
    }

    #[tokio::test]
    async fn addressed_bytes_leave_the_body_hash_out_and_nothing_else_does() {
        let node = Node::start(Some("12D3KooWNode")).await;
        let (key, peers) = (key(), PeerIds::default());
        let voucher = Voucher {
            key: &key,
            peers: &peers,
            caller: susan(),
        };
        for (path, bound) in [
            ("/blob/bafkr4i", false),
            ("/shard/bafkr4i", false),
            ("/blobs", true),
            ("/db/blob/x", true),
        ] {
            let request = reqwest::Client::new()
                .put(format!("{}{path}", node.url))
                .body("bytes");
            send(request, Some(&voucher)).await;
            let claims = read(&node.last(), &key.verifying_key(), "12D3KooWNode").unwrap();
            assert_eq!(claims.get("bsh").is_some(), bound, "{path}");
        }
    }

    #[tokio::test]
    async fn a_node_that_does_not_say_who_it_is_gets_the_write_without_a_statement() {
        let node = Node::start(None).await;
        let (key, peers) = (key(), PeerIds::default());
        let voucher = Voucher {
            key: &key,
            peers: &peers,
            caller: susan(),
        };
        for _ in 0..2 {
            let request = reqwest::Client::new().post(format!("{}/db/x", node.url));
            send(request, Some(&voucher)).await;
            assert!(!node.last().headers.contains_key(CALLER_HEADER));
        }
        assert_eq!(
            node.status_asked.load(Ordering::SeqCst),
            1,
            "left alone for a while"
        );
    }

    #[tokio::test]
    async fn two_nodes_each_get_their_own_statement() {
        let a = Node::start(Some("12D3KooWA")).await;
        let b = Node::start(Some("12D3KooWB")).await;
        let (key, peers) = (key(), PeerIds::default());
        let voucher = Voucher {
            key: &key,
            peers: &peers,
            caller: susan(),
        };
        for (node, aud) in [(&a, "12D3KooWA"), (&b, "12D3KooWB")] {
            let request = reqwest::Client::new().post(format!("{}/db/x", node.url));
            send(request, Some(&voucher)).await;
            read(&node.last(), &key.verifying_key(), aud).unwrap();
        }
    }
}
