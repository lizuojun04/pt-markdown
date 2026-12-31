use memchr::{memchr, memchr3};
use pt_document::Sheet;
use std::{borrow::Cow, ops::Range};

// Checkpoints bound seeks into very wide records without an offset per cell.
const STEP: usize = 32;

struct Index {
    delimiter: u8,
    rows: Vec<usize>,
    offsets: Vec<usize>,
    columns: usize,
}

pub fn delimited(source: &str, delimiter: u8) -> Result<Box<dyn Sheet>, String> {
    if !matches!(delimiter, b',' | b'\t') {
        return Err("Expected comma or tab delimiter".into());
    }
    let bytes = source.as_bytes();
    let mut table = Index {
        delimiter,
        rows: vec![],
        offsets: vec![],
        columns: 0,
    };
    let mut at = 0;
    while at < bytes.len() {
        if matches!(bytes[at], b'\n' | b'\r') {
            at += 1;
            continue;
        }
        table.rows.push(table.offsets.len());
        let mut col = 0;
        loop {
            if col % STEP == 0 {
                table.offsets.push(at);
            }
            let end = field_end(bytes, at, delimiter);
            col += 1;
            at = end + 1;
            if bytes.get(end) != Some(&delimiter) {
                break;
            }
        }
        table.columns = table.columns.max(col);
    }
    table.rows.push(table.offsets.len());
    Ok(Box::new(table))
}

// Only a quote at the start of a field opens a quoted region. CR/LF and
// delimiters inside it are data, and a doubled quote stays inside the field.
fn field_end(bytes: &[u8], mut at: usize, delimiter: u8) -> usize {
    if bytes.get(at) == Some(&b'"') {
        at += 1;
        loop {
            let Some(n) = memchr(b'"', &bytes[at..]) else {
                return bytes.len();
            };
            at += n + 1;
            if bytes.get(at) != Some(&b'"') {
                break;
            }
            at += 1;
        }
    }
    memchr3(delimiter, b'\n', b'\r', &bytes[at..]).map_or(bytes.len(), |n| at + n)
}

fn decode(field: &str) -> Cow<'_, str> {
    let Some(inner) = field.strip_prefix('"') else {
        return Cow::Borrowed(field);
    };
    let inner = inner.strip_suffix('"').unwrap_or(inner);
    if inner.contains("\"\"") {
        Cow::Owned(inner.replace("\"\"", "\""))
    } else {
        Cow::Borrowed(inner)
    }
}

impl Sheet for Index {
    fn record_start(&self, row: usize) -> Option<usize> {
        self.offsets.get(*self.rows.get(row)?).copied()
    }
    fn records(&self) -> usize {
        self.rows.len() - 1
    }
    fn columns(&self) -> usize {
        self.columns
    }
    fn cells<'a>(
        &'a self,
        source: &'a str,
        row: usize,
        columns: Range<usize>,
    ) -> Vec<Cow<'a, str>> {
        if row >= self.records() || columns.is_empty() || columns.start >= self.columns {
            return vec![];
        }
        let block = columns.start / STEP;
        let offsets = &self.offsets[self.rows[row]..self.rows[row + 1]];
        let Some(mut at) = offsets.get(block).copied() else {
            return vec![];
        };
        let bytes = source.as_bytes();
        let stop = columns.end.min(self.columns);
        let mut cells = Vec::with_capacity(stop - columns.start);
        for col in block * STEP..stop {
            let end = field_end(bytes, at, self.delimiter);
            if col >= columns.start {
                cells.push(decode(&source[at..end]));
            }
            if bytes.get(end) != Some(&self.delimiter) {
                break;
            }
            at = end + 1;
        }
        cells
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indexed_slices_match_reference_including_cross_record_quotes() {
        for sep in [b',', b'\t'] {
            let mut input = String::new();
            for i in 0..31 {
                let mut w = csv::WriterBuilder::new().delimiter(sep).from_writer(vec![]);
                w.write_record((0..(i * 19 % 133 + 1)).map(|n| {
                    [
                        "",
                        "a",
                        "abc,def",
                        "a\tb",
                        "x\"y",
                        "\n",
                        "a\r\nb",
                        "\"",
                        "中🏙️",
                        "0",
                        "   ",
                    ][(n + 3 * i) % 11]
                }))
                .unwrap();
                input.push_str(&String::from_utf8(w.into_inner().unwrap()).unwrap());
                input.push_str("\r\n");
            }
            input.push_str("last");
            let index = delimited(&input, sep).unwrap();
            let expected = csv::ReaderBuilder::new()
                .has_headers(false)
                .flexible(true)
                .delimiter(sep)
                .from_reader(input.as_bytes())
                .records()
                .map(Result::unwrap)
                .collect::<Vec<_>>();
            assert_eq!(index.records(), expected.len());
            for (row, r) in expected.iter().enumerate() {
                for start in 0..=r.len() {
                    assert_eq!(
                        index.cells(&input, row, start..start + 35),
                        r.iter().skip(start).take(35).collect::<Vec<_>>()
                    );
                }
            }
        }
    }
}
