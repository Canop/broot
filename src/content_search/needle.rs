use {
    super::*,
    memchr::memmem,
    std::{
        fmt,
        io,
        path::Path,
    },
};

/// a strict (non fuzzy, case sensitive) pattern which may
/// be searched in file contents
#[derive(Clone)]
pub struct Needle {
    /// finder of the searched string
    /// (guaranteed to be valid UTF8 by construct)
    finder: memmem::Finder<'static>,

    max_file_size: usize,
}

impl fmt::Debug for Needle {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        f.debug_struct("Needle")
            .field("bytes", &self.finder.needle())
            .finish_non_exhaustive()
    }
}

impl Needle {
    pub fn new(
        pat: &str,
        max_file_size: usize,
    ) -> Self {
        let finder = memmem::Finder::new(pat).into_owned();
        Self {
            finder,
            max_file_size,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.finder.needle().is_empty()
    }

    pub fn as_str(&self) -> &str {
        unsafe { std::str::from_utf8_unchecked(self.finder.needle()) }
    }

    /// determine whether the file contains the needle
    ///
    /// Known limit: if the file has an encoding where the needle would
    /// be represented in a way different than UTF-8, the needle won't
    /// be found (I noticed the problem with other grepping tools, too,
    /// which is understandable as detecting the encoding and translating
    /// the needle would multiply the search time).
    pub fn search<P: AsRef<Path>>(
        &self,
        hay_path: P,
    ) -> io::Result<ContentSearchResult> {
        let res = super::with_hay_if_suitable(hay_path, self.max_file_size, |hay| {
            self.finder.find(hay)
        })?;
        Ok(match res {
            None => ContentSearchResult::NotSuitable,
            Some(None) => ContentSearchResult::NotFound,
            Some(Some(pos)) => ContentSearchResult::Found { pos },
        })
    }

    /// Return a match, assuming there's one (find should have been called first)
    pub fn get_match<P: AsRef<Path>>(
        &self,
        hay_path: P,
        desired_len: usize,
    ) -> Option<ContentMatch> {
        super::with_hay_if_suitable(hay_path, self.max_file_size, |hay| {
            self.finder
                .find(hay)
                .map(|pos| ContentMatch::build(hay, pos, self.as_str(), desired_len))
        })
        .ok()
        .flatten()
        .flatten()
    }
}

#[cfg(test)]
mod content_search_tests {
    use super::*;

    #[test]
    fn test_found() -> Result<(), io::Error> {
        let needle = Needle::new("inception", 1_000_000);
        let res = needle.search("src/content_search/needle.rs")?;
        assert!(res.is_found());
        Ok(())
    }

    /// Searching a file shorter than the needle must return `NotFound`
    #[test]
    fn test_search_hay_shorter_than_needle_is_not_found() -> Result<(), io::Error> {
        use std::io::Write;
        let mut tmp = tempfile::NamedTempFile::new()?;
        tmp.write_all(b"x")?;
        tmp.flush()?;
        let needle = Needle::new("ab", 1_000_000);
        let res = needle.search(tmp.path())?;
        assert!(!res.is_found());
        Ok(())
    }

    /// Content of a previously searched file must not be found in a shorter one
    #[test]
    fn test_no_match_in_previous_file_content() -> Result<(), io::Error> {
        use std::io::Write;
        let mut long = tempfile::NamedTempFile::new()?;
        long.write_all(b"some text with a needle in it")?;
        long.flush()?;
        let mut short = tempfile::NamedTempFile::new()?;
        short.write_all(b"some text")?;
        short.flush()?;
        let needle = Needle::new("needle", 1_000_000);
        assert!(needle.search(long.path())?.is_found());
        assert!(!needle.search(short.path())?.is_found());
        assert!(needle.get_match(short.path(), 20).is_none());
        Ok(())
    }

    #[test]
    fn test_too_big_or_binary_is_not_suitable() -> Result<(), io::Error> {
        use std::io::Write;
        let mut big = tempfile::NamedTempFile::new()?;
        big.write_all(b"a needle in a file too big")?;
        big.flush()?;
        let needle = Needle::new("needle", 10);
        assert!(matches!(
            needle.search(big.path())?,
            ContentSearchResult::NotSuitable
        ));
        let mut gz = tempfile::NamedTempFile::new()?;
        gz.write_all(&[0x1F, 0x8B, 0x08, 0x00])?;
        gz.write_all(b"needle")?;
        gz.flush()?;
        let needle = Needle::new("needle", 1_000_000);
        assert!(matches!(
            needle.search(gz.path())?,
            ContentSearchResult::NotSuitable
        ));
        Ok(())
    }
}
