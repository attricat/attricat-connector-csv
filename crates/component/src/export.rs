//! Profile-driven exports, for blueprint connector jobs.
use crate::attricat::host::outcomes::Failure;
use crate::attricat::host::{artifacts, attricat};
use crate::exports::attricat::host::deferrable_operations::{BatchOutcome, OperationRequest};
use crate::{checkpoint, connector_scope, parse, progress, rejected, retry, schema, state};
use attricat_csv_core::{ExportProfile, check_schema, encode_rows, export_row};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

/// The output a person downloads.
const OUTPUT: &str = "export.csv";
const MAX_CHUNK_BYTES: usize = 65536;
/// The most rows `attricat.page` and `page-v2` return.
const PAGE_ROWS: u32 = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportInput {
    profile: ExportProfile,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct State {
    rows: u64,
    cursor: String,
    header: bool,
}

fn append(request: &OperationRequest, bytes: &[u8]) -> Result<(), Failure> {
    if bytes.is_empty() {
        return Ok(());
    }
    artifacts::append_output(OUTPUT, "text/csv", &request.batch_key, bytes)
        .map_err(|error| retry(&error))
}

fn input(request: &OperationRequest) -> Result<ExportInput, Failure> {
    let input: ExportInput = serde_json::from_str(&request.input)
        .map_err(|error| rejected("invalid_input", &format!("invalid export input: {error}")))?;
    input
        .profile
        .validate()
        .map_err(|error| rejected("invalid_input", &error.to_string()))?;
    Ok(input)
}

pub fn validate(request: &OperationRequest) -> Result<(), Failure> {
    let input = input(request)?;
    let profile = &input.profile;
    let attributes = schema(
        &profile.blueprint_id,
        profile.blueprint_version,
        &profile.context_id,
    )?;
    check_schema(&profile.columns, &attributes)
        .map_err(|error| rejected("invalid_input", &error.to_string()))
}

#[derive(Deserialize)]
struct Page<R> {
    rows: Vec<R>,
    next_cursor: Option<String>,
}
#[derive(Deserialize)]
struct RowV2 {
    #[serde(default)]
    values: HashMap<String, Value>,
}

/// One page of values. A connector run's `page-v2` resolves values through the
/// context's fallback chain and is limited to the run's channel; a run outside
/// a job has only `page`, with the values set in the context itself.
fn read_page(
    profile: &ExportProfile,
    scoped: bool,
    cursor: &str,
    limit: u32,
) -> Result<Page<HashMap<String, Value>>, Failure> {
    if scoped {
        let request = json!({ "cursor": cursor, "limit": limit }).to_string();
        let raw = attricat::page_v2(&request).map_err(|error| retry(&error))?;
        let page: Page<RowV2> = parse(&raw, "invalid host page")?;
        return Ok(Page {
            rows: page.rows.into_iter().map(|row| row.values).collect(),
            next_cursor: page.next_cursor,
        });
    }
    let raw = attricat::page(
        &profile.blueprint_id,
        profile.blueprint_version,
        &profile.context_id,
        cursor,
        limit,
    )
    .map_err(|error| retry(&error))?;
    parse(&raw, "invalid host page")
}

pub fn profile_batch(request: &OperationRequest) -> Result<BatchOutcome, Failure> {
    let input = input(request)?;
    let profile = &input.profile;
    let mut s: State = state(request)?;
    let scoped = connector_scope().map_err(|error| retry(&error))?.is_some();
    let header: Vec<&str> = profile.columns.iter().map(|c| c.header.as_str()).collect();
    let mut limit = PAGE_ROWS;
    let (page, bytes) = loop {
        let page = read_page(profile, scoped, &s.cursor, limit)?;
        if page.rows.len() > limit as usize {
            return Err(rejected("invalid_response", "host page exceeds limit"));
        }
        let rows: Vec<Vec<String>> = page.rows.iter().map(|r| export_row(profile, r)).collect();
        let bytes = encode_rows(
            (!s.header).then_some(&header[..]),
            profile.bom && !s.header,
            &rows,
        )
        .map_err(|error| rejected("invalid_csv", &error.to_string()))?;
        if bytes.len() <= MAX_CHUNK_BYTES {
            break (page, bytes);
        }
        if limit == 1 {
            return Err(rejected("row_too_large", "one CSV row exceeds 64 KiB"));
        }
        limit /= 2;
    };
    append(request, &bytes)?;
    s.header = true;
    s.rows += page.rows.len() as u64;
    s.cursor = page.next_cursor.unwrap_or_default();
    Ok(BatchOutcome {
        checkpoint: checkpoint(&s)?,
        progress: progress(s.rows, s.rows, 0, None, &[]),
        done: s.cursor.is_empty(),
        resume_after_ms: None,
    })
}

pub fn finish(request: &OperationRequest) -> Result<(), String> {
    let s: State = serde_json::from_str(&request.checkpoint).unwrap_or_default();
    if s.header {
        artifacts::finalize_output(OUTPUT)?;
    }
    Ok(())
}
