const OPEN_TAG: &str = "<thinking>";
const CLOSE_TAG: &str = "</thinking>";

/// Splits streamed model output into visible text and reasoning text.
///
/// Provider-side reasoning is handled separately; this splitter exists for
/// models that emit `<thinking>...</thinking>` blocks inside normal content.
pub struct ThinkingSplitter {
    enabled: bool,
    in_tag: bool,
    buffer: String,
}

impl ThinkingSplitter {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            in_tag: false,
            buffer: String::new(),
        }
    }

    pub fn push(&mut self, delta: &str) -> (String, String) {
        if !self.enabled {
            return (delta.to_string(), String::new());
        }
        self.buffer.push_str(delta);
        let mut visible = String::new();
        let mut reasoning = String::new();
        loop {
            if self.in_tag {
                if let Some(index) = find_ci(&self.buffer, CLOSE_TAG) {
                    reasoning.push_str(&self.buffer[..index]);
                    self.buffer.drain(..index + CLOSE_TAG.len());
                    self.in_tag = false;
                    continue;
                }
                let hold = hold_suffix(&self.buffer, CLOSE_TAG);
                let emit_to = self.buffer.len().saturating_sub(hold);
                if emit_to > 0 {
                    reasoning.push_str(&self.buffer[..emit_to]);
                    self.buffer.drain(..emit_to);
                }
                break;
            }
            if let Some(index) = find_ci(&self.buffer, OPEN_TAG) {
                visible.push_str(&self.buffer[..index]);
                self.buffer.drain(..index + OPEN_TAG.len());
                self.in_tag = true;
                continue;
            }
            let hold = hold_suffix(&self.buffer, OPEN_TAG);
            let emit_to = self.buffer.len().saturating_sub(hold);
            if emit_to > 0 {
                visible.push_str(&self.buffer[..emit_to]);
                self.buffer.drain(..emit_to);
            }
            break;
        }
        (visible, reasoning)
    }

    /// Flush any buffered tail; call when the stream ends.
    pub fn finish(&mut self) -> (String, String) {
        if !self.enabled {
            return (String::new(), String::new());
        }
        let tail = std::mem::take(&mut self.buffer);
        if self.in_tag {
            (String::new(), tail)
        } else {
            (tail, String::new())
        }
    }
}

fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    haystack.to_ascii_lowercase().find(needle)
}

/// Length of the longest suffix of `buffer` that is a prefix of `tag`
/// (ASCII case-insensitive), so that a tag split across chunks is not emitted.
fn hold_suffix(buffer: &str, tag: &str) -> usize {
    let max = buffer.len().min(tag.len().saturating_sub(1));
    for length in (1..=max).rev() {
        let suffix = &buffer[buffer.len() - length..];
        if tag.to_ascii_lowercase().starts_with(&suffix.to_ascii_lowercase()) {
            return length;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_plain_text() {
        let mut splitter = ThinkingSplitter::new(true);
        let (visible, reasoning) = splitter.push("hello");
        assert_eq!(visible, "hello");
        assert!(reasoning.is_empty());
    }

    #[test]
    fn splits_complete_tag() {
        let mut splitter = ThinkingSplitter::new(true);
        let (visible, reasoning) = splitter.push("a<thinking>secret</thinking>b");
        assert_eq!(visible, "ab");
        assert_eq!(reasoning, "secret");
    }

    #[test]
    fn splits_tags_across_chunks() {
        let mut splitter = ThinkingSplitter::new(true);
        let mut visible = String::new();
        let mut reasoning = String::new();
        for chunk in ["before <thi", "nking>hel", "lo wor", "ld</think", "ing> after"] {
            let (v, r) = splitter.push(chunk);
            visible.push_str(&v);
            reasoning.push_str(&r);
        }
        let (v, r) = splitter.finish();
        visible.push_str(&v);
        reasoning.push_str(&r);
        assert_eq!(visible, "before  after");
        assert_eq!(reasoning, "hello world");
    }

    #[test]
    fn holds_partial_tag_at_end() {
        let mut splitter = ThinkingSplitter::new(true);
        let (visible, _) = splitter.push("text<think");
        assert_eq!(visible, "text");
        let (visible, reasoning) = splitter.push("ing>x</thinking>");
        assert_eq!(visible, "");
        assert_eq!(reasoning, "x");
    }

    #[test]
    fn disabled_returns_raw() {
        let mut splitter = ThinkingSplitter::new(false);
        let (visible, reasoning) = splitter.push("<thinking>x</thinking>");
        assert_eq!(visible, "<thinking>x</thinking>");
        assert!(reasoning.is_empty());
    }
}

