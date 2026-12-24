//! Which characters a line of output may carry as they are.

/// Unicode's `Bidi_Control` characters: the marks, and the embedding, override and isolate
/// controls.
const BIDI_CONTROLS: [std::ops::RangeInclusive<char>; 4] = [
    '\u{061C}'..='\u{061C}',
    '\u{200E}'..='\u{200F}',
    '\u{202A}'..='\u{202E}',
    '\u{2066}'..='\u{2069}',
];

/// Whether a printed `c` could make a person read something other than what is there: a control
/// character, or one of Unicode's bidirectional controls (U+061C, U+200E, U+200F, U+202A to
/// U+202E, U+2066 to U+2069).
pub(crate) fn misleads(c: char) -> bool {
    c.is_control() || BIDI_CONTROLS.iter().any(|range| range.contains(&c))
}
