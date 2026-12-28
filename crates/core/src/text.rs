//! CSV files as spreadsheets save them (RFC 4180): UTF-8 with or without a byte
//! order mark, a comma, semicolon or tab between fields, fields in double quotes
//! when they hold a separator, a quote or a line break, and `""` for a quote
//! inside one.
use serde::{Deserialize, Serialize};

const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";
const QUOTE: u8 = b'"';
/// Marks a cell as text in spreadsheets. Exports put it before text that a
/// spreadsheet would run as a formula; imports take it off again.
const TEXT_MARKER: char = '\'';
/// First characters that make a spreadsheet read a cell as a formula.
const FORMULA_STARTS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// Data rows a file may hold, not counting the header.
pub const MAX_ROWS: u64 = 50_000;
pub const MAX_COLUMNS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Separator {
    Comma,
    Semicolon,
    Tab,
}
impl Separator {
    pub fn byte(self) -> u8 {
        match self {
            Self::Comma => b',',
            Self::Semicolon => b';',
            Self::Tab => b'\t',
        }
    }
    /// The one the header row uses most outside quotes; a comma when it uses none.
    fn detect(text: &[u8]) -> Self {
        let mut counts = [(Self::Comma, 0), (Self::Semicolon, 0), (Self::Tab, 0)];
        let mut quoted = false;
        for &byte in text {
            match byte {
                QUOTE => quoted = !quoted,
                b'\n' | b'\r' if !quoted => break,
                _ if quoted => {}
                byte => {
                    for (separator, count) in &mut counts {
                        if separator.byte() == byte {
                            *count += 1;
                        }
                    }
                }
            }
        }
        counts
            .into_iter()
            .rev()
            .max_by_key(|(_, count)| *count)
            .filter(|(_, count)| *count > 0)
            .map_or(Self::Comma, |(separator, _)| separator)
    }
}

/// Why a file can't be imported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileProblem {
    NotUtf8,
    /// It has no header row.
    Empty,
    /// A quoted field never ends, or text follows its closing quote.
    Malformed {
        line: u64,
    },
    RowTooLong {
        row: u64,
        columns: usize,
    },
    TooManyRows,
    TooManyColumns,
    TooLarge,
}

/// One row, with its number as a spreadsheet shows it (the header is usually 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub number: u64,
    pub cells: Vec<String>,
}

/// Where a row starts, as saved in a run's checkpoint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub offset: u64,
    /// The rows and lines before it.
    pub row: u64,
    pub line: u64,
}

/// How the rows of a file are read, as saved in a run's checkpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Format {
    pub separator: Separator,
    pub columns: usize,
    /// Where the row after the header starts.
    pub start: Place,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub format: Format,
    pub header: Vec<String>,
}

/// What reading one record found.
enum Record {
    End,
    /// The bytes at hand end before the record does.
    Cut,
    Fields(Vec<String>),
}

/// Reads rows from a part of a file that starts at `place`.
pub struct Rows<'a> {
    bytes: &'a [u8],
    at: usize,
    /// Whether the file ends where `bytes` do.
    complete: bool,
    separator: u8,
    columns: Option<usize>,
    place: Place,
}

impl Layout {
    /// Reads the header of a whole file.
    pub fn read(bytes: &[u8]) -> Result<Self, FileProblem> {
        // UTF-16 without a byte order mark reads as UTF-8 full of NULs.
        if std::str::from_utf8(bytes).is_err() || bytes.contains(&0) {
            return Err(FileProblem::NotUtf8);
        }
        let mark = if bytes.starts_with(BYTE_ORDER_MARK) {
            BYTE_ORDER_MARK.len()
        } else {
            0
        };
        let separator = Separator::detect(&bytes[mark..]);
        let mut rows = Rows {
            bytes,
            at: mark,
            complete: true,
            separator: separator.byte(),
            columns: None,
            place: Place {
                offset: mark as u64,
                ..Place::default()
            },
        };
        let header = rows.next_row()?.ok_or(FileProblem::Empty)?;
        if header.cells.len() > MAX_COLUMNS {
            return Err(FileProblem::TooManyColumns);
        }
        Ok(Self {
            format: Format {
                separator,
                columns: header.cells.len(),
                start: rows.place,
            },
            header: header
                .cells
                .iter()
                .map(|cell| cell.trim().to_owned())
                .collect(),
        })
    }
}

impl Format {
    /// The rows of `bytes`, a part of the file starting at `place`.
    pub fn rows<'a>(&self, bytes: &'a [u8], place: Place, complete: bool) -> Rows<'a> {
        Rows {
            bytes,
            at: 0,
            complete,
            separator: self.separator.byte(),
            columns: Some(self.columns),
            place,
        }
    }
}

impl Rows<'_> {
    /// Where the next row starts.
    pub fn place(&self) -> Place {
        self.place
    }

    /// The next row that isn't blank, as wide as the header. `None` at the end of
    /// the bytes at hand; a row they cut short is left for the next part.
    pub fn next_row(&mut self) -> Result<Option<Row>, FileProblem> {
        loop {
            let mut cells = match self.record()? {
                Record::End | Record::Cut => return Ok(None),
                Record::Fields(cells) => cells,
            };
            if cells.iter().all(|cell| cell.trim().is_empty()) {
                continue;
            }
            if let Some(columns) = self.columns {
                // Spreadsheets sometimes leave empty fields after the last column.
                if cells
                    .iter()
                    .skip(columns)
                    .any(|cell| !cell.trim().is_empty())
                {
                    return Err(FileProblem::RowTooLong {
                        row: self.place.row,
                        columns,
                    });
                }
                cells.resize(columns, String::new());
            }
            return Ok(Some(Row {
                number: self.place.row,
                cells,
            }));
        }
    }

    fn record(&mut self) -> Result<Record, FileProblem> {
        if self.at >= self.bytes.len() {
            return Ok(Record::End);
        }
        let start = self.at;
        let mut at = start;
        let mut line = self.place.line;
        let mut fields = Vec::with_capacity(self.columns.unwrap_or_default());
        loop {
            let mut field: Vec<u8> = Vec::new();
            if self.bytes.get(at) == Some(&QUOTE) {
                let opened = line + 1;
                at += 1;
                loop {
                    let run = self.bytes[at..]
                        .iter()
                        .position(|&byte| byte == QUOTE)
                        .map(|length| at + length);
                    let Some(end) = run else {
                        return if self.complete {
                            Err(FileProblem::Malformed { line: opened })
                        } else {
                            Ok(Record::Cut)
                        };
                    };
                    line += self.bytes[at..end]
                        .iter()
                        .filter(|&&byte| byte == b'\n')
                        .count() as u64;
                    field.extend_from_slice(&self.bytes[at..end]);
                    at = end + 1;
                    if self.bytes.get(at) != Some(&QUOTE) {
                        break;
                    }
                    field.push(QUOTE);
                    at += 1;
                }
                match self.bytes.get(at) {
                    Some(b'\n' | b'\r') | None => {}
                    Some(&byte) if byte == self.separator => {}
                    Some(_) => return Err(FileProblem::Malformed { line: opened }),
                }
            } else {
                let length = self.bytes[at..]
                    .iter()
                    .position(|&byte| byte == self.separator || byte == b'\n' || byte == b'\r')
                    .unwrap_or(self.bytes.len() - at);
                field.extend_from_slice(&self.bytes[at..at + length]);
                at += length;
            }
            let next = self.bytes.get(at).copied();
            // Without the byte after it, a last field or a CR may be cut short.
            if !self.complete
                && (next.is_none() || (next == Some(b'\r') && at + 1 == self.bytes.len()))
            {
                return Ok(Record::Cut);
            }
            // `Layout::read` checked the whole file, and separators are ASCII.
            fields.push(String::from_utf8(field).map_err(|_| FileProblem::NotUtf8)?);
            match next {
                Some(byte) if byte == self.separator => {
                    at += 1;
                    continue;
                }
                Some(b'\r') if self.bytes.get(at + 1) == Some(&b'\n') => at += 2,
                Some(_) => at += 1,
                None => {}
            }
            self.at = at;
            self.place.offset += (at - start) as u64;
            self.place.row += 1;
            self.place.line = line + 1;
            return Ok(Record::Fields(fields));
        }
    }
}

/// Text a spreadsheet keeps as written: a leading formula character gets the text
/// marker, as does a leading marker, so [`unprotect`] restores it.
pub fn protect(text: &str) -> String {
    match text.chars().next() {
        Some(first) if first == TEXT_MARKER || FORMULA_STARTS.contains(&first) => {
            format!("{TEXT_MARKER}{text}")
        }
        _ => text.to_owned(),
    }
}

/// Takes off the marker [`protect`] adds. A marker before other text is part of
/// the value.
pub fn unprotect(text: &str) -> &str {
    text.strip_prefix(TEXT_MARKER)
        .filter(|rest| {
            rest.chars()
                .next()
                .is_some_and(|first| first == TEXT_MARKER || FORMULA_STARTS.contains(&first))
        })
        .unwrap_or(text)
}

/// The bytes a file starts with, so spreadsheets read it as UTF-8.
pub fn file_start() -> Vec<u8> {
    BYTE_ORDER_MARK.to_vec()
}

/// Adds one line ending in CRLF, quoting the fields that need it.
pub fn write_row<S: AsRef<str>>(out: &mut Vec<u8>, separator: Separator, fields: &[S]) {
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            out.push(separator.byte());
        }
        let field = field.as_ref().as_bytes();
        let quoted = field.first() == Some(&b' ')
            || field.last() == Some(&b' ')
            || field
                .iter()
                .any(|&byte| byte == separator.byte() || matches!(byte, QUOTE | b'\n' | b'\r'));
        if !quoted {
            out.extend_from_slice(field);
            continue;
        }
        out.push(QUOTE);
        for &byte in field {
            if byte == QUOTE {
                out.push(QUOTE);
            }
            out.push(byte);
        }
        out.push(QUOTE);
    }
    out.extend_from_slice(b"\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    type File = (Layout, Vec<Row>);
    fn parse(bytes: &[u8]) -> Result<File, FileProblem> {
        let layout = Layout::read(bytes)?;
        let start = layout.format.start;
        let mut rows = layout
            .format
            .rows(&bytes[start.offset as usize..], start, true);
        let mut found = Vec::new();
        while let Some(row) = rows.next_row()? {
            found.push(row);
        }
        Ok((layout, found))
    }
    fn cells(file: &File) -> Vec<Vec<&str>> {
        file.1
            .iter()
            .map(|row| row.cells.iter().map(String::as_str).collect())
            .collect()
    }

    #[test]
    fn reads_utf8_with_and_without_a_byte_order_mark() {
        let plain = parse("nazwa,miasto\nŻółw,Łódź\n".as_bytes()).unwrap();
        let marked = parse("\u{feff}nazwa,miasto\nŻółw,Łódź\n".as_bytes()).unwrap();
        assert_eq!(plain.1, marked.1);
        assert_eq!(marked.0.header, ["nazwa", "miasto"]);
        assert_eq!(cells(&plain), [["Żółw", "Łódź"]]);
        assert_eq!(parse(b"name\n\xa3\xf3d\x9f\n"), Err(FileProblem::NotUtf8));
        assert_eq!(parse(b"a\0\n\0b\0"), Err(FileProblem::NotUtf8));
    }

    #[test]
    fn detects_the_separator_outside_quotes() {
        for (text, separator) in [
            ("a,b\n1,2", Separator::Comma),
            ("a;b\n1;2", Separator::Semicolon),
            ("a\tb\n1\t2", Separator::Tab),
            ("\"a;b;c\",d\n1,2", Separator::Comma),
            ("a,b;c\n", Separator::Comma),
            ("single\nvalue", Separator::Comma),
        ] {
            assert_eq!(
                parse(text.as_bytes()).unwrap().0.format.separator,
                separator,
                "{text:?}"
            );
        }
        let file = parse("cena;opis\n19,99;\"a; b\"\n".as_bytes()).unwrap();
        assert_eq!(cells(&file), [["19,99", "a; b"]]);
    }

    #[test]
    fn reads_quotes_and_numbers_rows_as_a_spreadsheet_does() {
        let file =
            parse(b"a,b\r\n\"Say \"\"hi\"\"\",\"one, two\"\r\n\n,\n\"x\r\ny\",3\r4,5").unwrap();
        assert_eq!(
            cells(&file),
            [["Say \"hi\"", "one, two"], ["x\r\ny", "3"], ["4", "5"]]
        );
        let numbers: Vec<_> = file.1.iter().map(|row| row.number).collect();
        assert_eq!(numbers, [2, 5, 6]);
    }

    #[test]
    fn pads_short_rows_and_refuses_long_ones() {
        assert_eq!(
            cells(&parse(b"a,b,c\n1\n1,2,3,,\n").unwrap()),
            [["1", "", ""], ["1", "2", "3"]]
        );
        assert_eq!(
            parse(b"a,b\n1,2,3\n"),
            Err(FileProblem::RowTooLong { row: 2, columns: 2 })
        );
    }

    #[test]
    fn reports_where_a_quoted_field_goes_wrong() {
        assert_eq!(
            parse(b"a,b\n1,\"open\n2,3\n"),
            Err(FileProblem::Malformed { line: 2 })
        );
        assert_eq!(
            parse(b"a,b\n1,2\n\"closed\"text,3\n"),
            Err(FileProblem::Malformed { line: 3 })
        );
        assert_eq!(
            parse(b"a\n\"x\ny\"\n\"b\"c\n"),
            Err(FileProblem::Malformed { line: 4 })
        );
        assert_eq!(parse(b""), Err(FileProblem::Empty));
        assert_eq!(parse(b"\n\n"), Err(FileProblem::Empty));
        let wide = vec!["c"; MAX_COLUMNS + 1].join(",");
        assert_eq!(parse(wide.as_bytes()), Err(FileProblem::TooManyColumns));
    }

    #[test]
    fn a_file_read_in_parts_reads_the_same_wherever_it_is_cut() {
        let text = "a;b\r\n\"1\r\n;\"\"\";2\r\n\r\nżółw;\"\"\r\n5;6".as_bytes();
        let whole = parse(text).unwrap();
        let layout = &whole.0.format;
        for cut in layout.start.offset as usize..=text.len() {
            let mut rows = layout.rows(
                &text[layout.start.offset as usize..cut],
                layout.start,
                false,
            );
            let mut found = Vec::new();
            while let Some(row) = rows.next_row().unwrap() {
                found.push(row);
            }
            let place = rows.place();
            let mut rest = layout.rows(&text[place.offset as usize..], place, true);
            while let Some(row) = rest.next_row().unwrap() {
                found.push(row);
            }
            assert_eq!(found, whole.1, "cut at {cut}");
        }
    }

    #[test]
    fn written_rows_read_back_unchanged() {
        for separator in [Separator::Comma, Separator::Semicolon, Separator::Tab] {
            let rows = [
                ["title", "note", "price"],
                ["Żółta łódź", "a, b; c\td", "19.99"],
                ["say \"hi\"", "line\nbreak", " padded "],
                ["", "\r\n", "last"],
            ];
            let mut out = file_start();
            for row in &rows {
                write_row(&mut out, separator, row);
            }
            let file = parse(&out).unwrap();
            assert_eq!(file.0.format.separator, separator);
            assert_eq!(cells(&file), rows[1..]);
        }
    }

    #[test]
    fn protected_text_reads_back_as_written() {
        for text in [
            "=SUM(A1)", "+48 600", "-5", "@home", "'", "'quoted", "''", "plain", "",
        ] {
            let protected = protect(text);
            assert!(!protected.starts_with(FORMULA_STARTS), "{protected:?}");
            assert_eq!(unprotect(&protected), text);
        }
        assert_eq!(unprotect("'quoted"), "'quoted");
    }
}
