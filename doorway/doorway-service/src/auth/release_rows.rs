//! Which content writes belong to the release pipeline.
//!
//! Peers follow releases through ordinary content rows: a release channel
//! (`runtime:…`) and the row of each app it delivers. Publishing to them is the
//! pipeline's act, so it takes the same seed authority as the blob upload and
//! the canonical-head declaration around it.
//!
//! The edge's part only: what a peer accepts is that peer's own decision.

use std::borrow::Cow;

use elohim_views::lamad::{CreateContentInputView, UpdateContentInputView};
use elohim_views::shared::JsonVal;
use hyper::Method;

/// The ids every release channel starts with.
const CHANNEL_PREFIX: &str = "runtime:";

/// The apps the release pipeline delivers: the `slug`s of `appBundles()` in the
/// root `Jenkinsfile`. The two must match
/// (`genesis/orchestrator/released-apps.test.mjs`).
const RELEASED_APPS: &[&str] = &["elohim-host-landing", "lamad-spa"];

/// The metadata keys that bind a row to its channel and its server bundle.
const RELEASE_METADATA_KEYS: &[&str] = &["releaseChannel", "serverBlobCid"];

/// The largest content write read here.
pub(crate) const MAX_CONTENT_WRITE_BYTES: usize = 16 * 1024 * 1024;

fn is_release_row(id: &str) -> bool {
    id.starts_with(CHANNEL_PREFIX) || RELEASED_APPS.contains(&id)
}

fn is_read(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// What follows `content` in `/db/content/…` and in the app-scoped
/// `/db/{app}/content/…`. Both readings are returned when an app is itself
/// named `content`.
fn after_content(path: &str) -> Vec<Vec<&str>> {
    let segments: Vec<&str> = path
        .strip_prefix("/db/")
        .map(|rest| rest.split('/').filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    (0..2)
        .filter(|&at| segments.get(at) == Some(&"content"))
        .map(|at| segments[at + 1..].to_vec())
        .collect()
}

/// The id a path segment names, decoded once and lossily, as storage does.
fn decode_id(segment: &str) -> Cow<'_, str> {
    match urlencoding::decode_binary(segment.as_bytes()) {
        Cow::Borrowed(_) => Cow::Borrowed(segment),
        Cow::Owned(bytes) => Cow::Owned(String::from_utf8_lossy(&bytes).into_owned()),
    }
}

/// Does this path write to a release row, by any method and under any suffix?
pub(crate) fn is_release_row_write(method: &Method, path: &str) -> bool {
    !is_read(method)
        && after_content(path).into_iter().any(|rest| {
            rest.first()
                .is_some_and(|id| is_release_row(&decode_id(id)))
        })
}

/// A content write whose body decides which row, or which fields, it writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContentWrite {
    Create,
    BulkCreate,
    Edit,
}

impl ContentWrite {
    pub(crate) fn of(method: &Method, path: &str) -> Option<Self> {
        after_content(path)
            .into_iter()
            .find_map(|rest| match (method, rest.as_slice()) {
                (&Method::POST, []) => Some(Self::Create),
                (&Method::POST, ["bulk"]) => Some(Self::BulkCreate),
                (&Method::PATCH, [_]) => Some(Self::Edit),
                _ => None,
            })
    }

    /// Does this body write a release row or a release field? Parsed with the
    /// types storage parses it with; `Err` when it is not such a body.
    pub(crate) fn publishes_release(self, body: &[u8]) -> Result<bool, serde_json::Error> {
        Ok(match self {
            Self::Create => creates_release(&serde_json::from_slice(body)?),
            Self::BulkCreate => serde_json::from_slice::<Vec<CreateContentInputView>>(body)?
                .iter()
                .any(creates_release),
            Self::Edit => {
                let edit: UpdateContentInputView = serde_json::from_slice(body)?;
                edit.blob_cid.is_some()
                    || edit.server_blob_cid.is_some()
                    || binds_release(edit.metadata.as_ref())
            }
        })
    }
}

fn creates_release(row: &CreateContentInputView) -> bool {
    is_release_row(&row.id) || row.blob_cid.is_some() || binds_release(row.metadata.as_ref())
}

/// An object naming one of the keys changes it, whatever the value. Anything
/// but an object replaces the metadata whole, those keys included.
fn binds_release(metadata: Option<&JsonVal>) -> bool {
    metadata.is_some_and(|JsonVal(value)| match value.as_object() {
        Some(keys) => RELEASE_METADATA_KEYS.iter().any(|k| keys.contains_key(*k)),
        None => true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn m(method: &str) -> Method {
        Method::from_bytes(method.as_bytes()).unwrap()
    }

    #[test]
    fn a_release_row_is_known_by_the_id_storage_reads() {
        for id in [
            "runtime:app-bundle:alpha:dev",
            "runtime%3Aapp-bundle%3Aalpha%3Adev",
            "runtime%3aapp",
            "%72untime:app",
            "elohim-host-landing",
            "lamad%2Dspa",
        ] {
            for (method, path) in [
                ("PATCH", format!("/db/content/{id}")),
                ("DELETE", format!("/db/content/{id}")),
                ("PUT", format!("/db/content/{id}")),
                ("POST", format!("/db/content/{id}/head")),
                ("POST", format!("/db/content/{id}/schedule")),
                ("PATCH", format!("/db/lamad/content/{id}")),
                ("PATCH", format!("/db//content/{id}")),
                ("PATCH", format!("/db/content/content/{id}")),
            ] {
                assert!(is_release_row_write(&m(method), &path), "{method} {path}");
            }
            for method in ["GET", "HEAD", "OPTIONS"] {
                let path = format!("/db/content/{id}");
                assert!(!is_release_row_write(&m(method), &path), "{method} {path}");
            }
        }
    }

    #[test]
    fn other_rows_are_not_release_rows() {
        for id in [
            "story-1",
            "my-runtime:notes",
            "runtime",
            "lamad-spa-notes",
            // Decoded once, so this is a row whose own name holds a percent.
            "runtime%253Aapp",
            "bad%ff%zz",
        ] {
            let path = format!("/db/content/{id}");
            assert!(!is_release_row_write(&Method::PATCH, &path), "{path}");
        }
        for path in ["/db/content", "/db/content/bulk", "/db/nodes/lamad-spa"] {
            assert!(!is_release_row_write(&Method::POST, path), "{path}");
        }
    }

    #[test]
    fn a_body_is_read_only_where_it_names_the_row_or_its_fields() {
        for (method, path, expected) in [
            ("POST", "/db/content", Some(ContentWrite::Create)),
            ("POST", "/db/content/", Some(ContentWrite::Create)),
            ("POST", "/db/lamad/content", Some(ContentWrite::Create)),
            ("POST", "/db/content/bulk", Some(ContentWrite::BulkCreate)),
            ("PATCH", "/db/content/x", Some(ContentWrite::Edit)),
            ("DELETE", "/db/content/x", None),
            ("POST", "/db/content/x/schedule", None),
            ("GET", "/db/content", None),
            ("POST", "/db/events", None),
        ] {
            assert_eq!(ContentWrite::of(&m(method), path), expected, "{path}");
        }
    }

    #[test]
    fn a_release_field_is_recognised_in_every_form_storage_accepts() {
        for body in [
            json!({"blobCid": "b"}),
            json!({"serverBlobCid": "b"}),
            json!({"metadata": {"releaseChannel": "runtime:x"}}),
            json!({"metadata": {"releaseChannel": null}}),
            json!({"metadata": {"serverBlobCid": "b"}}),
            json!({"metadata": []}),
            json!({"metadata": "x"}),
        ] {
            let text = body.to_string();
            assert!(
                ContentWrite::Edit
                    .publishes_release(text.as_bytes())
                    .unwrap(),
                "{text}"
            );
        }
        // An escaped key is the same key.
        assert!(ContentWrite::Edit
            .publishes_release(br#"{"blob\u0043id":"b"}"#)
            .unwrap());
        for body in [
            json!({}),
            json!({"title": "t", "reach": "commons", "tags": ["a"]}),
            json!({"blobCid": null, "serverBlobCid": null, "metadata": null}),
            json!({"metadata": {"status": "done", "nested": {"releaseChannel": "x"}}}),
        ] {
            let text = body.to_string();
            assert!(
                !ContentWrite::Edit
                    .publishes_release(text.as_bytes())
                    .unwrap(),
                "{text}"
            );
        }
    }

    #[test]
    fn a_batch_is_judged_by_every_row_in_it() {
        let row = |id: &str| json!({"id": id, "title": "t"});
        let channel = "runtime:app-bundle:alpha:dev";
        for batch in [
            json!([row(channel)]),
            json!([row(channel), row("a"), row("b")]),
            json!([row("a"), row("b"), row(channel)]),
            json!([row("a"), row("lamad-spa"), row("b")]),
        ] {
            assert!(ContentWrite::BulkCreate
                .publishes_release(batch.to_string().as_bytes())
                .unwrap());
        }
        for batch in [json!([]), json!([row("a"), row("b")])] {
            assert!(!ContentWrite::BulkCreate
                .publishes_release(batch.to_string().as_bytes())
                .unwrap());
        }
    }

    #[test]
    fn a_body_storage_would_not_parse_is_an_error() {
        for (write, body) in [
            (ContentWrite::Create, "{"),
            (ContentWrite::Create, r#"{"id":"a"}"#),
            (ContentWrite::Create, r#"{"id":"a","id":"b","title":"t"}"#),
            (ContentWrite::BulkCreate, r#"{"id":"a","title":"t"}"#),
            (ContentWrite::Edit, "[1]"),
            (ContentWrite::Edit, ""),
        ] {
            assert!(write.publishes_release(body.as_bytes()).is_err(), "{body}");
        }
    }
}
