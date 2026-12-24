use std::fs::{self, File};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use anyhow::{Context, Result, bail};
use csv::ByteRecord;

pub const BOM: &[u8] = b"\xEF\xBB\xBF";

/// Write to a temporary file next to `path`, then rename it over `path`.
/// A failed write leaves the old file intact, and an open memory map of
/// the old file stays valid.
pub fn atomic_write(path: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    // Write through symlinks instead of replacing them.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };

    let mut builder = tempfile::Builder::new();
    // Still subject to the umask, like a normal file creation.
    builder.permissions(fs::Permissions::from_mode(0o666));
    let mut temp = builder.tempfile_in(dir).context("Failed to create temporary file")?;

    write(temp.as_file_mut())?;
    if let Ok(existing) = fs::metadata(&path) {
        temp.as_file().set_permissions(existing.permissions())?;
    }
    temp.as_file().sync_all()?;
    temp.persist(&path)
        .with_context(|| format!("Failed to replace {:?}", path))?;
    Ok(())
}

fn split_ending(line: &[u8]) -> (&[u8], &'static [u8]) {
    let ending: &[u8] = if line.ends_with(b"\r\n") {
        b"\r\n"
    } else if line.ends_with(b"\n") {
        b"\n"
    } else if line.ends_with(b"\r") {
        b"\r"
    } else {
        b""
    };
    (&line[..line.len() - ending.len()], ending)
}

/// A record's fields and its line ending. `row` is only for the error message.
pub fn split_record(line: &[u8], row: usize) -> Result<(Vec<Vec<u8>>, &'static [u8])> {
    let (body, ending) = split_ending(line);
    let mut records = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(body)
        .into_byte_records();
    let record = records.next().transpose()?.unwrap_or_default();
    // Rewriting such a row would silently drop everything after the first record.
    if records.next().is_some() {
        bail!("Row {} cannot be saved: unbalanced quoting", row);
    }
    Ok((record.iter().map(<[u8]>::to_vec).collect(), ending))
}

/// Fields as one quoted record, without a line ending.
pub fn join_record(fields: Vec<Vec<u8>>) -> Result<Vec<u8>> {
    let mut writer = csv::WriterBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_writer(Vec::new());
    writer.write_byte_record(&ByteRecord::from(fields))?;
    let mut bytes = writer.into_inner().map_err(|e| io::Error::other(e.to_string()))?;
    bytes.pop(); // the writer's own newline
    Ok(bytes)
}

/// Re-serialize one record with edits applied, keeping its line ending.
pub fn edited_record<'a>(
    line: &[u8],
    row: usize,
    edits: impl Iterator<Item = (usize, &'a String)>,
) -> Result<Vec<u8>> {
    let (mut fields, ending) = split_record(line, row)?;
    for (col, value) in edits {
        if col >= fields.len() {
            fields.resize(col + 1, Vec::new());
        }
        fields[col] = value.clone().into_bytes();
    }
    let mut out = join_record(fields)?;
    out.extend_from_slice(ending);
    Ok(out)
}
