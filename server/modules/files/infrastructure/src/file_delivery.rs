pub(crate) struct BrowserMedia;

impl BrowserMedia {
    const TEXT: &str = "text/plain; charset=utf-8";
    // HTML and SVG are left out: they can carry scripts, so they only ever download.
    const TYPES: &[(&str, &str)] = &[
        ("pdf", "application/pdf"),
        ("png", "image/png"),
        ("jpg", "image/jpeg"),
        ("jpeg", "image/jpeg"),
        ("gif", "image/gif"),
        ("webp", "image/webp"),
        ("avif", "image/avif"),
        ("bmp", "image/bmp"),
        ("ico", "image/x-icon"),
        ("mp4", "video/mp4"),
        ("m4v", "video/mp4"),
        ("webm", "video/webm"),
        ("mov", "video/quicktime"),
        ("mp3", "audio/mpeg"),
        ("m4a", "audio/mp4"),
        ("wav", "audio/wav"),
        ("ogg", "audio/ogg"),
        ("opus", "audio/ogg"),
        ("flac", "audio/flac"),
        ("txt", Self::TEXT),
        ("md", Self::TEXT),
        ("markdown", Self::TEXT),
        ("log", Self::TEXT),
        ("csv", Self::TEXT),
        ("tsv", Self::TEXT),
        ("json", Self::TEXT),
        ("jsonl", Self::TEXT),
        ("yaml", Self::TEXT),
        ("yml", Self::TEXT),
        ("toml", Self::TEXT),
        ("xml", Self::TEXT),
        ("py", Self::TEXT),
        ("rs", Self::TEXT),
        ("js", Self::TEXT),
        ("ts", Self::TEXT),
        ("sh", Self::TEXT),
        ("sql", Self::TEXT),
    ];

    pub(crate) fn find_media_type(name: &str) -> Option<&'static str> {
        let (stem, extension) = name.rsplit_once('.')?;
        if stem.is_empty() {
            return None;
        }
        Self::TYPES
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(extension))
            .map(|(_, media_type)| *media_type)
    }

    pub(crate) fn is_pdf(media_type: &str) -> bool {
        media_type == "application/pdf"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ByteRange {
    pub(crate) start: u64,
    pub(crate) end: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct UnsatisfiableRange;

impl ByteRange {
    pub(crate) fn parse(header: &str, len: u64) -> Result<Option<Self>, UnsatisfiableRange> {
        // A malformed or multi-part range is ignored and the whole file is sent, as RFC 9110
        // allows.
        let Some(spec) = header.trim().strip_prefix("bytes=") else {
            return Ok(None);
        };
        if spec.contains(',') {
            return Ok(None);
        }
        let Some((first, last)) = spec.trim().split_once('-') else {
            return Ok(None);
        };
        let range = match (first.parse::<u64>().ok(), last.parse::<u64>().ok()) {
            (Some(start), Some(end)) if start <= end => (start, end.min(len.saturating_sub(1))),
            (Some(start), None) if last.is_empty() => (start, len.saturating_sub(1)),
            (None, Some(suffix)) if first.is_empty() => {
                if suffix == 0 {
                    return Err(UnsatisfiableRange);
                }
                (len.saturating_sub(suffix), len.saturating_sub(1))
            }
            _ => return Ok(None),
        };
        if len == 0 || range.0 >= len {
            return Err(UnsatisfiableRange);
        }
        Ok(Some(Self {
            start: range.0,
            end: range.1,
        }))
    }

    pub(crate) fn len(&self) -> u64 {
        self.end - self.start + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_types_open_in_the_browser_and_others_do_not() {
        assert_eq!(
            BrowserMedia::find_media_type("Q3 plan.PDF"),
            Some("application/pdf")
        );
        assert_eq!(
            BrowserMedia::find_media_type("notes.md"),
            Some(BrowserMedia::TEXT)
        );
        assert_eq!(BrowserMedia::find_media_type("logo.svg"), None);
        assert_eq!(BrowserMedia::find_media_type("page.html"), None);
        assert_eq!(BrowserMedia::find_media_type("budget.xlsx"), None);
        assert_eq!(BrowserMedia::find_media_type(".md"), None);
        assert_eq!(BrowserMedia::find_media_type("Makefile"), None);
    }

    #[test]
    fn ranges_are_read_as_rfc_9110_describes() {
        let range = |start, end| Ok(Some(ByteRange { start, end }));
        assert_eq!(ByteRange::parse("bytes=0-3", 10), range(0, 3));
        assert_eq!(ByteRange::parse("bytes=4-", 10), range(4, 9));
        assert_eq!(ByteRange::parse("bytes=-3", 10), range(7, 9));
        assert_eq!(ByteRange::parse("bytes=5-99", 10), range(5, 9));
        assert_eq!(ByteRange::parse("bytes=-99", 10), range(0, 9));
        assert_eq!(ByteRange::parse("bytes=10-", 10), Err(UnsatisfiableRange));
        assert_eq!(ByteRange::parse("bytes=-0", 10), Err(UnsatisfiableRange));
        assert_eq!(ByteRange::parse("bytes=0-", 0), Err(UnsatisfiableRange));
        assert_eq!(ByteRange::parse("bytes=0-1,4-5", 10), Ok(None));
        assert_eq!(ByteRange::parse("bytes=5-2", 10), Ok(None));
        assert_eq!(ByteRange::parse("items=0-1", 10), Ok(None));
        assert_eq!(ByteRange::parse("bytes=a-b", 10), Ok(None));
    }
}
