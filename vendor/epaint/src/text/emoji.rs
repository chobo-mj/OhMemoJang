//! OhMemoJang: recognize emoji presentation, not arbitrary symbols, bullets or digits.
use unicode_properties::{EmojiStatus, UnicodeEmoji};
use unicode_segmentation::UnicodeSegmentation;

/// Fast rejection for the common plain-text case (including Hangul).
pub fn may_have_emoji(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, '\u{20e3}'..='\u{2bff}' | '\u{fe0f}' | '\u{1f000}'..='\u{1ffff}'))
}

/// One extended grapheme, with text/emoji presentation selectors respected.
pub fn is_emoji(cluster: &str) -> bool {
    let mut chars = cluster.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if cluster.contains('\u{fe0e}') || !first.is_emoji_char() {
        return false;
    }
    if matches!(first, '#' | '*' | '0'..='9') {
        return cluster.ends_with('\u{20e3}');
    }
    matches!(
        first.emoji_status(),
        EmojiStatus::EmojiPresentation
            | EmojiStatus::EmojiPresentationAndModifierBase
            | EmojiStatus::EmojiPresentationAndEmojiComponent
            | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
    ) || chars.any(|c| matches!(c, '\u{fe0f}' | '\u{200d}' | '\u{1f3fb}'..='\u{1f3ff}'))
}

/// Sections can break anywhere in an emoji (rich text, IME, selection). Index
/// by original UTF-8 bytes, and never replace the underlying scalar values.
pub(super) struct Cells<'a> {
    iter: Option<unicode_segmentation::GraphemeIndices<'a>>,
    next: Option<(usize, &'a str)>,
}

impl<'a> Cells<'a> {
    pub fn new(text: &'a str, scale: u16) -> Self {
        let mut iter = (scale > 0 && may_have_emoji(text)).then(|| text.grapheme_indices(true));
        let next = iter.as_mut().and_then(|it| it.find(|(_, g)| is_emoji(g)));
        Self { iter, next }
    }

    #[inline]
    pub fn at(&mut self, byte: usize) -> u8 {
        while let Some((start, g)) = self.next {
            if byte < start {
                break;
            }
            if byte < start + g.len() {
                // Reject pathological pasted strings before shaping or caching.
                if g.len() > 128 {
                    return 0;
                }
                return if byte == start {
                    g.chars().count() as u8
                } else {
                    u8::MAX
                };
            }
            self.next = self
                .iter
                .as_mut()
                .and_then(|it| it.find(|(_, g)| is_emoji(g)));
        }
        0
    }
}
