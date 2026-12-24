use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Metadata stored in the .kol archive. Fields written by older versions
/// are ignored on reading.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KolMetadata {
    pub version: u32,
}

impl Default for KolMetadata {
    fn default() -> Self {
        Self { version: 1 }
    }
}


/// Save data and metadata as a .kol archive
pub fn save_kol(path: &Path, csv_data: &str, metadata: &KolMetadata) -> Result<()> {
    super::save::atomic_write(path, |file| {
    let mut zip = ZipWriter::new(file);
    
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o644);

    // Write CSV data
    zip.start_file("data.csv", options)
        .context("Failed to add data.csv to archive")?;
    zip.write_all(csv_data.as_bytes())
        .context("Failed to write CSV data")?;

    // Write metadata
    let metadata_json = serde_json::to_string_pretty(metadata)
        .context("Failed to serialize metadata")?;
    zip.start_file("metadata.json", options)
        .context("Failed to add metadata.json to archive")?;
    zip.write_all(metadata_json.as_bytes())
        .context("Failed to write metadata")?;

    zip.finish().context("Failed to finalize archive")?;
    Ok(())
    })
}

/// Largest entry we unpack, so a crafted archive cannot exhaust memory
const MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;

fn read_entry(archive: &mut ZipArchive<File>, name: &str) -> Result<String> {
    let entry = archive
        .by_name(name)
        .with_context(|| format!("{} not found in archive", name))?;
    let mut text = String::new();
    entry
        .take(MAX_ENTRY_BYTES + 1)
        .read_to_string(&mut text)
        .with_context(|| format!("Failed to read {}", name))?;
    if text.len() as u64 > MAX_ENTRY_BYTES {
        anyhow::bail!("{} is too large to open", name);
    }
    Ok(text)
}

/// Load a .kol archive
pub fn load_kol(path: &Path) -> Result<(String, KolMetadata)> {
    let file = File::open(path).context("Failed to open .kol file")?;
    let mut archive = ZipArchive::new(file).context("Failed to read .kol archive")?;

    let csv_data = read_entry(&mut archive, "data.csv")?;
    let metadata = serde_json::from_str(&read_entry(&mut archive, "metadata.json")?)
        .context("Failed to parse metadata")?;

    Ok((csv_data, metadata))
}

/// Check if a file is a .kol archive
pub fn is_kol_file(path: &Path) -> bool {
    path.extension()
        .map(|ext| ext.eq_ignore_ascii_case("kol"))
        .unwrap_or(false)
}
