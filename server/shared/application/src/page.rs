use chrono::{DateTime, Utc};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageCursor {
    pub at: DateTime<Utc>,
    pub id: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRequest {
    pub after: Option<PageCursor>,
    pub size: u32,
}

impl PageRequest {
    pub fn first(size: u32) -> Self {
        Self { after: None, size }
    }

    pub fn count_rows_to_fetch(&self) -> u32 {
        self.size + 1
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<PageCursor>,
}

impl<T> Page<T> {
    pub fn from_rows(mut rows: Vec<T>, request: PageRequest, to_cursor: impl Fn(&T) -> PageCursor) -> Self {
        let size = request.size as usize;
        let has_more = rows.len() > size;
        rows.truncate(size);
        let next = if has_more {
            rows.last().map(to_cursor)
        } else {
            None
        };
        Self { items: rows, next }
    }

    pub fn request_next(&self, size: u32) -> Option<PageRequest> {
        self.next.map(|cursor| PageRequest {
            after: Some(cursor),
            size,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cursor_of(n: &i64) -> PageCursor {
        PageCursor {
            at: DateTime::from_timestamp(*n, 0).unwrap_or_default(),
            id: Uuid::nil(),
        }
    }

    #[test]
    fn the_extra_row_only_says_that_another_page_follows() {
        let full = Page::from_rows(vec![3, 2, 1], PageRequest::first(2), cursor_of);
        assert_eq!(full.items, vec![3, 2]);
        assert_eq!(full.next, Some(cursor_of(&2)));

        let last = Page::from_rows(vec![3, 2], PageRequest::first(2), cursor_of);
        assert_eq!(last.items, vec![3, 2]);
        assert_eq!(last.next, None);
    }
}
