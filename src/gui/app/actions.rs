//! What can be done to the rows and columns of an open file.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{TryRecvError, channel};

use eframe::egui;

use super::{EditorState, Job};
use crate::backend::query::{self, Filter, Op, Query};
use crate::backend::table::Touched;

impl EditorState {
    /// How many rows are on show
    pub(super) fn shown_len(&self) -> usize {
        match self.view {
            Some(ref view) => view.len(),
            None => self.row_count().saturating_sub(self.header_offset()),
        }
    }

    /// The row shown at `index`
    pub(super) fn shown_row(&self, index: usize) -> usize {
        match self.view {
            Some(ref view) => view.get(index).map_or(0, |&r| r as usize),
            None => index + self.header_offset(),
        }
    }

    /// Where a row is shown, if it is
    pub(super) fn shown_index(&self, row: usize) -> Option<usize> {
        match self.view {
            Some(ref view) => view.iter().position(|&r| r as usize == row),
            None => row.checked_sub(self.header_offset()).filter(|&i| i < self.shown_len()),
        }
    }

    pub(super) fn select(&mut self, row: usize, col: usize) {
        self.selected_cell = Some((row, col));
        self.marked.clear();
        self.scroll_to = self.shown_index(row);
    }

    /// Bring the shown rows up to date with the search, filters and sort.
    pub(super) fn refresh(&mut self, ctx: &egui::Context) {
        if self.stale || self.query != self.applied || self.header_offset() != self.applied_offset {
            self.stale = false;
            self.applied = self.query.clone();
            self.applied_offset = self.header_offset();
            if let Some(job) = self.job.take() {
                job.cancel.store(true, Ordering::Relaxed);
            }
            if !self.query.is_active() {
                self.set_view(None);
            } else {
                let (table, query) = (self.table.snapshot(), self.query.clone());
                let first = self.header_offset();
                let cancel = Arc::new(AtomicBool::new(false));
                let (sender, result) = channel();
                let (cancelled, ctx) = (cancel.clone(), ctx.clone());
                std::thread::spawn(move || {
                    if let Some(rows) = query::run(&table, first, &query, &cancelled) {
                        let _ = sender.send(rows);
                        ctx.request_repaint();
                    }
                });
                self.job = Some(Job { result, cancel });
            }
        }

        match self.job.as_ref().map(|job| job.result.try_recv()) {
            Some(Ok(rows)) => {
                self.job = None;
                self.set_view(Some(rows));
            }
            Some(Err(TryRecvError::Disconnected)) => self.job = None,
            Some(Err(TryRecvError::Empty)) | None => {}
        }
    }

    fn set_view(&mut self, view: Option<Vec<u32>>) {
        self.view = view;
        self.plot = None;
        // Nothing hidden stays selected, so it cannot be deleted unseen
        self.marked.clear();
        if let Some((row, _)) = self.selected_cell
            && self.shown_index(row).is_none()
        {
            self.selected_cell = None;
            self.editing_cell = None;
        }
    }

    /// The rows an action applies to: the marked ones, else the selected one
    pub(super) fn target_rows(&self) -> Vec<usize> {
        if !self.marked.is_empty() {
            return self.marked.iter().copied().collect();
        }
        self.selected_cell
            .map(|(r, _)| r)
            .filter(|&r| r >= self.header_offset())
            .into_iter()
            .collect()
    }

    /// Insert rows before position `at`, showing them after `index` in the view.
    fn insert_shown(&mut self, at: usize, index: usize, rows: Vec<Vec<String>>) {
        let count = rows.len() as u32;
        self.table.insert_rows(at, rows);
        if let Some(ref mut view) = self.view {
            for row in view.iter_mut().filter(|r| **r as usize >= at) {
                *row += count;
            }
            let index = index.min(view.len());
            view.splice(index..index, (0..count).map(|i| at as u32 + i));
        }
        self.plot = None;
    }

    /// Add an empty row above or below the selection, or at the end.
    pub(super) fn add_row(&mut self, above: bool) {
        self.commit_pending_edit();
        if self.num_columns == 0 {
            return;
        }
        // An empty file needs its row of names first
        if self.row_count() == 0 && self.header_row {
            let names = (1..=self.num_columns).map(|c| format!("Column {c}")).collect();
            self.table.insert_rows(0, vec![names]);
        }
        let col = self.selected_cell.map_or(0, |(_, c)| c);
        let target = self.selected_cell.map(|(r, _)| r).filter(|&r| r >= self.header_offset());
        let at = match target {
            Some(row) if above => row,
            Some(row) => row + 1,
            None => self.row_count(),
        };
        let index = target
            .and_then(|r| self.shown_index(r))
            .map_or(self.shown_len(), |i| i + usize::from(!above));
        self.insert_shown(at, index, vec![Vec::new()]);
        self.select(at, col);
    }

    pub(super) fn duplicate_rows(&mut self) {
        self.commit_pending_edit();
        let rows = self.target_rows();
        let Some(&last) = rows.last() else { return };
        let copies = rows.iter().map(|&r| self.row_fields(r)).collect();
        let col = self.selected_cell.map_or(0, |(_, c)| c);
        let index = self.shown_index(last).map_or(self.shown_len(), |i| i + 1);
        self.insert_shown(last + 1, index, copies);
        self.select(last + 1, col);
    }

    pub(super) fn delete_rows(&mut self) {
        self.commit_pending_edit();
        let rows = self.target_rows();
        let Some(&first) = rows.first() else { return };
        // Stay at the same place in the list
        let index = self.shown_index(first);
        let col = self.selected_cell.map_or(0, |(_, c)| c);
        self.table.delete_rows(&rows);
        if let Some(ref mut view) = self.view {
            view.retain(|&r| rows.binary_search(&(r as usize)).is_err());
            for row in view.iter_mut() {
                *row -= rows.partition_point(|&gone| gone < *row as usize) as u32;
            }
        }
        self.plot = None;
        self.marked.clear();
        self.selected_cell = None;
        if let Some(index) = index
            && self.shown_len() > 0
        {
            self.select(self.shown_row(index.min(self.shown_len() - 1)), col);
        }
    }

    pub(super) fn insert_column(&mut self, at: usize) {
        self.commit_pending_edit();
        let header = (self.header_row && self.row_count() > 0).then_some(0);
        let taken = self.column_names();
        let name = (self.num_columns + 1..)
            .map(|n| format!("Column {n}"))
            .find(|n| !taken.contains(n))
            .unwrap_or_default();
        self.table.insert_column(at, header, name);
        let shift = |c: usize| if c >= at { c + 1 } else { c };
        for filter in &mut self.query.filters {
            filter.col = shift(filter.col);
        }
        self.query.sort = self.query.sort.map(|(c, d)| (shift(c), d));
        self.sync_columns();
        self.column_profile = None;
        if let Some((row, _)) = self.selected_cell {
            self.selected_cell = Some((row, at.min(self.num_columns - 1)));
        }
    }

    pub(super) fn delete_column(&mut self, col: usize) {
        self.commit_pending_edit();
        if !self.table.delete_column(col) {
            return;
        }
        let shift = |c: usize| if c > col { c - 1 } else { c };
        self.query.filters.retain(|f| f.col != col);
        for filter in &mut self.query.filters {
            filter.col = shift(filter.col);
        }
        self.query.sort = self.query.sort.filter(|&(c, _)| c != col).map(|(c, d)| (shift(c), d));
        // A search may have matched only in the deleted column
        self.stale = true;
        self.sync_columns();
        self.column_profile = None;
    }

    /// Match the column widths, graph and selection to the columns.
    pub(super) fn sync_columns(&mut self) {
        let cols = self.table.num_cols();
        if cols != self.num_columns {
            self.num_columns = cols;
            self.column_widths.resize(cols, 100.0);
            self.pick_graph_columns();
            self.plot = None;
        }
        self.selected_cell = self
            .selected_cell
            .filter(|&(r, _)| r < self.row_count() && cols > 0)
            .map(|(r, c)| (r, c.min(cols - 1)));
    }

    pub(super) fn step_history(&mut self, redo: bool) {
        let touched = if redo { self.table.redo() } else { self.table.undo() };
        match touched {
            Some(Touched::Cells) | None => self.plot = None,
            Some(Touched::Rows) => {
                self.view = None;
                self.marked.clear();
                self.stale = true;
            }
            Some(Touched::Columns) => {
                // The conditions may now point at other columns
                self.query.filters.clear();
                self.query.sort = None;
                self.column_profile = None;
                self.stale = true;
            }
        }
        self.sync_columns();
    }

    pub(super) fn add_filter(&mut self, col: usize, op: Op, value: String) {
        // Fill a condition still waiting for its value rather than pile them up
        self.query.filters.retain(Filter::is_ready);
        self.query.filters.push(Filter { col, op, value });
        self.show_filters = true;
    }

    pub(super) fn clear_query(&mut self) {
        self.query = Query::default();
        self.show_filters = false;
    }

    /// The selection as text: one cell, or marked rows separated by tabs
    pub(super) fn copied(&self) -> Option<String> {
        if self.marked.is_empty() {
            let (row, col) = self.selected_cell?;
            return Some(self.table.cell(row, col));
        }
        let clean = |v: &String| v.replace(['\t', '\n', '\r'], " ");
        let lines: Vec<_> = self
            .marked
            .iter()
            .map(|&r| self.row_fields(r).iter().map(clean).collect::<Vec<_>>().join("\t"))
            .collect();
        Some(lines.join("\n"))
    }

    /// Paste from the selected cell. Tabs and lines, as a spreadsheet copies
    /// them, fill a block; rows are added when it runs past the end.
    pub(super) fn paste(&mut self, text: &str) {
        let Some((row, col)) = self.selected_cell else { return };
        let text = text.strip_suffix('\n').unwrap_or(text);
        if !text.contains(['\t', '\n']) {
            self.table.set_cells([(row, col, text.to_string())]);
            self.plot = None;
            return;
        }
        let lines: Vec<Vec<&str>> = text
            .split('\n')
            .map(|l| l.trim_end_matches('\r').split('\t').collect())
            .collect();
        let start = self.shown_index(row).unwrap_or(0);
        let mut edits = Vec::new();
        let mut extra = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            if start + i < self.shown_len() {
                let target = self.shown_row(start + i);
                edits.extend(
                    line.iter()
                        .enumerate()
                        .filter(|(j, _)| col + j < self.num_columns)
                        .map(|(j, v)| (target, col + j, v.to_string())),
                );
            } else {
                let mut fields = vec![String::new(); self.num_columns];
                for (field, value) in fields.iter_mut().skip(col).zip(line) {
                    *field = value.to_string();
                }
                extra.push(fields);
            }
        }
        self.table.set_cells(edits);
        if !extra.is_empty() {
            self.insert_shown(self.row_count(), self.shown_len(), extra);
        }
        self.plot = None;
    }

    /// Select the next or previous cell that contains the search text.
    pub(super) fn find_next(&mut self, backwards: bool) {
        let (rows, cols) = (self.shown_len(), self.num_columns);
        if self.query.search.is_empty() || rows == 0 || cols == 0 {
            return;
        }
        let total = rows * cols;
        let from = self
            .selected_cell
            .and_then(|(r, c)| Some(self.shown_index(r)? * cols + c))
            .unwrap_or(if backwards { 0 } else { total - 1 });
        let mut fields = (usize::MAX, Vec::new());
        // Shown rows all match, so this ends within a row or two
        for step in 1..=total {
            let at = if backwards { (from + total - step) % total } else { (from + step) % total };
            let (row, col) = (self.shown_row(at / cols), at % cols);
            if fields.0 != row {
                fields = (row, self.row_fields(row));
            }
            if fields.1.get(col).is_some_and(|v| query::contains(v, &self.query.search)) {
                self.select(row, col);
                return;
            }
        }
    }
}
