use {
    super::*,
    memchr::memmem,
    memmap2::Mmap,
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

    /// search the mem map to find the first occurrence of the needle.
    ///
    /// Known limit: if the file has an encoding where the needle would
    /// be represented in a way different than UTF-8, the needle won't
    /// be found (I noticed the problem with other grepping tools, too,
    /// which is understandable as detecting the encoding and translating
    /// the needle would multiply the search time).
    fn search_mmap(
        &self,
        hay: &Mmap,
    ) -> ContentSearchResult {
        if hay.len() < self.finder.needle().len() {
            return ContentSearchResult::NotFound;
        }

        // we tell the system how we intent to use the mmap
        // to increase the likehod the memory is available
        // for our loop
        #[cfg(not(any(target_family = "windows", target_os = "android")))]
        unsafe {
            libc::posix_madvise(
                hay.as_ptr() as *mut std::ffi::c_void,
                hay.len(),
                libc::POSIX_MADV_SEQUENTIAL,
            );
            // TODO the Windows equivalent might be PrefetchVirtualMemory
        }

        self.finder.find(hay).map_or(ContentSearchResult::NotFound, |pos| {
            ContentSearchResult::Found { pos }
        })
    }

    /// determine whether the file contains the needle
    pub fn search<P: AsRef<Path>>(
        &self,
        hay_path: P,
    ) -> io::Result<ContentSearchResult> {
        super::get_mmap_if_suitable(hay_path, self.max_file_size).map(|om| {
            om.map_or(ContentSearchResult::NotSuitable, |hay| {
                self.search_mmap(&hay)
            })
        })
    }

    /// Return a match, assuming there's one (find should have been called first)
    pub fn get_match<P: AsRef<Path>>(
        &self,
        hay_path: P,
        desired_len: usize,
    ) -> Option<ContentMatch> {
        let Ok(hay) = get_mmap(hay_path) else {
            return None;
        };
        match self.search_mmap(&hay) {
            ContentSearchResult::Found { pos } => {
                Some(ContentMatch::build(&hay, pos, self.as_str(), desired_len))
            }
            _ => None,
        }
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
}
