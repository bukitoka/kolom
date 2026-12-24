//! Which rows to show, and in what order. The data itself is never changed.

use std::cmp::Ordering;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::table::Table;

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Op {
    Contains,
    NotContains,
    Equals,
    NotEquals,
    StartsWith,
    Greater,
    Less,
    Empty,
    NotEmpty,
}

impl Op {
    pub const ALL: [Op; 9] = [
        Op::Contains,
        Op::NotContains,
        Op::Equals,
        Op::NotEquals,
        Op::StartsWith,
        Op::Greater,
        Op::Less,
        Op::Empty,
        Op::NotEmpty,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Op::Contains => "contains",
            Op::NotContains => "does not contain",
            Op::Equals => "is",
            Op::NotEquals => "is not",
            Op::StartsWith => "starts with",
            Op::Greater => "is greater than",
            Op::Less => "is less than",
            Op::Empty => "is empty",
            Op::NotEmpty => "is not empty",
        }
    }

    pub fn needs_value(self) -> bool {
        !matches!(self, Op::Empty | Op::NotEmpty)
    }
}

#[derive(PartialEq, Clone, Debug)]
pub struct Filter {
    pub col: usize,
    pub op: Op,
    pub value: String,
}

impl Filter {
    /// Whether this condition is filled in enough to apply
    pub fn is_ready(&self) -> bool {
        !self.op.needs_value() || !self.value.is_empty()
    }

    fn matches(&self, cell: &str) -> bool {
        let value = self.value.as_str();
        let same = || match (number(cell), number(value)) {
            (Some(a), Some(b)) => a == b,
            _ => cell.to_lowercase() == value.to_lowercase(),
        };
        let order = || match (number(cell), number(value)) {
            (Some(a), Some(b)) => a.partial_cmp(&b),
            // Text against a number is neither above nor below it
            (None, Some(_)) => None,
            _ => Some(cell.to_lowercase().cmp(&value.to_lowercase())),
        };
        match self.op {
            Op::Contains => contains(cell, value),
            Op::NotContains => !contains(cell, value),
            Op::Equals => same(),
            Op::NotEquals => !same(),
            Op::StartsWith => cell.to_lowercase().starts_with(&value.to_lowercase()),
            Op::Greater => !cell.is_empty() && order() == Some(Ordering::Greater),
            Op::Less => !cell.is_empty() && order() == Some(Ordering::Less),
            Op::Empty => cell.trim().is_empty(),
            Op::NotEmpty => !cell.trim().is_empty(),
        }
    }
}

#[derive(PartialEq, Clone, Debug, Default)]
pub struct Query {
    /// Rows must have this in some cell
    pub search: String,
    /// Rows must meet all of these
    pub filters: Vec<Filter>,
    /// Column to sort by, and whether descending
    pub sort: Option<(usize, bool)>,
}

impl Query {
    pub fn is_active(&self) -> bool {
        !self.search.is_empty() || self.sort.is_some() || self.filters.iter().any(Filter::is_ready)
    }
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse().ok().filter(|n: &f64| n.is_finite())
}

/// Case-insensitive substring test
pub fn contains(cell: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if cell.is_ascii() && needle.is_ascii() {
        return cell.as_bytes().windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle.as_bytes()));
    }
    cell.to_lowercase().contains(&needle.to_lowercase())
}

/// Numbers sort by size and come before text
enum Key {
    Number(f64),
    Text(String),
    Empty,
}

impl Key {
    fn of(cell: &str) -> Self {
        match number(cell) {
            Some(n) => Key::Number(n),
            None if cell.trim().is_empty() => Key::Empty,
            None => Key::Text(cell.to_lowercase()),
        }
    }

    fn compare(&self, other: &Self, descending: bool) -> Ordering {
        let order = match (self, other) {
            // Empty cells stay at the bottom in both directions
            (Key::Empty, Key::Empty) => return Ordering::Equal,
            (Key::Empty, _) => return Ordering::Greater,
            (_, Key::Empty) => return Ordering::Less,
            (Key::Number(a), Key::Number(b)) => a.total_cmp(b),
            (Key::Number(_), Key::Text(_)) => Ordering::Less,
            (Key::Text(_), Key::Number(_)) => Ordering::Greater,
            (Key::Text(a), Key::Text(b)) => a.cmp(b),
        };
        if descending { order.reverse() } else { order }
    }
}

/// The positions of the rows to show, from `first` on. None if cancelled.
pub fn run(table: &Table, first: usize, query: &Query, cancel: &AtomicBool) -> Option<Vec<u32>> {
    let filters: Vec<_> = query.filters.iter().filter(|f| f.is_ready()).collect();
    let mut found = Vec::new();
    for row in first..table.len() {
        if row % 4096 == 0 && cancel.load(Relaxed) {
            return None;
        }
        let fields = table.row(row);
        let cell = |col: usize| fields.get(col).map_or("", String::as_str);
        let searched = query.search.is_empty()
            || (0..table.num_cols()).any(|c| contains(cell(c), &query.search));
        if searched && filters.iter().all(|f| f.matches(cell(f.col))) {
            let key = query.sort.map_or(Key::Empty, |(col, _)| Key::of(cell(col)));
            found.push((key, row as u32));
        }
    }
    if let Some((_, descending)) = query.sort {
        found.sort_by(|a, b| a.0.compare(&b.0, descending));
    }
    Some(found.into_iter().map(|(_, row)| row).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(query: Query) -> Vec<u32> {
        let table = Table::from_csv("name,qty\nbeta,10\nAlpha,9\ngamma,\ndelta,n/a\n").unwrap();
        run(&table, 1, &query, &AtomicBool::new(false)).unwrap()
    }

    fn filter(col: usize, op: Op, value: &str) -> Query {
        Query { filters: vec![Filter { col, op, value: value.into() }], ..Default::default() }
    }

    #[test]
    fn search_ignores_case_and_looks_in_every_column() {
        assert_eq!(shown(Query { search: "ALPH".into(), ..Default::default() }), [2]);
        assert_eq!(shown(Query { search: "10".into(), ..Default::default() }), [1]);
    }

    #[test]
    fn filters_compare_numbers_by_size() {
        assert_eq!(shown(filter(1, Op::Greater, "9")), [1]);
        assert_eq!(shown(filter(1, Op::Less, "10")), [2]);
        assert_eq!(shown(filter(1, Op::Equals, "10.0")), [1]);
        assert_eq!(shown(filter(1, Op::Empty, "")), [3]);
        // A condition without its value yet hides nothing
        assert_eq!(shown(filter(0, Op::Equals, "")), [1, 2, 3, 4]);
    }

    #[test]
    fn sorting_keeps_empty_cells_last() {
        let sorted = |col, desc| shown(Query { sort: Some((col, desc)), ..Default::default() });
        assert_eq!(sorted(0, false), [2, 1, 4, 3]);
        assert_eq!(sorted(1, false), [2, 1, 4, 3]);
        assert_eq!(sorted(1, true), [4, 1, 2, 3]);
    }
}
