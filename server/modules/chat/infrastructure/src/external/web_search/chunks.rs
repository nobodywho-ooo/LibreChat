#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Break {
    Space,
    SentenceEnd,
    Line,
    Paragraph,
}

impl Break {
    fn find_before(chars: &[char], cut: usize) -> Option<Self> {
        let last = cut.checked_sub(1).and_then(|i| chars.get(i))?;
        let second_last = cut.checked_sub(2).and_then(|i| chars.get(i));
        match (second_last, last) {
            (Some('\n'), '\n') => Some(Self::Paragraph),
            (_, '\n') => Some(Self::Line),
            (Some('.' | '?' | '!'), c) if c.is_whitespace() => Some(Self::SentenceEnd),
            (_, c) if c.is_whitespace() => Some(Self::Space),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ChunkSplitter {
    size: usize,
    overlap: usize,
}

impl ChunkSplitter {
    pub(super) fn new(size: usize, overlap: usize) -> Self {
        Self { size, overlap }
    }

    pub(super) fn split(&self, text: &str) -> Vec<String> {
        let chars: Vec<char> = text.replace("\r\n", "\n").chars().collect();
        let mut chunks = Vec::new();
        let mut start = 0;
        while start < chars.len() {
            let end = self.find_end(&chars, start);
            let chunk: String = chars[start..end].iter().collect();
            if !chunk.trim().is_empty() {
                chunks.push(chunk.trim().to_owned());
            }
            if end == chars.len() {
                break;
            }
            start = self.find_next_start(&chars, start, end);
        }
        chunks
    }

    fn find_end(&self, chars: &[char], start: usize) -> usize {
        let limit = start + self.size;
        if limit >= chars.len() {
            return chars.len();
        }
        // Cut at the strongest break, latest first, in the second half of the chunk;
        // a chunk without any break is cut hard at its size.
        (start + self.size.div_ceil(2)..=limit)
            .filter_map(|cut| Break::find_before(chars, cut).map(|kind| (kind, cut)))
            .max()
            .map_or(limit, |(_, cut)| cut)
    }

    fn find_next_start(&self, chars: &[char], start: usize, end: usize) -> usize {
        let mut next = end.saturating_sub(self.overlap).max(start + 1);
        while next < end && !chars[next - 1].is_whitespace() {
            next += 1;
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_one_chunk() {
        assert_eq!(ChunkSplitter::new(100, 10).split("Ahoj světe."), ["Ahoj světe."]);
    }

    #[test]
    fn a_paragraph_break_beats_a_later_space() {
        let text = "first paragraph\n\nsecond paragraph\n\nthird paragraph";
        assert_eq!(
            ChunkSplitter::new(40, 0).split(text),
            ["first paragraph\n\nsecond paragraph", "third paragraph"]
        );
    }

    #[test]
    fn a_sentence_end_beats_a_later_space() {
        let text = "One sentence here. Another one follows";
        assert_eq!(
            ChunkSplitter::new(25, 0).split(text),
            ["One sentence here.", "Another one follows"]
        );
    }

    #[test]
    fn no_chunk_is_longer_than_the_size_in_characters() {
        let text = "čeština ".repeat(500);
        let chunks = ChunkSplitter::new(50, 10).split(&text);
        assert!(chunks.len() > 1);
        assert!(chunks.iter().all(|chunk| chunk.chars().count() <= 50));
    }

    #[test]
    fn the_next_chunk_starts_with_whole_words_from_the_end_of_the_previous_one() {
        let text = "one two three four five six seven eight nine ten";
        assert_eq!(
            ChunkSplitter::new(20, 10).split(text),
            [
                "one two three four",
                "four five six seven",
                "six seven eight",
                "eight nine ten"
            ]
        );
    }

    #[test]
    fn a_word_longer_than_the_size_is_cut_hard() {
        assert_eq!(
            ChunkSplitter::new(4, 0).split("abcdefghij"),
            ["abcd", "efgh", "ij"]
        );
    }
}
