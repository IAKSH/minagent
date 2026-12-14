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
///
/// Only char boundaries are considered: slicing by raw byte length would panic
/// when the buffer ends with a multi-byte character such as Chinese text.
fn hold_suffix(buffer: &str, tag: &str) -> usize {
    let tag = tag.to_ascii_lowercase();
    let max = tag.len().saturating_sub(1);
    for (start, _) in buffer.char_indices().rev() {
        let length = buffer.len() - start;
        if length > max {
            break;
        }
        let suffix = &buffer[start..];
        if tag.starts_with(&suffix.to_ascii_lowercase()) {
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
    fn handles_multibyte_text() {
        let mut splitter = ThinkingSplitter::new(true);
        let (visible, reasoning) = splitter.push("你好，世界");
        assert_eq!(visible, "你好，世界");
        assert!(reasoning.is_empty());
        let (visible, reasoning) = splitter.finish();
        assert!(visible.is_empty());
        assert!(reasoning.is_empty());
    }

    #[test]
    fn holds_partial_tag_after_multibyte_text() {
        let mut splitter = ThinkingSplitter::new(true);
        let (visible, _) = splitter.push("你好<thi");
        assert_eq!(visible, "你好");
        let (visible, reasoning) = splitter.push("nking>思考</thinking>完成");
        assert_eq!(visible, "完成");
        assert_eq!(reasoning, "思考");
    }

    #[test]
    fn handles_emoji_and_cjk_without_panic() {
        let mut splitter = ThinkingSplitter::new(true);
        let mut visible = String::new();
        for chunk in ["🚀", "你好", "<think", "ing>想", "一想</thinking>", "好的"] {
            let (value, reasoning) = splitter.push(chunk);
            visible.push_str(&value);
            assert!(reasoning.is_empty() || reasoning.contains('想') || reasoning.contains('一'));
        }
        let (tail, _) = splitter.finish();
        visible.push_str(&tail);
        assert!(visible.contains("🚀"));
        assert!(visible.contains("好的"));
    }

    #[test]
    fn disabled_returns_raw() {
        let mut splitter = ThinkingSplitter::new(false);
        let (visible, reasoning) = splitter.push("<thinking>x</thinking>");
        assert_eq!(visible, "<thinking>x</thinking>");
        assert!(reasoning.is_empty());
    }
}

