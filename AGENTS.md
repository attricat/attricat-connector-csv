# Agent instructions

## Host ABI

The extension targets `attricat:host@1.9.0` (`host_api` `^1.9`) with the
`outcome-extension` world. `crates/component/wit/attricat-extension.wit` is the
[attricat-extension-sdk](https://github.com/attricat/attricat-extension-sdk)
`wit/attricat-host-1.9.0.wit` verbatim (`just check-wit`). Never copy the core
repository's unreleased `wit-host/`, and never edit the vendored file by hand.

Typed host calls (storage, connector scope, catalog batches) come from the
SDK's `attricat-extension` crate, pinned to the same SDK release tag as the
`@attricat/*` packages in `package.json`. Move them together.

## Limits worth remembering

A call has 10 seconds and 1 billion fuel; going over quarantines the extension
for the whole workspace. A profile import (`import.rs`) re-reads the file up to
its position, under a read budget; a file import (`file_import.rs`) reads from
its saved offset, and reads the whole file only in its first batch and in
batches with repeated keys.

A replayed batch has to append the bytes its first attempt did. Where it can't,
because records changed or the batch stopped on time, `append_output` says what
happens: a report gets the lines again, an export ends and asks for another.

A run's progress is at most 64 KiB, and Attricat blanks every field of it whose
name contains `key`, `token`, `secret` and the like. Name such fields otherwise,
as `identifier` does.

Codes starting with `csv_` are this extension's, translated in `client/copy.ts`;
others are Attricat's, translated by `errors.describe`.

## Verification

Unit tests are necessary but don't prove host integration. Run `just pack`,
then `just e2e` against a running development server, and extend `e2e/verify.mjs`
when you change a contribution or operation. It installs and removes this
extension, and leaves its test blueprints behind.

`just host-e2e` runs core's packaged tests. They grant only `attricat.read`,
`attricat.write`, `artifacts.read` and `artifacts.write`, and expect a 17-row
import to take two batches, so they need updating in core with this release.
