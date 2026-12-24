//! The one place where text from outside this program is made fit to print.

use std::fmt;
use std::ops::Deref;

use serde::Serialize;

use crate::printable::misleads;

/// The most characters of one text that are printed.
const MAX_CHARS: usize = 1000;
/// The most items of one list that are printed.
const FEW: usize = 6;

/// A text of an answer. Control, line-separating and bidirectional characters are written as
/// `\u{…}`, and a long text is cut with a count of what is left out. Every way to make one does so.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Shown(String);

impl From<&str> for Shown {
    fn from(text: &str) -> Self {
        let mut shown = String::new();
        for c in text.chars().take(MAX_CHARS) {
            if misleads(c) || matches!(c, '\u{2028}' | '\u{2029}') {
                shown.extend(c.escape_unicode());
            } else {
                shown.push(c);
            }
        }
        let left_out = text.chars().count().saturating_sub(MAX_CHARS);
        if left_out > 0 {
            shown.push_str(&format!("… ({left_out} more characters)"));
        }
        Self(shown)
    }
}

impl From<String> for Shown {
    fn from(text: String) -> Self {
        Self::from(text.as_str())
    }
}

impl From<&String> for Shown {
    fn from(text: &String) -> Self {
        Self::from(text.as_str())
    }
}

impl Deref for Shown {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<&str> for Shown {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

/// The first few of `items`, and how many more there are.
pub(super) fn few(items: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut items = items.into_iter();
    let mut shown: Vec<String> = items.by_ref().take(FEW).collect();
    let left_out = items.count();
    if left_out > 0 {
        shown.push(format!("and {left_out} more"));
    }
    shown
}
