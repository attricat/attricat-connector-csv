//! Imports a file a person chose in the Explorer: `inspect-file` reads its columns
//! for the mapping screen, and `import-file` checks or writes its rows.
use crate::attricat::host::outcomes::Failure;
use crate::attricat::host::{artifacts, blueprint_records};
use crate::exports::attricat::host::deferrable_operations::{BatchOutcome, OperationRequest};
use crate::{
    Changed, Failed, MAX_BATCH_OUTPUT_BYTES, append_output, checkpoint, note_failure, now_ms,
    parse, rejected, retry, state,
};
use attricat_csv_core::issues::{Issue, Kept};
use attricat_csv_core::plan::{FirstRows, Plan, Repeats, Targets, WriteRow};
use attricat_csv_core::shape::{Mapping, Shape, check, suggest};
use attricat_csv_core::text::{
    FileProblem, Format, Layout, MAX_FILE_BYTES, MAX_ROWS, Place, Row, Separator, write_row,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

/// The output that lists every problem found.
const REPORT: &str = "problems.csv";
/// The most a batch reports, with chunks to spare for running again.
const MAX_REPORT_BYTES: usize = MAX_BATCH_OUTPUT_BYTES / 4;
/// The most one `read-range` answers.
const RANGE_BYTES: u64 = 4 * 1024 * 1024;
/// How much of the file a batch reads at once.
const WINDOW_BYTES: u64 = 1024 * 1024;
/// Rows per batch: the first batch's, and the bounds later ones adapt within.
const FIRST_ROWS: usize = 200;
const MIN_ROWS: usize = 50;
const MAX_BATCH_ROWS: usize = 2_000;
/// Limits of one `blueprint-records.write`, with room for its envelope.
const WRITE_ROWS: usize = 50;
const WRITE_VALUES: usize = 1_000;
const WRITE_BYTES: usize = 900 * 1024;
/// Limits of one `blueprint-records.resolve`, whose request is at most 64 KiB.
const LOOKUP_TEXTS: usize = 500;
const LOOKUP_BYTES: usize = 48 * 1024;
/// A call has 10 seconds. A batch starts no write after this, and aims for less.
const WRITE_BUDGET_MS: u64 = 6_000;
const SLOW_BATCH_MS: u64 = 4_000;
const FAST_BATCH_MS: u64 = 2_000;
/// What the mapping screen gets, within the 64 KiB a run's progress may hold.
const SAMPLE_ROWS: usize = 5;
const PROGRESS_BYTES: usize = 60 * 1024;
const HEADER_CHARS: usize = 100;
const SAMPLE_CHARS: [usize; 3] = [80, 25, 0];
/// Failures the run's own page names; the dialog and the report have the rest.
const NAMED_FAILURES: usize = 10;
/// How the host refuses to read too many labels.
const TOO_MANY_TARGETS: &str = "match them by key";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    mapping: Mapping,
    #[serde(default)]
    dry_run: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct State {
    /// Set once the whole file has been read through.
    format: Option<Format>,
    /// The data rows of the file, and those that repeat an earlier one's key.
    total: u64,
    repeats: Repeats,
    /// Where the next batch starts, and the data rows before it.
    place: Place,
    done: u64,
    batch_rows: usize,
    created: u64,
    updated: u64,
    failed: u64,
    reported: bool,
    issues: Kept,
    /// Why the file can't be imported at all.
    problem: Option<Issue>,
}

impl State {
    fn progress(&self, dry_run: bool) -> String {
        let mut failures: Vec<Failed> = Vec::new();
        for issue in self
            .problem
            .iter()
            .chain(self.issues.all())
            .take(NAMED_FAILURES)
        {
            let message = match issue.row {
                0 => issue.message.clone(),
                row => format!("Row {row}: {}", issue.message),
            };
            note_failure(&mut failures, None, &message);
        }
        let failed = self.failed + u64::from(self.problem.is_some());
        let mut progress: Value = serde_json::from_str(&attricat_csv_core::progress(
            self.done,
            self.created + self.updated,
            failed,
            (self.total > 0).then_some(self.total),
            &failures,
        ))
        .unwrap_or_default();
        progress["import"] = json!({
            "dry_run": dry_run,
            "total": self.total,
            "done": self.done,
            "created": self.created,
            "updated": self.updated,
            "failed": self.failed,
            "issues": self.issues.all(),
            "problem": self.problem,
        });
        progress.to_string()
    }
    fn outcome(&self, dry_run: bool, done: bool) -> Result<BatchOutcome, Failure> {
        Ok(BatchOutcome {
            checkpoint: checkpoint(self)?,
            progress: self.progress(dry_run),
            done,
            resume_after_ms: None,
        })
    }
}

/// Reasons to stop: the person can act on an issue; the host retries a failure.
enum Stop {
    Issue(Issue),
    Failure(Failure),
}
impl From<Failure> for Stop {
    fn from(failure: Failure) -> Self {
        Self::Failure(failure)
    }
}
impl From<FileProblem> for Stop {
    fn from(problem: FileProblem) -> Self {
        Self::Issue(problem.into())
    }
}

struct Source {
    handle: artifacts::InputArtifact,
    length: u64,
}
impl Source {
    fn open() -> Result<Self, Stop> {
        let handle = artifacts::open_input("source").map_err(|error| retry(&error))?;
        let length = artifacts::describe_input(&handle)
            .map_err(|error| retry(&error))?
            .content_length;
        if length > MAX_FILE_BYTES {
            return Err(FileProblem::TooLarge.into());
        }
        Ok(Self { handle, length })
    }
    /// Adds up to `most` bytes from `offset` to `bytes`.
    fn read(&self, bytes: &mut Vec<u8>, mut offset: u64, most: u64) -> Result<(), Failure> {
        let end = (offset + most).min(self.length);
        while offset < end {
            let size = (end - offset).min(RANGE_BYTES) as u32;
            let part =
                artifacts::read_range(&self.handle, offset, size).map_err(|error| retry(&error))?;
            if part.is_empty() {
                return Err(retry("the file ended early"));
            }
            offset += part.len() as u64;
            bytes.extend_from_slice(&part);
        }
        Ok(())
    }
    fn whole(&self) -> Result<Vec<u8>, Failure> {
        let mut bytes = Vec::with_capacity(self.length as usize);
        self.read(&mut bytes, 0, self.length)?;
        Ok(bytes)
    }
}

fn describe() -> Result<Shape, Failure> {
    let raw = blueprint_records::describe().map_err(|error| retry(&error))?;
    parse(&raw, "invalid host description")
}

fn input(request: &OperationRequest) -> Result<Input, Failure> {
    serde_json::from_str(&request.input)
        .map_err(|error| rejected("invalid_input", &format!("invalid import input: {error}")))
}
pub fn validate(request: &OperationRequest) -> Result<(), Failure> {
    input(request).map(|_| ())
}

/// Reads the columns of a file and suggests what each one fills.
pub fn inspect(_request: &OperationRequest) -> Result<BatchOutcome, Failure> {
    let progress = match inspected() {
        Ok(progress) => progress,
        Err(Stop::Failure(failure)) => return Err(failure),
        Err(Stop::Issue(issue)) => json!({ "problem": issue }),
    };
    Ok(BatchOutcome {
        checkpoint: "{}".into(),
        progress: json!({ "completed": 1, "total": 1, "inspection": progress }).to_string(),
        done: true,
        resume_after_ms: None,
    })
}

fn inspected() -> Result<Value, Stop> {
    let bytes = Source::open()?.whole()?;
    let layout = Layout::read(&bytes)?;
    let start = layout.format.start;
    let mut rows = layout
        .format
        .rows(&bytes[start.offset as usize..], start, true);
    let mut total = 0u64;
    let mut samples: Vec<Vec<String>> = vec![Vec::new(); layout.header.len()];
    while let Some(row) = rows.next_row()? {
        total += 1;
        if total > MAX_ROWS {
            return Err(FileProblem::TooManyRows.into());
        }
        if total <= SAMPLE_ROWS as u64 {
            for (sample, cell) in samples.iter_mut().zip(row.cells) {
                if !cell.trim().is_empty() {
                    // Several links in one cell are lines.
                    sample.push(cell.trim().replace('\n', ", "));
                }
            }
        }
    }
    let shape = describe()?;
    let suggested = suggest(&layout.header, &shape);
    let shortened = |text: &str, chars: usize| text.chars().take(chars).collect::<String>();
    let mut described = json!({
        "separator": layout.format.separator,
        "rows": total,
        "attributes": shape.attributes.iter().map(|attribute| json!({
            "code": attribute.code,
            "contextual": attribute.contextual,
            "matches": attribute.matches,
        })).collect::<Vec<_>>(),
        "contexts": shape.contexts,
        // Not `unique_keys`: Attricat blanks fields of progress named like secrets.
        "identifiers": shape.unique_keys,
        "suggested": suggested.columns,
    });
    // Samples give way first when a wide file would not fit.
    for chars in SAMPLE_CHARS {
        described["columns"] = layout
            .header
            .iter()
            .zip(&samples)
            .map(|(header, samples)| {
                json!({
                    "header": shortened(header, HEADER_CHARS),
                    "samples": shortened(&samples.join(", "), chars),
                })
            })
            .collect();
        if described.to_string().len() <= PROGRESS_BYTES {
            break;
        }
    }
    Ok(described)
}

/// Checks or writes the next rows. A reason the whole file can't be imported ends
/// the run as completed, since a failed run can't show a person why.
pub fn batch(request: &OperationRequest) -> Result<BatchOutcome, Failure> {
    let input = input(request)?;
    let mut s: State = state(request)?;
    match next_rows(request, &input, &mut s) {
        Ok(done) => s.outcome(input.dry_run, done),
        Err(Stop::Failure(failure)) => Err(failure),
        Err(Stop::Issue(issue)) => {
            s.problem = Some(issue);
            s.outcome(input.dry_run, true)
        }
    }
}

fn next_rows(request: &OperationRequest, input: &Input, s: &mut State) -> Result<bool, Stop> {
    let started = now_ms();
    let shape = describe()?;
    let source = Source::open()?;
    let Some(format) = s.format else {
        read_through(&source, input, &shape, s)?;
        return Ok(s.total == 0);
    };
    let plan = Plan::new(&input.mapping, &shape);
    let (rows, places) = window(&source, format, s)?;
    let earlier = earlier_rows(&source, format, &plan, s, &rows)?;
    let found = resolve(&plan, &rows)?;

    let mut problems: Vec<Issue> = Vec::new();
    let mut pending: Vec<WriteRow> = Vec::new();
    let (mut values, mut bytes) = (0, 0);
    // The rows whose outcome is known, which is where the next batch starts.
    let mut settled = 0;
    let write = |pending: &mut Vec<WriteRow>, s: &mut State, problems: &mut Vec<Issue>| {
        write_rows(request, input, &plan, std::mem::take(pending), s, problems)
    };
    let mut out_of_time = false;
    for (index, row) in rows.iter().enumerate() {
        let planned = match (earlier.get(&row.number), plan.row(row, &found)) {
            (None, planned) => planned,
            (Some(&(first, key)), planned) => {
                let mut issues = vec![plan.repeated(row.number, first, key)];
                issues.extend(planned.err().into_iter().flatten());
                Err(issues)
            }
        };
        let planned = planned.and_then(|planned| {
            let size = (planned.size(), json!(planned).to_string().len());
            if size.0 > WRITE_VALUES || size.1 > WRITE_BYTES {
                return Err(vec![Issue::new(
                    row.number,
                    None,
                    "csv_row_too_large",
                    "The row is too large to write.".into(),
                    Value::Null,
                )]);
            }
            Ok((planned, size))
        });
        match planned {
            Err(issues) => {
                s.failed += 1;
                problems.extend(issues);
            }
            Ok((planned, size)) => {
                if pending.len() == WRITE_ROWS
                    || values + size.0 > WRITE_VALUES
                    || bytes + size.1 > WRITE_BYTES
                {
                    write(&mut pending, s, &mut problems)?;
                    (values, bytes) = (0, 0);
                    if now_ms() - started > WRITE_BUDGET_MS {
                        settled = index;
                        out_of_time = true;
                        break;
                    }
                }
                values += size.0;
                bytes += size.1;
                pending.push(planned);
            }
        }
    }
    if !out_of_time {
        write(&mut pending, s, &mut problems)?;
        settled = rows.len();
    }
    s.done += settled as u64;
    if let Some(place) = settled.checked_sub(1).and_then(|last| places.get(last)) {
        s.place = *place;
    }
    report(request, &plan, s, problems)?;
    s.batch_rows = match now_ms() - started {
        elapsed if elapsed > SLOW_BATCH_MS => s.batch_rows / 2,
        elapsed if elapsed < FAST_BATCH_MS => s.batch_rows * 2,
        _ => s.batch_rows,
    }
    .clamp(MIN_ROWS, MAX_BATCH_ROWS);
    Ok(s.done >= s.total || rows.is_empty())
}

/// Reads the whole file once, so nothing is written from one that breaks off
/// halfway, and notes the rows that repeat a unique key value.
fn read_through(source: &Source, input: &Input, shape: &Shape, s: &mut State) -> Result<(), Stop> {
    let bytes = source.whole()?;
    let layout = Layout::read(&bytes)?;
    let format = layout.format;
    check(&input.mapping, format.columns, shape).map_err(|reason| {
        Stop::Issue(Issue::file(
            "csv_mapping_outdated",
            format!("The columns can't be imported as mapped: {reason}."),
            Value::Null,
        ))
    })?;
    let plan = Plan::new(&input.mapping, shape);
    let start = format.start;
    let mut rows = format.rows(&bytes[start.offset as usize..], start, true);
    let mut first = FirstRows::default();
    let mut repeats = Vec::new();
    while let Some(row) = rows.next_row()? {
        if s.total == MAX_ROWS {
            return Err(FileProblem::TooManyRows.into());
        }
        if plan.repeats(&row, &mut first).is_some() {
            repeats.push(s.total);
        }
        s.total += 1;
    }
    s.format = Some(format);
    s.repeats = Repeats::new(&repeats);
    s.place = start;
    s.batch_rows = FIRST_ROWS;
    Ok(())
}

/// The batch's rows, each with the place after it.
fn window(source: &Source, format: Format, s: &State) -> Result<(Vec<Row>, Vec<Place>), Stop> {
    let mut bytes = Vec::new();
    loop {
        let read = s.place.offset + bytes.len() as u64;
        source.read(&mut bytes, read, WINDOW_BYTES)?;
        let complete = s.place.offset + bytes.len() as u64 >= source.length;
        let mut reader = format.rows(&bytes, s.place, complete);
        let (mut rows, mut places) = (Vec::new(), Vec::new());
        while rows.len() < s.batch_rows
            && let Some(row) = reader.next_row()?
        {
            rows.push(row);
            places.push(reader.place());
        }
        // A row longer than the window needs more of the file.
        if complete || !rows.is_empty() {
            return Ok((rows, places));
        }
    }
}

/// For the batch's rows that repeat a unique key value, the row that had it first
/// and the key.
fn earlier_rows(
    source: &Source,
    format: Format,
    plan: &Plan,
    s: &State,
    rows: &[Row],
) -> Result<HashMap<u64, (u64, usize)>, Stop> {
    let mut found = HashMap::new();
    let repeating = (0..rows.len() as u64).any(|index| s.repeats.contains(s.done + index));
    let (true, Some(window_start), Some(last)) = (repeating, rows.first(), rows.last()) else {
        return Ok(found);
    };
    let bytes = source.whole()?;
    let start = format.start;
    let mut reader = format.rows(&bytes[start.offset as usize..], start, true);
    let mut first = FirstRows::default();
    while let Some(row) = reader.next_row()? {
        if row.number > last.number {
            break;
        }
        if let Some(repeated) = plan.repeats(&row, &mut first)
            && row.number >= window_start.number
        {
            found.insert(row.number, repeated);
        }
    }
    Ok(found)
}

/// The records the rows' relationship cells name.
fn resolve(plan: &Plan, rows: &[Row]) -> Result<Targets, Stop> {
    #[derive(Deserialize)]
    struct Answer {
        matches: Vec<Match>,
    }
    #[derive(Deserialize)]
    struct Match {
        text: String,
        record_ids: Vec<String>,
    }
    let mut found = Targets::new();
    for (code, matching, texts) in plan.link_texts(rows) {
        // A name this long names nothing, and would not fit a request.
        let mut texts = texts
            .into_iter()
            .filter(|text| text.len() < LOOKUP_BYTES / 4)
            .peekable();
        while texts.peek().is_some() {
            let (mut asked, mut bytes) = (Vec::new(), 0);
            while asked.len() < LOOKUP_TEXTS
                && let Some(text) =
                    texts.next_if(|text| bytes + json!(text).to_string().len() < LOOKUP_BYTES)
            {
                bytes += json!(text).to_string().len() + 1;
                asked.push(text);
            }
            if asked.is_empty() {
                // Escaping made even one text too long.
                texts.next();
                continue;
            }
            let request = json!({ "attribute_code": code, "match": matching, "texts": asked });
            let raw = blueprint_records::resolve(&request.to_string()).map_err(|error| {
                if error.contains(TOO_MANY_TARGETS) {
                    Stop::Issue(Issue::file(
                        "csv_target_lookup_too_large",
                        format!(
                            "{code} links to too many records to find by label. Match them by key."
                        ),
                        json!({ "attribute": code }),
                    ))
                } else {
                    Stop::Failure(retry(&error))
                }
            })?;
            let answer: Answer = parse(&raw, "invalid host lookup")?;
            for item in answer.matches {
                found.insert((code.into(), matching.into(), item.text), item.record_ids);
            }
        }
    }
    Ok(found)
}

fn write_rows(
    request: &OperationRequest,
    input: &Input,
    plan: &Plan,
    rows: Vec<WriteRow>,
    s: &mut State,
    problems: &mut Vec<Issue>,
) -> Result<(), Failure> {
    #[derive(Deserialize)]
    struct Outcome {
        key: String,
        effect: Option<String>,
        error: Option<Refusal>,
    }
    #[derive(Deserialize)]
    struct Refusal {
        code: String,
        message: String,
        #[serde(default)]
        details: Value,
    }
    if rows.is_empty() {
        return Ok(());
    }
    let body = json!({
        "batch_key": request.batch_key,
        "dry_run": input.dry_run,
        "update_key": input.mapping.update_key,
        "rows": rows,
    });
    let raw = blueprint_records::write(&body.to_string()).map_err(|error| retry(&error))?;
    let outcomes: Vec<Outcome> = parse(&raw, "invalid host write outcome")?;
    for outcome in outcomes {
        match (outcome.error, outcome.effect.as_deref()) {
            (Some(refusal), _) => {
                s.failed += 1;
                problems.push(plan.refused(
                    outcome.key.parse().unwrap_or_default(),
                    &refusal.code,
                    &refusal.message,
                    &refusal.details,
                ));
            }
            (None, Some("update")) => s.updated += 1,
            (None, _) => s.created += 1,
        }
    }
    Ok(())
}

/// Adds the batch's problems to the report, and the first ones to what the dialog
/// shows.
fn report(
    request: &OperationRequest,
    plan: &Plan,
    s: &mut State,
    mut problems: Vec<Issue>,
) -> Result<(), Failure> {
    if problems.is_empty() {
        return Ok(());
    }
    problems.sort_by_key(|issue| (issue.row, issue.column));
    s.issues.extend(&problems);
    let mut bytes = Vec::new();
    if !s.reported {
        bytes = attricat_csv_core::text::file_start();
        write_row(
            &mut bytes,
            Separator::Comma,
            &["row", "attribute", "problem"],
        );
    }
    for issue in &problems {
        let attribute = issue.column.and_then(|column| plan.attribute_of(column));
        let mut line = Vec::new();
        let cells = [
            issue.row.to_string(),
            attribute.unwrap_or_default().to_owned(),
            attricat_csv_core::text::protect(&issue.message),
        ];
        write_row(&mut line, Separator::Comma, &cells);
        if bytes.len() + line.len() > MAX_REPORT_BYTES {
            break;
        }
        bytes.extend(line);
    }
    append_output(request, REPORT, &bytes, Changed::Add)?;
    s.reported = true;
    Ok(())
}

pub fn finish(request: &OperationRequest) -> Result<(), String> {
    let s: State = serde_json::from_str(&request.checkpoint).unwrap_or_default();
    if s.reported {
        artifacts::finalize_output(REPORT)?;
    }
    Ok(())
}
