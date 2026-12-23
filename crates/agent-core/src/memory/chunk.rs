//! Small, dependency-free text chunker. Splits on character boundaries and
/// prefers whitespace/newline boundaries near the end of a window.

pub fn chunk_text(text: &str, max_chars: usize, overlap: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let max_chars = max_chars.max(1);
    let overlap = overlap.min(max_chars.saturating_sub(1));
    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let mut end = (start + max_chars).min(chars.len());
        if end < chars.len() {
            let minimum_end = start + (max_chars / 2).max(1);
            if end > minimum_end {
                for index in (minimum_end..end).rev() {
                    if chars[index].is_whitespace() {
                        end = index + 1;
                        break;
                    }
                }
            }
        }
        let chunk: String = chars[start..end].iter().collect();
        let trimmed = chunk.trim();
        if !trimmed.is_empty() {
            chunks.push(trimmed.to_string());
        }
        if end >= chars.len() {
            break;
        }
        let next = end.saturating_sub(overlap);
        start = if next > start { next } else { start + 1 };
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_empty_and_short_text() {
        assert!(chunk_text("   ", 10, 2).is_empty());
        assert_eq!(chunk_text("hello", 10, 2), vec!["hello".to_string()]);
    }

    #[test]
    fn splits_without_breaking_multibyte_characters() {
        let text = "中文😀测试".repeat(20);
        let chunks = chunk_text(&text, 16, 4);
        assert!(chunks.len() > 1);
        for chunk in &chunks {
            assert!(!chunk.is_empty());
            assert!(chunk.chars().count() <= 16);
        }
    }

    #[test]
    fn prefers_whitespace_boundaries_and_keeps_overlap() {
        let text = "alpha beta gamma delta epsilon zeta eta theta";
        let chunks = chunk_text(text, 20, 5);
        assert!(chunks.len() > 1);
        for chunk in &chunks {
            assert!(!chunk.starts_with(' ') && !chunk.ends_with(' '));
        }
        assert!(chunks[0].contains("beta"));
    }

    #[test]
    fn very_small_windows_still_make_progress() {
        let chunks = chunk_text("abcdef", 1, 1);
        assert_eq!(chunks.len(), 6);
    }
}
