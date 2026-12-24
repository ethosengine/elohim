//! The one place where text from outside this program is made fit to print.
//!
//! An answer has two forms. The lines a person reads are escaped and cut here. The JSON carries
//! every text and every list whole, and only its spelling is made safe to print.

use std::fmt;

use serde::{Serialize, Serializer};
use serde_json::Value;

use crate::printable::misleads;

/// The most characters of one text that are printed.
const MAX_CHARS: usize = 1000;
/// The most items of one list that are printed.
const FEW: usize = 6;

/// A text of an answer, whole, with the list it may end in. [`fmt::Display`] is the printed form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Shown {
    text: String,
    list: Vec<String>,
}

impl Shown {
    /// `text`, and then `list`, of which the first few are printed.
    pub(super) fn list(text: String, list: Vec<String>) -> Self {
        Self { text, list }
    }
}

impl From<String> for Shown {
    fn from(text: String) -> Self {
        Self::list(text, Vec::new())
    }
}

impl From<&str> for Shown {
    fn from(text: &str) -> Self {
        text.to_string().into()
    }
}

/// The whole text, uncut and as it was.
impl Serialize for Shown {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&format_args!("{}{}", self.text, self.list.join(", ")))
    }
}

impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = few(self.list.iter().map(|item| printed(item)));
        write!(f, "{}{}", printed(&self.text), list.join(", "))
    }
}

/// `text` for one line: control, line-separating and bidirectional characters as `\u{…}`, and a
/// long text cut with a count of what is left out.
fn printed(text: &str) -> String {
    let mut shown = String::new();
    for c in text.chars().take(MAX_CHARS) {
        if alters_a_line(c) {
            shown.extend(c.escape_unicode());
        } else {
            shown.push(c);
        }
    }
    let left_out = text.chars().count().saturating_sub(MAX_CHARS);
    if left_out > 0 {
        shown.push_str(&format!("… ({left_out} more characters)"));
    }
    shown
}

fn alters_a_line(c: char) -> bool {
    misleads(c) || matches!(c, '\u{2028}' | '\u{2029}')
}

/// `value` as JSON that is safe to print. Such a character is written as JSON's own `\uXXXX`, so
/// whoever parses it reads the same text.
pub(super) fn printed_json(value: &Value) -> String {
    let mut shown = String::new();
    for c in format!("{value:#}").chars() {
        // A line break outside a string is the layout; inside one JSON has escaped it already.
        if c != '\n' && alters_a_line(c) {
            // All of these are in the basic plane, so one escape is enough.
            shown.push_str(&format!("\\u{:04x}", u32::from(c)));
        } else {
            shown.push(c);
        }
    }
    shown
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
