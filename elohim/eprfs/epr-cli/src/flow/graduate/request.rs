//! What the caller supplies, and nothing else (the contract's §2, row 1).

use std::collections::BTreeMap;
use std::fmt;

use base64::Engine;
use elohim_epr::Reach;
use eprfs_core::{BlobCid, DerivationKey};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::location;
use super::refusal::{Code, Refusal};

/// The fields, as the command's flags spell them. `method`, `input-form` and `input` are the
/// derivation.
pub const FIELDS: [&str; 6] = [
    "result-action",
    "method",
    "input-form",
    "input",
    "output",
    "target-reach",
];

/// A Holochain hash in its printed form: `u`, then the base64url of 39 bytes of which the first
/// three say what is hashed and the last four are the location of the 32 between them. `None` for
/// anything else, so a hash is parsed from one spelling only.
fn printed_hash(text: &str, kind: [u8; 3]) -> Option<String> {
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(text.strip_prefix('u')?)
        .ok()?;
    let core: &[u8; 32] = bytes.strip_prefix(&kind)?.first_chunk()?;
    (bytes.len() == 39 && bytes.ends_with(&location::of(core))).then(|| text.to_string())
}

/// The action hash of a record, `uhCkk…`. Also what names a space and a person, whose identity is
/// the action that created their `Human`.
///
/// Its order is the byte order of the printed text, base64url included, and not of the 39 bytes the
/// text stands for: the two differ. A group of identities is named by its lowest under this order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct ActionHash(String);

impl From<ActionHash> for String {
    fn from(hash: ActionHash) -> Self {
        hash.0
    }
}

impl TryFrom<String> for ActionHash {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        Self::parse(&text).ok_or_else(|| format!("`{text}` is not one"))
    }
}

impl ActionHash {
    pub fn parse(text: &str) -> Option<Self> {
        printed_hash(text, [0x84, 0x29, 0x24]).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ActionHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An agent key, `uhCAk…`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct AgentKey(String);

impl From<AgentKey> for String {
    fn from(hash: AgentKey) -> Self {
        hash.0
    }
}

impl TryFrom<String> for AgentKey {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        Self::parse(&text).ok_or_else(|| format!("`{text}` is not one"))
    }
}

impl AgentKey {
    pub fn parse(text: &str) -> Option<Self> {
        printed_hash(text, [0x84, 0x20, 0x24]).map(Self)
    }

    /// Whether `signature` is this key's Ed25519 signature over `bytes`.
    pub fn signed(&self, bytes: &[u8], signature: &[u8]) -> bool {
        let text = self.0.strip_prefix('u').unwrap_or_default();
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(text);
        let raw = raw.unwrap_or_default();
        let key = raw.get(3..).and_then(|rest| rest.first_chunk());
        key.is_some_and(|key| elohim_epr::proof::verify(key, bytes, signature))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for AgentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One request to widen the reach of one output of one derivation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub result_action: ActionHash,
    pub derivation: DerivationKey,
    pub output: BlobCid,
    pub target_reach: Reach,
}

/// Read a command line where each field is a flag with one value.
fn flags(args: &[String]) -> Result<Vec<(&str, &str)>, Refusal> {
    args.chunks(2)
        .map(|pair| match pair {
            [flag, value] => flag
                .strip_prefix("--")
                .map(|name| (name, value.as_str()))
                .ok_or_else(|| malformed(format!("`{flag}` is not a field of a request"))),
            _ => Err(malformed(format!("`{}` has no value", pair.concat()))),
        })
        .collect()
}

/// The one field of `witness` and `mint`: the decision's address.
pub(super) fn decision_from_args(args: &[String]) -> Result<BlobCid, Refusal> {
    let cid = match flags(args).as_deref() {
        Ok([("decision", cid)]) => BlobCid::parse(cid).ok(),
        _ => None,
    };
    cid.ok_or_else(|| Refusal {
        code: Code::MalformedInput,
        at: args.join(" ").into(),
        cure: Some("give --decision and the CID of a proposed decision, and nothing else"),
    })
}

impl Request {
    /// Read the caller's fields from the command line, where each is a flag with one value.
    pub fn from_args(args: &[String]) -> Result<Self, Refusal> {
        Self::from_fields(flags(args)?)
    }

    /// Read the caller's fields. A field that is missing, unknown, given twice or does not parse
    /// is refused; all eight reach names parse, and a narrow one is refused later as
    /// `no-wider-reach`.
    pub fn from_fields<'a>(
        given: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<Self, Refusal> {
        let mut fields: BTreeMap<&str, &str> = BTreeMap::new();
        for (name, value) in given {
            if !FIELDS.contains(&name) {
                return Err(malformed(format!("`{name}` is not a field of a request")));
            }
            if fields.insert(name, value).is_some() {
                return Err(malformed(format!("`{name}` is given twice")));
            }
        }
        let field = |name: &str| {
            fields
                .get(name)
                .copied()
                .ok_or_else(|| malformed(format!("`{name}` is missing")))
        };
        let [result_action, method, input_form, input, output, target_reach] = FIELDS;
        let unread = |name: &str| malformed(format!("`{name}` does not parse"));
        Ok(Self {
            result_action: ActionHash::parse(field(result_action)?)
                .ok_or_else(|| unread(result_action))?,
            derivation: serde_json::from_value(json!({
                "method": field(method)?,
                "input": { "form": field(input_form)?, "cid": field(input)? },
            }))
            .map_err(|error| malformed(format!("the derivation does not parse: {error}")))?,
            output: BlobCid::parse(field(output)?).map_err(|_| unread(output))?,
            target_reach: serde_json::from_value(Value::from(field(target_reach)?))
                .map_err(|_| unread(target_reach))?,
        })
    }
}

fn malformed(at: String) -> Refusal {
    Refusal {
        code: Code::MalformedInput,
        at: at.into(),
        cure: Some("a request is --result-action, --method, --input-form, --input, --output and --target-reach, each once"),
    }
}
