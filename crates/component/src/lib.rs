//! Server operation component. All I/O is mediated by the host WIT imports.
wit_bindgen::generate!({ path: "wit", world: "outcome-extension" });
use attricat::host::outcomes::{Failure, Rejection, Retry};
pub(crate) use attricat_csv_core::{Failed, note_failure, progress};
use exports::attricat::host::deferrable_operations::{BatchOutcome, Guest, OperationRequest};
use exports::attricat::host::{command_handler, event_handler};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;

mod export;
mod file_export;
mod file_import;
mod import;

/// The most one output chunk holds, and all chunks of one batch together.
const OUTPUT_CHUNK_BYTES: usize = 64 * 1024;
const MAX_OUTPUT_CHUNKS: usize = 64;
const MAX_BATCH_OUTPUT_BYTES: usize = MAX_OUTPUT_CHUNKS * OUTPUT_CHUNK_BYTES;

struct Component;
export!(Component);
// Typed `api.call`s from the SDK: `storage()` and `connector_scope()`.
attricat_extension::host!(attricat::host::api);

/// Operation handlers declared in `manifest.json`.
const IMPORT: &str = "import";
const EXPORT: &str = "export";
/// What the Explorer's dialogs start.
const INSPECT_FILE: &str = "inspect-file";
const IMPORT_FILE: &str = "import-file";
const EXPORT_FILE: &str = "export-file";

/// Run errors keep only structured JSON, so messages travel as a JSON object.
fn diagnostic(message: &str) -> String {
    json!({ "error": message }).to_string()
}
/// Ends the run with a reason a person can act on. Never quarantines.
fn rejected(code: &str, message: &str) -> Failure {
    Failure::Rejected(Rejection {
        code: code.into(),
        message: diagnostic(message),
        record_id: None,
        connection: None,
    })
}
/// Runs the batch again with the same batch key, spending the failure budget.
fn retry(message: &str) -> Failure {
    Failure::Retry(Retry {
        message: diagnostic(message),
        after_ms: None,
    })
}
fn now_ms() -> u64 {
    let now = attricat::host::clock::now();
    now.seconds * 1000 + u64::from(now.nanoseconds) / 1_000_000
}
/// How the host refuses to append other bytes than a batch's first attempt did.
const CHANGED_OUTPUT: &str = "reused with different content";

/// What to do when a batch runs again after a crash and finds that its first
/// attempt had already appended something else.
#[derive(Clone, Copy, PartialEq)]
enum Changed {
    /// Append after it: lines may repeat, but none is lost.
    Add,
    /// End the run: the file would not be right.
    Reject,
}

/// Appends a batch's bytes to an output, at most [`MAX_BATCH_OUTPUT_BYTES`].
fn append_output(
    request: &OperationRequest,
    name: &str,
    bytes: &[u8],
    changed: Changed,
) -> Result<(), Failure> {
    let mut index = 0;
    for chunk in bytes.chunks(OUTPUT_CHUNK_BYTES) {
        loop {
            let key = match index {
                0 => request.batch_key.clone(),
                index => format!("{}/{index}", request.batch_key),
            };
            index += 1;
            match attricat::host::artifacts::append_output(name, "text/csv", &key, chunk) {
                Ok(()) => break,
                Err(error) if !error.contains(CHANGED_OUTPUT) => return Err(retry(&error)),
                Err(_) if changed == Changed::Add && index < MAX_OUTPUT_CHUNKS => {}
                Err(_) => {
                    return Err(rejected(
                        "output_changed",
                        "Records changed while the file was being written. Export them again.",
                    ));
                }
            }
        }
    }
    Ok(())
}
fn parse<T: DeserializeOwned>(raw: &str, what: &str) -> Result<T, Failure> {
    serde_json::from_str(raw).map_err(|_| rejected("invalid_response", what))
}
fn state<T: DeserializeOwned + Default>(request: &OperationRequest) -> Result<T, Failure> {
    if request.checkpoint.is_empty() {
        return Ok(T::default());
    }
    serde_json::from_str(&request.checkpoint)
        .map_err(|_| rejected("invalid_checkpoint", "invalid checkpoint"))
}
fn schema(
    blueprint: &str,
    version: u64,
    context: &str,
) -> Result<Vec<attricat_csv_core::SchemaAttribute>, Failure> {
    #[derive(Deserialize)]
    struct Schema {
        attributes: Vec<attricat_csv_core::SchemaAttribute>,
    }
    let raw = attricat::host::attricat::schema(blueprint, version, context)
        .map_err(|error| retry(&error))?;
    Ok(parse::<Schema>(&raw, "invalid host schema")?.attributes)
}
fn checkpoint<T: serde::Serialize>(state: &T) -> Result<String, Failure> {
    serde_json::to_string(state).map_err(|error| rejected("invalid_checkpoint", &error.to_string()))
}
/// Preflight of operations that take a profile. The host validates again at
/// every read and mutation, including on replay and after permission loss.
fn validate(request: &OperationRequest) -> Result<(), String> {
    let failed = |failure: Failure| match failure {
        Failure::Rejected(rejection) => rejection.message,
        Failure::Retry(retry) => retry.message,
        Failure::Fault(message) => message,
    };
    match request.operation_id.as_str() {
        IMPORT => import::validate(request).map_err(failed),
        EXPORT => export::validate(request).map_err(failed),
        IMPORT_FILE => file_import::validate(request).map_err(failed),
        EXPORT_FILE => file_export::validate(request).map_err(failed),
        INSPECT_FILE => Ok(()),
        _ => Err(diagnostic("unknown operation")),
    }
}

impl Guest for Component {
    fn prepare(request: OperationRequest) -> Result<String, String> {
        validate(&request)?;
        Ok("{}".into())
    }
    fn start(_request: OperationRequest) -> Result<String, String> {
        Ok("{}".into())
    }
    fn process_batch(request: OperationRequest) -> Result<BatchOutcome, Failure> {
        match request.operation_id.as_str() {
            IMPORT => import::profile_batch(&request),
            EXPORT => export::profile_batch(&request),
            INSPECT_FILE => file_import::inspect(&request),
            IMPORT_FILE => file_import::batch(&request),
            EXPORT_FILE => file_export::batch(&request),
            _ => Err(rejected("unknown_operation", "unknown operation")),
        }
    }
    fn checkpoint(_request: OperationRequest) -> Result<(), String> {
        Ok(())
    }
    fn finish(request: OperationRequest) -> Result<(), String> {
        match request.operation_id.as_str() {
            IMPORT => import::finish(&request),
            EXPORT => export::finish(&request),
            INSPECT_FILE => Ok(()),
            IMPORT_FILE => file_import::finish(&request),
            EXPORT_FILE => file_export::finish(&request),
            _ => Err(diagnostic("unknown operation")),
        }
        .map_err(|error| diagnostic(&error))
    }
    fn cancel(_request: OperationRequest) -> Result<(), String> {
        Ok(())
    }
}

// This release declares no event handlers or commands, so the host never calls these.
impl event_handler::Guest for Component {
    fn handle_event(
        _event: event_handler::Event,
        _delivery: event_handler::Delivery,
    ) -> Result<(), Failure> {
        Err(Failure::Fault("no event handlers declared".into()))
    }
}
impl command_handler::Guest for Component {
    fn handle_command(
        _request: command_handler::CommandRequest,
    ) -> Result<command_handler::CommandResponse, String> {
        Err(diagnostic("no commands declared"))
    }
}
