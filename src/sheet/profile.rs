use pt_document::Sheet;
use unicode_width::UnicodeWidthStr;

// Include both endpoints while bounding width analysis independently of file length.
const SAMPLE: usize = 256;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataType {
    Number,
    Boolean,
    Date,
    Timestamp,
    Text,
    Path,
    LongText,
}

#[derive(Clone, Copy, Debug)]
pub struct Column {
    pub kind: DataType,
    pub minimum: usize,
    pub ideal: usize,
    pub maximum: usize,
}

fn date(s: &[u8]) -> bool {
    s.len() >= 10
        && matches!(s[4], b'-' | b'/')
        && s[7] == s[4]
        && s[..10]
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
}

fn classify(s: &str) -> DataType {
    use DataType::*;
    let b = s.as_bytes();
    if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("false") {
        return Boolean;
    }
    if date(b) {
        if b.len() == 10 {
            return Date;
        }
        if b.len() >= 19 && matches!(b[10], b'T' | b' ') && b[13] == b':' && b[16] == b':' {
            return Timestamp;
        }
    }
    if b.iter().all(u8::is_ascii_digit) || s.parse::<f64>().is_ok() {
        return Number;
    }
    if s.starts_with(['/', '\\'])
        || s.contains("://")
        || (!s.contains(char::is_whitespace) && s.contains(['/', '\\']))
    {
        return Path;
    }
    Text
}

fn width(value: &str) -> u8 {
    if value.is_ascii() && !value.as_bytes().iter().any(u8::is_ascii_control) {
        return value.len().min(80) as u8;
    }
    let mut max = 0;
    for line in value.split(['\n', '\r']) {
        max = max.max(if line.chars().any(char::is_control) {
            crate::layout::clean(line).width()
        } else {
            line.width()
        });
        if max >= 80 {
            return 80;
        }
    }
    max as u8
}

#[derive(Default)]
struct Sample {
    name: u8,
    sizes: Vec<u8>,
    kind: Option<DataType>,
}
impl Sample {
    fn add(&mut self, value: &str) {
        let s = value.trim();
        if s.is_empty() {
            return;
        }
        self.sizes.push(width(value));
        if self.kind != Some(DataType::Text) {
            let kind = classify(s);
            self.kind = Some(match self.kind {
                Some(previous) if previous != kind => DataType::Text,
                _ => kind,
            });
        }
    }
    fn finish(mut self) -> Column {
        use DataType::*;
        let p95 = match self.sizes.len() {
            0 => 0,
            n => *self.sizes.select_nth_unstable((n * 95).div_ceil(100) - 1).1 as usize,
        };
        let kind = match self.kind.unwrap_or(Text) {
            Text if p95 > 40 => LongText,
            other => other,
        };
        let (floor, maximum) = match kind {
            Number => (12, 12),
            Boolean => (5, 5),
            Date => (10, 10),
            Timestamp => (19, 25),
            Text => (12, 40),
            Path => (20, 60),
            LongText => (20, 80),
        };
        let widest = self.sizes.into_iter().max().unwrap_or(0) as usize;
        let content = if kind == Number {
            widest
        } else {
            // A rare wide glyph must still fit a column of one-letter labels.
            p95.max(widest.min(2))
        };
        let ideal = content.max(self.name as usize).clamp(1, maximum);
        Column {
            kind,
            minimum: ideal.min(floor),
            ideal,
            maximum,
        }
    }
}

pub(crate) fn profile(data: &dyn Sheet, source: &str) -> Vec<Column> {
    let n = data.columns();
    if n == 0 {
        return vec![];
    }
    let mut stats: Vec<Sample> = (0..n).map(|_| Sample::default()).collect();
    for (sample, h) in stats.iter_mut().zip(data.cells(source, 0, 0..n)) {
        sample.name = width(&h);
    }
    let count = data.records().saturating_sub(1);
    let samples = count.min(SAMPLE);
    for i in 0..samples {
        let row = 1 + i * (count - 1) / (samples - 1).max(1);
        for (sample, value) in stats.iter_mut().zip(data.cells(source, row, 0..n)) {
            sample.add(&value);
        }
    }
    stats.into_iter().map(Sample::finish).collect()
}
