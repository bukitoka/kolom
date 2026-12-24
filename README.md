<p align="center">
  <img src="docs/icon.png" width="112" alt="Kolom icon: three columns, the middle one highlighted">
</p>

<h1 align="center">Kolom</h1>

<p align="center">
  A CSV viewer and editor for the Mac that stays quick on big files.<br>
  Written in Rust with <a href="https://github.com/emilk/egui">egui</a>. "Kolom" is Indonesian for "column".
</p>

![A file open in the table view, with the toolbar for rows, columns, filtering and search](docs/table.png)

## Find what you need

Press `⌘F` and type: only rows containing the text stay, with the matching cells highlighted, and `Return` steps through them. Click a column name to sort it, and again to reverse. **Filter** narrows by conditions such as "qty is greater than 6". None of this changes the file.

## Know a column before you touch it

Click a cell and press `⌘B`. Kolom shows the column's type, empty and unique values, range, mean, and most frequent entries. It reads the first 1,000 rows on show, so it follows your search and filters.

## Plot two columns

Press `⌘3`, then choose what goes on each axis. The row number works as an X axis too. Plots use up to 5,000 rows.

## What it does

- **Large files.** Files are memory mapped and indexed, not loaded. A 2-million-row, 140 MB file took about 146 MB of memory on an Apple Silicon Mac.
- **Several files at once.** Switch between them in the sidebar. Unsaved ones get a dot, and closing or quitting asks first.
- **Editing.** Select a cell and type to replace it. `Return` moves down, `Tab` moves across. Add, duplicate and delete rows and columns in any file, paste a block from a spreadsheet, and undo any of it. Click row numbers, with `⇧` or `⌘`, to pick several.
- **Careful saving.** Rows you did not touch are written back byte for byte (unless you add, delete or move columns), and a failed save leaves the old file intact.
- **Three views.** Table, raw text and graph.
- **JSON.** See any row as JSON, or export the whole file.
- **Feels at home on macOS.** Menu bar, translucent sidebar, separate Settings and About windows.
- **Yours to adjust.** Themes, text size, row height, and optional Vim keys.

## Shortcuts

| Action | Keys |
| --- | --- |
| New, Open | `⌘N`, `⌘O` |
| Save, Save As | `⌘S`, `⇧⌘S` |
| Export as JSON | `⇧⌘E` |
| Undo, Redo | `⌘Z`, `⇧⌘Z` |
| Search | `⌘F` |
| Edit the cell | `Return`, `F2`, or just type |
| Add a row below, above | `⌘Return`, `⇧⌘Return` |
| Duplicate, delete rows | `⌘D`, `⌘Delete` |
| Copy, cut, paste | `⌘C`, `⌘X`, `⌘V` |
| Table, Text, Graph | `⌘1`, `⌘2`, `⌘3` |
| Column profile | `⌘B` |
| Show or hide the sidebar | `⌃⌘S` |
| Settings | `⌘,` |
| Close the file | `⌘W` |

## Start

Open a file, make a new one, or drop files onto the window.

![The welcome screen with Open and New CSV buttons](docs/welcome.png)

To open CSV files with Kolom by double click, select one in Finder, press `⌘I`, choose Kolom under **Open with**, then click **Change All**.

## Build

Install [Rust](https://www.rust-lang.org/tools/install), then make the app bundle:

```bash
./scripts/bundle_mac.sh
```

It appears at `target/release/mac/Kolom.app`. Drag it to Applications.

To run from source with one of the sample files:

```bash
cargo run --release -- --file docs/sample/coffee_sales.csv
```

Run the tests with `cargo test`. After changing `assets/make_icon.swift`, regenerate the icons with `./scripts/make_icon.sh`.

## Files and settings

`.csv` files are read and written in place. New files can also be saved as `.kol`, a zip archive holding the data. Settings live in `~/Library/Application Support/Kolom`.
