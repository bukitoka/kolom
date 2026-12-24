use anyhow::Result;
use csv::ByteRecord;

pub struct CsvParser;

impl CsvParser {
    /// Parses a raw line string into a vector of fields.
    /// This is strict parsing; real world usage might need to handle malformed lines gracefully.
    pub fn parse_line(line: &str) -> Result<Vec<String>> {
        // Without quotes a record is just split at its commas, which skips
        // building a CSV reader for every row on screen
        let body = line.strip_prefix('\u{feff}').unwrap_or(line).trim_end_matches(['\r', '\n']);
        if !body.contains(['"', '\r', '\n']) {
            return Ok(match body {
                "" => Vec::new(),
                _ => body.split(',').map(str::to_owned).collect(),
            });
        }
        Self::parse_quoted(line)
    }

    fn parse_quoted(line: &str) -> Result<Vec<String>> {
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            // The default buffer is 8 KiB, allocated again for every line
            .buffer_capacity(line.len() + 1)
            .from_reader(line.as_bytes());

        let mut record = ByteRecord::new();
        if reader.read_byte_record(&mut record)? {
            let fields = record.iter()
                .map(|f| String::from_utf8_lossy(f).into_owned())
                .collect();
            Ok(fields)
        } else {
            // Empty line or parse error that resulted in no record
             Ok(vec![])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple() {
        let line = "a,b,c";
        let fields = CsvParser::parse_line(line).unwrap();
        assert_eq!(fields, vec!["a", "b", "c"]);
    }

    #[test]
    fn shortcut_agrees_with_the_csv_crate() {
        for line in ["", "\n", "\r\n", "a", "a,b\r\n", ",", "a,,c,", " a , b ", "\u{feff}a,b", "é,ü\n", "a\tb;c"] {
            let expected = CsvParser::parse_quoted(line).unwrap();
            assert_eq!(CsvParser::parse_line(line).unwrap(), expected, "{line:?}");
        }
    }

    #[test]
    fn test_parse_quotes() {
        let line = "a,\"b,c\",d";
        let fields = CsvParser::parse_line(line).unwrap();
        assert_eq!(fields, vec!["a", "b,c", "d"]);
    }
}
