//! Shared text cleanup and search helpers.

use regex::{Regex, RegexBuilder};

use crate::DocumentError;

/// A match returned by the shared search helper.
pub(crate) struct TextHit {
    pub offset: usize,
    pub snippet: String,
}

/// Normalize line endings and remove control characters except newline/tab.
pub(crate) fn clean_text(raw: &str) -> String {
    let mut output = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                output.push('\n');
            }
            '\n' | '\t' => output.push(character),
            character if character.is_control() => {}
            character => output.push(character),
        }
    }
    output.trim().to_string()
}

/// Compile a literal, case-insensitive search.
pub(crate) fn compile_query(query: &str) -> Result<Regex, DocumentError> {
    let query = query.trim();
    if query.is_empty() {
        return Err(DocumentError::InvalidArgument(
            "查询内容不能为空".to_string(),
        ));
    }
    RegexBuilder::new(&regex::escape(query))
        .case_insensitive(true)
        .unicode(true)
        .build()
        .map_err(|error| DocumentError::InvalidArgument(format!("无法解析查询: {error}")))
}

/// Find matches in `text`. The returned hit list is capped at `max`, while the
/// second tuple element always counts every match.
pub(crate) fn find_hits(text: &str, regex: &Regex, max: usize) -> (Vec<TextHit>, usize) {
    const CONTEXT_CHARS: usize = 80;

    let total_chars = text.chars().count();
    let mut hits = Vec::new();
    let mut total_matches = 0usize;
    for matched in regex.find_iter(text) {
        total_matches += 1;
        if hits.len() >= max {
            continue;
        }
        let start_char = text[..matched.start()].chars().count();
        let end_char = text[..matched.end()].chars().count();
        let snippet_start = start_char.saturating_sub(CONTEXT_CHARS);
        let snippet_end = (end_char + CONTEXT_CHARS).min(total_chars);
        let raw: String = text
            .chars()
            .skip(snippet_start)
            .take(snippet_end.saturating_sub(snippet_start))
            .collect();
        let mut snippet = raw.replace('\n', " ");
        if snippet_start > 0 {
            snippet.insert(0, '…');
        }
        if snippet_end < total_chars {
            snippet.push('…');
        }
        hits.push(TextHit {
            offset: start_char,
            snippet,
        });
    }
    (hits, total_matches)
}
