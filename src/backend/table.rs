//! The data of an open file: the file itself, plus what has been changed.
//!
//! Rows and columns are known by ids that never move. Editing, inserting and
//! deleting only change the order of ids and a map of edited cells, so a large
//! file is never copied into memory.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::io::{BufWriter, Write};
use std::sync::Arc;

use anyhow::{Context, Result, bail};

use super::loader::CsvLoader;
use super::parser::CsvParser;
use super::save::{BOM, edited_record, join_record, split_record};

const MAX_HISTORY: usize = 100;

/// A cell by row id and column id
type Cell = (u32, u32);

/// One reversible step. Applying it gives the step that takes it back.
#[derive(Clone, Debug)]
enum Change {
    Cells(Vec<(Cell, Option<String>)>),
    /// Final positions and row ids, ascending
    InsertRows(Vec<(usize, u32)>),
    /// Positions, ascending
    RemoveRows(Vec<usize>),
    InsertColumn(usize, u32),
    RemoveColumn(usize),
}

/// What an undo or redo touched
#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Touched {
    Cells,
    Rows,
    Columns,
}

#[derive(Clone)]
pub struct Table {
    loader: Arc<CsvLoader>,
    /// Rows and columns that come from the file; ids past these were added
    file_rows: u32,
    file_cols: usize,
    /// Row ids in display order, once it differs from the file's
    order: Option<Arc<Vec<u32>>>,
    cols: Vec<u32>,
    cells: Arc<BTreeMap<Cell, String>>,
    next_row: u32,
    next_col: u32,
    undo: Vec<Change>,
    redo: Vec<Change>,
    dirty: bool,
}

impl Table {
    pub fn open(loader: CsvLoader) -> Result<Self> {
        let file_rows = u32::try_from(loader.total_records()).context("Too many rows")?;
        let file_cols = loader.num_columns();
        Ok(Self {
            loader: Arc::new(loader),
            file_rows,
            file_cols,
            order: None,
            cols: (0..file_cols as u32).collect(),
            cells: Arc::default(),
            next_row: file_rows,
            next_col: file_cols as u32,
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
        })
    }

    /// A table held only in memory. Short rows are padded to the widest.
    pub fn from_rows(rows: Vec<Vec<String>>) -> Self {
        let width = rows.iter().map(Vec::len).max().unwrap_or(0) as u32;
        let count = rows.len() as u32;
        let mut cells = BTreeMap::new();
        for (r, row) in rows.into_iter().enumerate() {
            for (c, value) in row.into_iter().enumerate() {
                if !value.is_empty() {
                    cells.insert((r as u32, c as u32), value);
                }
            }
        }
        Self {
            loader: Arc::new(CsvLoader::empty(0, 0)),
            file_rows: 0,
            file_cols: 0,
            order: Some(Arc::new((0..count).collect())),
            cols: (0..width).collect(),
            cells: Arc::new(cells),
            next_row: count,
            next_col: width,
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
        }
    }

    /// A new table: a row of column names and `rows` empty ones.
    pub fn blank(cols: usize, rows: usize) -> Self {
        let mut data = vec![(1..=cols).map(|c| format!("Column {c}")).collect()];
        data.resize(rows + 1, vec![String::new(); cols]);
        Self::from_rows(data)
    }

    pub fn from_csv(text: &str) -> Result<Self> {
        let rows = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_reader(text.as_bytes())
            .into_records()
            .map(|r| r.map(|r| r.iter().map(str::to_string).collect()))
            .collect::<Result<Vec<Vec<String>>, _>>()?;
        Ok(Self::from_rows(rows))
    }

    /// The same data without its history, cheap enough to hand to a thread
    pub fn snapshot(&self) -> Self {
        Self {
            loader: self.loader.clone(),
            order: self.order.clone(),
            cols: self.cols.clone(),
            cells: self.cells.clone(),
            undo: Vec::new(),
            redo: Vec::new(),
            ..*self
        }
    }

    /// The number of rows, the names included
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.order.as_ref().map_or(self.file_rows as usize, |o| o.len())
    }

    pub fn num_cols(&self) -> usize {
        self.cols.len()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn mark_saved(&mut self) {
        self.dirty = false;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn id(&self, row: usize) -> Option<u32> {
        match self.order {
            Some(ref order) => order.get(row).copied(),
            None => (row < self.file_rows as usize).then_some(row as u32),
        }
    }

    /// Whether the columns are still exactly the file's
    fn same_columns(&self) -> bool {
        self.cols.len() == self.file_cols && self.cols.iter().enumerate().all(|(i, &c)| c as usize == i)
    }

    /// Edits to the file's own columns. Cells of added columns are left out,
    /// as those may since have been deleted or taken back.
    fn edits_of(&self, id: u32) -> impl Iterator<Item = (usize, &String)> {
        let end = (id, self.file_cols as u32);
        self.cells.range((id, 0)..end).map(|(&(_, c), v)| (c as usize, v))
    }

    fn file_fields(&self, id: u32) -> Vec<String> {
        if id >= self.file_rows {
            return Vec::new();
        }
        let line = self.loader.get_record_line(id as usize).unwrap_or_default();
        CsvParser::parse_line(&String::from_utf8_lossy(line)).unwrap_or_default()
    }

    /// A row as currently edited.
    pub fn row(&self, row: usize) -> Vec<String> {
        let Some(id) = self.id(row) else { return Vec::new() };
        let mut file = self.file_fields(id);
        if id < self.file_rows && self.same_columns() {
            for (col, value) in self.edits_of(id) {
                if col >= file.len() {
                    file.resize(col + 1, String::new());
                }
                file[col] = value.clone();
            }
            return file;
        }
        self.cols
            .iter()
            .map(|&col| match self.cells.get(&(id, col)) {
                Some(value) => value.clone(),
                None if (col as usize) < self.file_cols => {
                    file.get_mut(col as usize).map(std::mem::take).unwrap_or_default()
                }
                None => String::new(),
            })
            .collect()
    }

    pub fn cell(&self, row: usize, col: usize) -> String {
        self.row(row).into_iter().nth(col).unwrap_or_default()
    }

    /// Change cells, given as (row, column, value), as one undo step.
    pub fn set_cells(&mut self, edits: impl IntoIterator<Item = (usize, usize, String)>) {
        let changes: Vec<_> = edits
            .into_iter()
            .filter(|(r, c, value)| self.cell(*r, *c) != *value)
            .filter_map(|(r, c, value)| Some(((self.id(r)?, *self.cols.get(c)?), Some(value))))
            .collect();
        if !changes.is_empty() {
            self.record(Change::Cells(changes));
        }
    }

    /// Insert rows before position `at`, as one undo step.
    pub fn insert_rows(&mut self, at: usize, rows: Vec<Vec<String>>) {
        let at = at.min(self.len());
        let mut added = Vec::with_capacity(rows.len());
        let cells = Arc::make_mut(&mut self.cells);
        for (i, row) in rows.into_iter().enumerate() {
            let id = self.next_row;
            self.next_row += 1;
            // A new id has no earlier value, so these need no undo step
            for (value, &col) in row.into_iter().zip(&self.cols) {
                if !value.is_empty() {
                    cells.insert((id, col), value);
                }
            }
            added.push((at + i, id));
        }
        if !added.is_empty() {
            self.record(Change::InsertRows(added));
        }
    }

    pub fn delete_rows(&mut self, rows: &[usize]) {
        let mut rows: Vec<_> = rows.iter().copied().filter(|&r| r < self.len()).collect();
        rows.sort_unstable();
        rows.dedup();
        if !rows.is_empty() {
            self.record(Change::RemoveRows(rows));
        }
    }

    /// Insert an empty column, naming it in `header_row` if given.
    pub fn insert_column(&mut self, at: usize, header_row: Option<usize>, name: String) {
        let at = at.min(self.num_cols());
        let col = self.next_col;
        self.next_col += 1;
        if let Some(id) = header_row.and_then(|r| self.id(r)) {
            Arc::make_mut(&mut self.cells).insert((id, col), name);
        }
        self.record(Change::InsertColumn(at, col));
    }

    /// Delete a column. The last one stays, as a CSV cannot be without any.
    pub fn delete_column(&mut self, col: usize) -> bool {
        let possible = col < self.num_cols() && self.num_cols() > 1;
        if possible {
            self.record(Change::RemoveColumn(col));
        }
        possible
    }

    fn record(&mut self, change: Change) {
        let inverse = self.apply(change);
        self.undo.push(inverse);
        if self.undo.len() > MAX_HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
    }

    pub fn undo(&mut self) -> Option<Touched> {
        let change = self.undo.pop()?;
        let touched = Self::touched(&change);
        let inverse = self.apply(change);
        self.redo.push(inverse);
        self.dirty = true;
        Some(touched)
    }

    pub fn redo(&mut self) -> Option<Touched> {
        let change = self.redo.pop()?;
        let touched = Self::touched(&change);
        let inverse = self.apply(change);
        self.undo.push(inverse);
        self.dirty = true;
        Some(touched)
    }

    fn touched(change: &Change) -> Touched {
        match change {
            Change::Cells(_) => Touched::Cells,
            Change::InsertRows(_) | Change::RemoveRows(_) => Touched::Rows,
            Change::InsertColumn(..) | Change::RemoveColumn(_) => Touched::Columns,
        }
    }

    fn order_mut(&mut self) -> &mut Vec<u32> {
        let file_rows = self.file_rows;
        Arc::make_mut(self.order.get_or_insert_with(|| Arc::new((0..file_rows).collect())))
    }

    fn apply(&mut self, change: Change) -> Change {
        match change {
            Change::Cells(changes) => {
                let cells = Arc::make_mut(&mut self.cells);
                let mut previous: Vec<_> = changes
                    .into_iter()
                    .map(|(cell, value)| {
                        let old = match value {
                            Some(value) => cells.insert(cell, value),
                            None => cells.remove(&cell),
                        };
                        (cell, old)
                    })
                    .collect();
                // Taken back last-first, in case a cell appears twice
                previous.reverse();
                Change::Cells(previous)
            }
            Change::InsertRows(added) => {
                let order = self.order_mut();
                let mut merged = Vec::with_capacity(order.len() + added.len());
                let mut old = order.iter().copied();
                for &(at, id) in &added {
                    merged.extend(old.by_ref().take(at - merged.len()));
                    merged.push(id);
                }
                merged.extend(old);
                *order = merged;
                Change::RemoveRows(added.into_iter().map(|(at, _)| at).collect())
            }
            Change::RemoveRows(rows) => {
                let gone: HashSet<usize> = rows.iter().copied().collect();
                let order = self.order_mut();
                let removed = rows.iter().map(|&at| (at, order[at])).collect();
                let mut at = 0;
                order.retain(|_| {
                    at += 1;
                    !gone.contains(&(at - 1))
                });
                Change::InsertRows(removed)
            }
            Change::InsertColumn(at, id) => {
                self.cols.insert(at, id);
                Change::RemoveColumn(at)
            }
            Change::RemoveColumn(at) => Change::InsertColumn(at, self.cols.remove(at)),
        }
    }

    /// The line ending the file uses
    fn ending(&self) -> &'static [u8] {
        match self.loader.get_record_line(0) {
            Some(line) if line.ends_with(b"\r\n") => b"\r\n",
            Some(line) if line.ends_with(b"\r") => b"\r",
            _ => b"\n",
        }
    }

    /// One row as it is written to disk. Untouched rows are the file's bytes.
    fn record_bytes(&self, row: usize) -> Result<Cow<'_, [u8]>> {
        let id = self.id(row).context("No such row")?;
        if id >= self.file_rows {
            let fields = self.row(row).into_iter().map(String::into_bytes).collect();
            let mut bytes = join_record(fields)?;
            bytes.extend_from_slice(self.ending());
            return Ok(Cow::Owned(bytes));
        }

        let mut line = self
            .loader
            .get_record_line(id as usize)
            .with_context(|| format!("Row {} is no longer readable", id + 1))?;
        if id == 0 {
            line = line.strip_prefix(BOM).unwrap_or(line);
        }
        if self.same_columns() {
            let mut edits = self.edits_of(id).peekable();
            if edits.peek().is_none() {
                return Ok(Cow::Borrowed(line));
            }
            return Ok(Cow::Owned(edited_record(line, id as usize + 1, edits)?));
        }

        // Columns moved: rebuild the record, keeping fields past the header's
        let (file, ending) = split_record(line, id as usize + 1)?;
        let mut fields: Vec<Vec<u8>> = self
            .cols
            .iter()
            .map(|&col| match self.cells.get(&(id, col)) {
                Some(value) => value.clone().into_bytes(),
                None if (col as usize) < self.file_cols => {
                    file.get(col as usize).cloned().unwrap_or_default()
                }
                None => Vec::new(),
            })
            .collect();
        fields.extend(file.into_iter().skip(self.file_cols));
        let mut bytes = join_record(fields)?;
        bytes.extend_from_slice(ending);
        Ok(Cow::Owned(bytes))
    }

    /// A row as a line of text for the Text view.
    pub fn text(&self, row: usize) -> String {
        match self.record_bytes(row) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(_) => self.row(row).join(","),
        }
    }

    pub fn write(&self, out: &mut impl Write) -> Result<()> {
        let mut out = BufWriter::new(out);
        if self.loader.get_record_line(0).is_some_and(|l| l.starts_with(BOM)) {
            out.write_all(BOM)?;
        }

        let (mut unterminated, mut open_quote) = (false, false);
        for row in 0..self.len() {
            // Anything written after an unclosed quote would become part of it
            if open_quote {
                bail!("Row {row} has an unclosed quote, so no row can follow it");
            }
            let bytes = self.record_bytes(row)?;
            if unterminated {
                out.write_all(self.ending())?;
            }
            out.write_all(&bytes)?;
            unterminated = !matches!(bytes.last(), Some(b'\n' | b'\r'));
            open_quote = memchr::memchr_iter(b'"', &bytes).count() % 2 == 1;
        }

        out.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::save::atomic_write;
    use std::fs;

    fn opened(input: &[u8]) -> (tempfile::TempDir, std::path::PathBuf, Table) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("in.csv");
        fs::write(&path, input).unwrap();
        let table = Table::open(CsvLoader::new(&path).unwrap()).unwrap();
        (dir, path, table)
    }

    fn saved(table: &Table) -> Vec<u8> {
        let mut out = Vec::new();
        table.write(&mut out).unwrap();
        out
    }

    fn set(table: &mut Table, row: usize, col: usize, value: &str) {
        table.set_cells([(row, col, value.to_string())]);
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn untouched_rows_are_byte_identical() {
        let input = b"a,\"b\",c\r\n1,\xff,3\r\n4,5,6";
        assert_eq!(saved(&opened(input).2), input);
    }

    #[test]
    fn edits_are_quoted_and_line_endings_kept() {
        let (_dir, path, mut t) = opened(b"a,b\r\n1,2\r\n3,4");
        set(&mut t, 1, 1, "x,\"y\"");
        set(&mut t, 2, 0, "");
        // Save over the file that is currently mapped
        atomic_write(&path, |f| t.write(f)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"a,b\r\n1,\"x,\"\"y\"\"\"\r\n,4");
    }

    #[test]
    fn bom_short_rows_and_cr_only_files() {
        let mut t = opened(b"\xEF\xBB\xBFa,b\n\n").2;
        set(&mut t, 0, 0, "z");
        set(&mut t, 1, 1, "n");
        assert_eq!(saved(&t), b"\xEF\xBB\xBFz,b\n,n\n");

        let mut t = opened(b"a,b\r1,2\r").2;
        set(&mut t, 1, 0, "z");
        assert_eq!(saved(&t), b"a,b\rz,2\r");
    }

    #[test]
    fn refuses_to_drop_data_and_keeps_original() {
        // A stray quote makes the loader and the parser disagree on rows
        let input = b"a\"b,c\nd\"e,f\n";
        let (dir, path, mut t) = opened(input);
        set(&mut t, 0, 0, "z");
        assert!(atomic_write(&path, |f| t.write(f)).is_err());
        assert_eq!(fs::read(&path).unwrap(), input);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn rows_can_be_added_and_deleted_and_taken_back() {
        let input = b"\xEF\xBB\xBFn,v\r\na,1\r\nb,2\r\nc,3";
        let mut t = opened(input).2;

        t.insert_rows(4, vec![strings(&["d", "4"])]); // after a line with no ending
        t.delete_rows(&[1, 2]);
        t.insert_rows(1, vec![strings(&["new", "0"])]);
        assert_eq!(saved(&t), b"\xEF\xBB\xBFn,v\r\nnew,0\r\nc,3\r\nd,4\r\n");

        for _ in 0..3 {
            assert_eq!(t.undo(), Some(Touched::Rows));
        }
        assert_eq!(saved(&t), input);
        assert!(!t.can_undo() && t.redo().is_some());
        assert_eq!((t.len(), t.row(4)), (5, strings(&["d", "4"])));
    }

    #[test]
    fn columns_can_be_added_and_deleted_and_taken_back() {
        let input = b"n,v\na,1,extra\nb,2\n";
        let mut t = opened(input).2;

        t.insert_column(1, Some(0), "mid".into());
        set(&mut t, 1, 1, "x");
        assert!(t.delete_column(2));
        // A field past the header's columns survives
        assert_eq!(saved(&t), b"n,mid\na,x,extra\nb,\n");

        assert_eq!(t.undo(), Some(Touched::Columns));
        assert_eq!(t.row(1), strings(&["a", "x", "1"]));
        t.undo();
        t.undo();
        assert_eq!(saved(&t), input);
    }

    #[test]
    fn the_last_column_stays() {
        let mut t = Table::blank(1, 1);
        assert!(!t.delete_column(0));
        assert!(!t.is_dirty());
    }
}
