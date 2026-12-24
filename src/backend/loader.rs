use anyhow::{Context, Result};
use memmap2::Mmap;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

/// Record positions, four bytes each unless the file needs more
enum Offsets {
    Short(Vec<u32>),
    Long(Vec<u64>),
}

impl Offsets {
    fn len(&self) -> usize {
        match self {
            Self::Short(o) => o.len(),
            Self::Long(o) => o.len(),
        }
    }

    fn get(&self, index: usize) -> Option<usize> {
        match self {
            Self::Short(o) => o.get(index).map(|&at| at as usize),
            Self::Long(o) => o.get(index).map(|&at| at as usize),
        }
    }
}

pub struct CsvLoader {
    mmap: Option<Arc<Mmap>>,
    /// Start byte offset of each record
    record_offsets: Offsets,
    /// Total number of records (rows)
    total_records: usize,
    /// Number of columns (for empty mode)
    num_columns_override: Option<usize>,
}

impl CsvLoader {
    /// Create an empty CSV loader for new file creation
    pub fn empty(cols: usize, rows: usize) -> Self {
        Self {
            mmap: None,
            record_offsets: Offsets::Short(Vec::new()),
            total_records: rows,
            num_columns_override: Some(cols),
        }
    }
    pub fn new(path: &Path) -> Result<Self> {
        let file = File::open(path).with_context(|| format!("Failed to open file: {:?}", path))?;
        let mmap = unsafe { Mmap::map(&file).context("Failed to memory map file")? };
        let mmap = Arc::new(mmap);

        let offsets = if u32::try_from(mmap.len()).is_ok() {
            Offsets::Short(Self::build_index(&mmap, |at| at as u32))
        } else {
            Offsets::Long(Self::build_index(&mmap, |at| at as u64))
        };

        Ok(Self {
            total_records: offsets.len(),
            record_offsets: offsets,
            mmap: Some(mmap),
            num_columns_override: None,
        })
    }

    /// Scans the file to find the start of every record, respecting quotes.
    fn build_index<T>(data: &[u8], offset: impl Fn(usize) -> T) -> Vec<T> {
        let mut offsets = Vec::new();
        if data.is_empty() {
            return offsets;
        }

        // The first record always starts at 0
        offsets.push(offset(0));

        let mut in_quote = false;
        let len = data.len();

        // Jump between the only bytes that matter instead of visiting each one
        for i in memchr::memchr3_iter(b'"', b'\n', b'\r', data) {
            match data[i] {
                b'"' => in_quote = !in_quote,
                _ if in_quote || i + 1 >= len => {}
                // A lone CR ends a record too; in CRLF the LF does it
                b'\r' if data[i + 1] == b'\n' => {}
                _ => offsets.push(offset(i + 1)),
            }
        }

        offsets.shrink_to_fit();
        offsets
    }

    pub fn get_record_line(&self, index: usize) -> Option<&[u8]> {
        let mmap = self.mmap.as_ref()?;
        
        let start = self.record_offsets.get(index)?;
        let end = self.record_offsets.get(index + 1).unwrap_or(mmap.len());

        if start >= mmap.len() || start >= end {
            return None;
        }

        Some(&mmap[start..end])
    }
    
    pub fn total_records(&self) -> usize {
        self.total_records
    }

    pub fn num_columns(&self) -> usize {
        if let Some(cols) = self.num_columns_override {
            return cols;
        }
        
        if let Some(line) = self.get_record_line(0) {
            let mut count = 1;
            let mut in_quote = false;
            for &b in line {
                match b {
                    b'"' => in_quote = !in_quote,
                    b',' if !in_quote => { count += 1 },
                    _ => {}
                }
            }
            count
        } else {
            0
        }
    }

    pub fn estimate_column_widths(&self) -> Vec<f32> {
        let num_cols = self.num_columns();
        if num_cols == 0 {
            return Vec::new();
        }

        let mut max_lens = vec![10; num_cols]; // Start with min width of 10 chars
        
        // Scan first 100 lines
        let records_to_scan = std::cmp::min(self.total_records(), 100);
        
        for i in 0..records_to_scan {
            if let Some(line) = self.get_record_line(i) {
                // Quick parse
                let mut col_idx = 0;
                let mut in_quote = false;
                let mut current_len = 0;
                
                for &b in line {
                    match b {
                        b'"' => in_quote = !in_quote,
                        b',' => {
                            if !in_quote {
                                if col_idx < num_cols {
                                    max_lens[col_idx] = std::cmp::max(max_lens[col_idx], current_len);
                                }
                                col_idx += 1;
                                current_len = 0;
                            } else {
                                current_len += 1;
                            }
                        }
                        _ => current_len += 1,
                    }
                }
                // Last column
                if col_idx < num_cols {
                     max_lens[col_idx] = std::cmp::max(max_lens[col_idx], current_len);
                }
            }
        }
        
        // Convert chars to approx pixels (average char width ~8px + padding)
        max_lens.into_iter().map(|len| (len as f32 * 8.0).clamp(50.0, 400.0)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_indexer_simple() -> Result<()> {
        let mut file = NamedTempFile::new()?;
        write!(file, "a,b,c\n1,2,3\n4,5,6")?;
        
        let loader = CsvLoader::new(file.path())?;
        assert_eq!(loader.total_records(), 3);
        
        // Line 0: "a,b,c\n"
        let line0 = std::str::from_utf8(loader.get_record_line(0).unwrap())?;
        assert_eq!(line0, "a,b,c\n");

        // Line 2: "4,5,6" (no newline at EOF)
        let line2 = std::str::from_utf8(loader.get_record_line(2).unwrap())?;
        assert_eq!(line2, "4,5,6");

        Ok(())
    }

    #[test]
    fn test_indexer_quoted_newlines() -> Result<()> {
        let mut file = NamedTempFile::new()?;
        write!(file, "a,b,\"c\nd\"\n1,2,3")?;
        
        let loader = CsvLoader::new(file.path())?;
        assert_eq!(loader.total_records(), 2);
        
        // Line 0: "a,b,\"c\nd\"\n"
        let line0 = std::str::from_utf8(loader.get_record_line(0).unwrap())?;
        assert_eq!(line0, "a,b,\"c\nd\"\n");

        // Line 1: "1,2,3"
        let line1 = std::str::from_utf8(loader.get_record_line(1).unwrap())?;
        assert_eq!(line1, "1,2,3");

        Ok(())
    }
}
