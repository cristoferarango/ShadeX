//! Refreshes of host copies that pass over title memory nothing was written in
//! (`SHADEX_COLD_SKIP=0` disables, `SHADEX_COLD_SKIP=alt` alternates; on by
//! default).
//!
//! A refresh walks every 64 KiB page of its range and compares the asking the
//! copy last took the page at with the asking that last found it written
//! ([`crate::shadow`] `copy_stale`). A large copy that many submissions refresh
//! is walked whole each time, mostly to find nothing: the world's big buffers
//! are refreshed thousands of times a frame.
//!
//! The write-watch journal keeps, per 2 MiB chunk ([`CHUNK_PAGES`] 64 KiB
//! pages), a monotonic mark of its last write note ([`crate::watch`]
//! `Journal::note`). A copy keeps, per chunk, the mark seen when a walk of the
//! whole chunk left every page [`fresh`]. While that mark has not moved, no
//! page of the chunk can be stale, so the chunk is skipped in O(1).
//!
//! Port of Vodka's `larp-gpu` `shadow/cold_skip.rs` (larpcity/larp#3859). The
//! skip only ever omits a walk that would have found every page fresh: a page
//! is fresh when it was copied at or after its last write, and a chunk whose
//! mark has not moved has had no write note since the walk that found it
//! fresh, so nothing in it became stale.

/// Pages of a chunk: 2 MiB of 64 KiB pages.
pub(crate) const CHUNK_PAGES: usize = 32;

/// `SHADEX_COLD_SKIP`: 0 off, 1 on (default), 2 alternating (`alt`, for an
/// A/B of the skip without a restart).
pub(crate) fn mode() -> u8 {
    static MODE: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let val = std::env::var("SHADEX_COLD_SKIP").ok();
        match val.as_deref().map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("0" | "false" | "off" | "no") => 0,
            Some("alt") => 2,
            _ => 1,
        }
    })
}

/// Whether the skip is taken for this refresh: on, with `alt` giving it to
/// every other one.
pub(crate) fn on() -> bool {
    match mode() {
        0 => false,
        1 => true,
        _ => {
            static TURN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
            TURN.fetch_xor(true, std::sync::atomic::Ordering::Relaxed)
        }
    }
}

/// Whether a page taken at asking `taken` (0: never) holds its last write,
/// found at asking `write` (0: none).
pub(crate) fn fresh(taken: u64, write: u64) -> bool {
    taken != 0 && write <= taken
}

/// Pages `[first, last]` split at chunk boundaries, in page numbers.
pub(crate) fn spans(first: usize, last: usize) -> impl Iterator<Item = std::ops::Range<usize>> {
    (first / CHUNK_PAGES..=last / CHUNK_PAGES).map(move |chunk| {
        (chunk * CHUNK_PAGES).max(first)..((chunk + 1) * CHUNK_PAGES).min(last + 1)
    })
}

/// Per-chunk verification cursor for a single `copy_stale` pass: the marks the
/// copy has stood still under, indexed from the copy's first page.
pub(crate) struct Chunks<'a> {
    pages: std::ops::Range<usize>,
    verified: &'a mut Vec<u64>,
    marks: &'a [(usize, u64)],
}

impl<'a> Chunks<'a> {
    /// A cursor over the copy's `pages`, keeping what it finds in `verified`
    /// (the copy's own) and going by the journal's `marks`.
    pub(crate) fn new(
        verified: &'a mut Vec<u64>,
        pages: std::ops::Range<usize>,
        marks: &'a [(usize, u64)],
    ) -> Self {
        let count = pages.end.div_ceil(CHUNK_PAGES).saturating_sub(pages.start / CHUNK_PAGES);
        verified.resize(count, 0);
        Chunks { pages, verified, marks }
    }

    /// `span`'s chunk and the mark it has now.
    fn of(&self, page: usize) -> (usize, u64) {
        let chunk = page / CHUNK_PAGES;
        let mark = self.marks.binary_search_by_key(&chunk, |m| m.0).map_or(0, |i| self.marks[i].1);
        (chunk.saturating_sub(self.pages.start / CHUNK_PAGES), mark)
    }

    /// True if every page of `span` was verified fresh and its chunk mark has
    /// not advanced since.
    pub(crate) fn unchanged(&self, span: &std::ops::Range<usize>) -> bool {
        let (at, mark) = self.of(span.start);
        self.verified.get(at).is_some_and(|&v| v != 0 && mark < v)
    }

    /// Records completion of `span`: stores `mark + 1` if all pages in the
    /// copy's slice of this chunk were walked and left fresh.
    pub(crate) fn walked(&mut self, span: &std::ops::Range<usize>, all_fresh: bool) {
        let chunk = span.start / CHUNK_PAGES;
        let whole = span.start <= (chunk * CHUNK_PAGES).max(self.pages.start)
            && span.end >= ((chunk + 1) * CHUNK_PAGES).min(self.pages.end);
        if all_fresh && whole {
            let (at, mark) = self.of(span.start);
            if let Some(slot) = self.verified.get_mut(at) {
                *slot = mark + 1;
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    struct Rig {
        pages: std::ops::Range<usize>,
        copied: Vec<u64>,
        verified: Vec<u64>,
        written: std::collections::BTreeMap<usize, u64>,
        marks: Vec<(usize, u64)>,
        notes: u64,
        asked: u64,
    }

    impl Rig {
        fn new(base: usize, pages: usize) -> Self {
            Rig {
                pages: base..base + pages,
                copied: vec![0; pages],
                verified: Vec::new(),
                written: std::collections::BTreeMap::new(),
                marks: Vec::new(),
                notes: 0,
                asked: 0,
            }
        }

        /// The title writes `page` after the last asking: its page is written
        /// at that asking, and its chunk's mark moves.
        fn write(&mut self, page: usize) {
            self.notes += 1;
            let mark = self.notes;
            // The kernel reports it at the next asking, higher than any copy
            // taken before it (the journal's numbering).
            self.asked += 1;
            self.written.insert(page, self.asked);
            match self.marks.binary_search_by_key(&(page / CHUNK_PAGES), |m| m.0) {
                Ok(i) => self.marks[i].1 = mark,
                Err(i) => self.marks.insert(i, (page / CHUNK_PAGES, mark)),
            }
        }

        fn ask(&mut self) -> u64 {
            self.asked += 1;
            self.asked
        }

        /// Walks `[from, to)` in pages as a refresh does, returning the pages
        /// it would copy (runs) and how many it passed unexamined.
        fn refresh(&mut self, from: usize, to: usize, skip: bool) -> (Vec<usize>, usize) {
            let now = self.ask();
            let written = self.written.clone();
            let mut chunks = skip.then(|| Chunks::new(&mut self.verified, self.pages.clone(), &self.marks));
            let (mut stale, mut passed) = (Vec::new(), 0);
            for span in spans(from, to - 1) {
                if chunks.as_ref().is_some_and(|c| c.unchanged(&span)) {
                    passed += span.len();
                    continue;
                }
                let mut all_fresh = true;
                for page in span.clone() {
                    let write = written.get(&page).copied().unwrap_or(0);
                    let at = &mut self.copied[page - self.pages.start];
                    if !fresh(*at, write) {
                        *at = now;
                        stale.push(page);
                    }
                    all_fresh &= fresh(*at, write);
                }
                if let Some(c) = chunks.as_mut() {
                    c.walked(&span, all_fresh);
                }
            }
            (stale, passed)
        }
    }

    #[test]
    fn a_chunk_with_no_note_since_a_fresh_walk_is_passed_over() {
        let mut rig = Rig::new(0, 3 * CHUNK_PAGES);
        let (first, _) = rig.refresh(0, 3 * CHUNK_PAGES, true);
        assert_eq!(first.len(), 3 * CHUNK_PAGES, "the first walk is complete");
        let (again, passed) = rig.refresh(0, 3 * CHUNK_PAGES, true);
        assert!(again.is_empty(), "nothing was written: nothing is stale");
        assert_eq!(passed, 3 * CHUNK_PAGES, "every chunk is skipped");
    }

    #[test]
    fn a_note_in_a_chunk_walks_that_chunk_alone() {
        let mut rig = Rig::new(0, 3 * CHUNK_PAGES);
        rig.refresh(0, 3 * CHUNK_PAGES, true);
        rig.write(CHUNK_PAGES + 5);
        let (stale, passed) = rig.refresh(0, 3 * CHUNK_PAGES, true);
        assert_eq!(stale, vec![CHUNK_PAGES + 5], "the written page is copied");
        assert_eq!(passed, 2 * CHUNK_PAGES, "the other two chunks are skipped");
    }

    #[test]
    fn a_partly_walked_chunk_is_not_skipped() {
        let mut rig = Rig::new(0, 2 * CHUNK_PAGES);
        rig.refresh(0, CHUNK_PAGES / 2, true);
        let (_, passed) = rig.refresh(0, 2 * CHUNK_PAGES, true);
        assert_eq!(passed, 0, "a chunk walked in part is walked again");
    }

    #[test]
    fn with_the_skip_off_every_page_is_walked() {
        let mut rig = Rig::new(0, 2 * CHUNK_PAGES);
        rig.refresh(0, 2 * CHUNK_PAGES, false);
        let (stale, passed) = rig.refresh(0, 2 * CHUNK_PAGES, false);
        assert!(stale.is_empty());
        assert_eq!(passed, 0, "no chunk is skipped");
    }

    #[test]
    fn a_copy_that_starts_past_a_chunk_boundary_skips_only_what_it_walked() {
        let mut rig = Rig::new(40, 3 * CHUNK_PAGES);
        rig.refresh(40, 40 + 3 * CHUNK_PAGES, true);
        let (stale, passed) = rig.refresh(40, 40 + 3 * CHUNK_PAGES, true);
        assert!(stale.is_empty());
        assert_eq!(passed, 3 * CHUNK_PAGES);
    }
}
