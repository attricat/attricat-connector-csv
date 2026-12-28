/* Imports a CSV file: choose it, map its columns, check its rows, write them. */
import { useAttricat, useOutletContext, type ActionContext, type FilePick } from '@attricat/extension';
import { Button, Stack, Text } from '@attricat/ui-kit';
import { useEffect, useState } from 'preact/hooks';
import { ColumnMapping } from './ColumnMapping';
import { fill, useCopy } from './copy';
import { ImportRun, useIssueTexts, type ImportProgress, type Issue } from './ImportProgress';
import { draftOf, mappingOf, type Draft, type Inspection } from './mapping';
import { hasEnded, operations, useRun, useStart } from './runs';

/** What the server component accepts, checked before anything is read. */
const MAX_FILE_MEGABYTES = 10;
const BYTES_PER_MEGABYTE = 1024 * 1024;

type InspectProgress = { inspection: Inspection | { problem: Issue } };
type Step =
  | { name: 'choose'; problem?: Issue }
  | { name: 'inspect'; runId: string }
  | { name: 'map' }
  | { name: 'run'; runId: string; dryRun: boolean };

export const ImportDialog = () => {
  const { blueprint_id } = useOutletContext<ActionContext>();
  const attricat = useAttricat();
  const copy = useCopy();
  const start = useStart();
  const [step, setStep] = useState<Step>({ name: 'choose' });
  const [file, setFile] = useState<FilePick>();
  const [inspection, setInspection] = useState<Inspection>();
  const [draft, setDraft] = useState<Draft>();
  const [names, setNames] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const { run, lost = false } = useRun<InspectProgress & ImportProgress>(
    'runId' in step ? step.runId : undefined,
  );

  useEffect(() => {
    attricat.blueprints
      .get({ id: blueprint_id })
      .then(({ attributes }) =>
        setNames(Object.fromEntries(attributes.map(({ code, name }) => [code, name]))),
      )
      // Codes stand in for the names.
      .catch(() => undefined);
  }, [blueprint_id]);

  useEffect(() => {
    if (step.name !== 'inspect' || !(lost || hasEnded(run))) return;
    const answer = run?.progress.inspection;
    if (run?.status !== 'completed' || !answer) {
      setFailed(true);
      setStep({ name: 'choose' });
    } else if ('problem' in answer) {
      setStep({ name: 'choose', problem: answer.problem });
    } else {
      setInspection(answer);
      setDraft(draftOf(answer));
      setStep({ name: 'map' });
    }
  }, [step, run, lost]);

  /** Runs a step the person started, one at a time. */
  const attempt = async (action: () => Promise<void>) => {
    setBusy(true);
    setFailed(false);
    try {
      await action();
    } catch {
      setFailed(true);
    } finally {
      setBusy(false);
    }
  };

  const choose = () =>
    attempt(async () => {
      const picked = await attricat.files.pick();
      if (!picked) return;
      if (picked.byte_size > MAX_FILE_MEGABYTES * BYTES_PER_MEGABYTE) {
        const details = { megabytes: MAX_FILE_MEGABYTES };
        setStep({ name: 'choose', problem: { row: 0, code: 'csv_too_large', message: '', details } });
        return;
      }
      setFile(picked);
      const runId = await start({
        operation_id: operations.inspect,
        input: {},
        input_file_id: picked.id,
        announce: false,
      });
      setStep({ name: 'inspect', runId });
    });

  const runImport = (dryRun: boolean) =>
    attempt(async () => {
      if (!file || !draft) return;
      const runId = await start({
        operation_id: operations.import,
        input: { mapping: mappingOf(draft), dry_run: dryRun },
        input_file_id: file.id,
        // Attricat follows the import too, in case the dialog is closed.
        ...(dryRun && { announce: false }),
      });
      setStep({ name: 'run', runId, dryRun });
    });

  const restart = () => {
    setFailed(false);
    setStep({ name: 'choose' });
  };

  const problem = step.name === 'choose' ? step.problem : undefined;
  const [problemText] = useIssueTexts(problem ? [problem] : []);

  return (
    <Stack gap="md">
      {step.name === 'choose' && (
        <>
          <Text>{fill(copy.upload.description, { size: MAX_FILE_MEGABYTES })}</Text>
          <Text tone="muted">{copy.upload.checked}</Text>
          {problemText && <Text tone="error">{problemText}</Text>}
          <Stack direction="horizontal">
            <Button variant="primary" icon="file" loading={busy} onPress={choose}>
              {copy.upload.choose}
            </Button>
          </Stack>
        </>
      )}
      {step.name === 'inspect' && (
        <Text>{fill(copy.upload.reading, { file: file?.name ?? '' })}</Text>
      )}
      {step.name === 'map' && inspection && draft && (
        <ColumnMapping
          file={file?.name ?? ''}
          inspection={inspection}
          names={names}
          draft={draft}
          busy={busy}
          onChange={setDraft}
          onCheck={() => runImport(true)}
          onRestart={restart}
        />
      )}
      {step.name === 'run' && (
        <ImportRun
          key={step.runId}
          dryRun={step.dryRun}
          headers={inspection?.columns.map(({ header }) => header) ?? []}
          run={run}
          lost={lost}
          starting={busy}
          onImport={() => runImport(false)}
          onBack={() => setStep({ name: 'map' })}
          onRestart={restart}
        />
      )}
      {failed && <Text tone="error">{copy.tryAgain}</Text>}
    </Stack>
  );
};
