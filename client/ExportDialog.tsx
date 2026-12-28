/* Exports what the Explorer's search finds, or the selected records: it starts at
 * once, downloads the file when it is ready and closes. */
import { useAttricat, useFormatLocale } from '@attricat/extension';
import { Button, Stack, Text } from '@attricat/ui-kit';
import { useEffect, useState } from 'preact/hooks';
import { fill, useCopy } from './copy';
import { hasEnded, operations, useRun, useStart } from './runs';

type ExportProgress = {
  completed: number;
  total: number;
  outcome: { succeeded: number; skipped: number };
};

/**
 * The separator spreadsheets in the viewer's region expect: a semicolon where the
 * comma is the decimal separator.
 */
export const separatorFor = (locale: string) => {
  const parts = new Intl.NumberFormat(locale).formatToParts(1.1);
  return parts.find((part) => part.type === 'decimal')?.value === ',' ? 'semicolon' : 'comma';
};

export const ExportDialog = () => {
  const attricat = useAttricat();
  const copy = useCopy();
  const text = copy.export;
  const locale = useFormatLocale();
  const numbers = new Intl.NumberFormat(locale);
  const start = useStart();
  const [runId, setRunId] = useState<string>();
  const [failed, setFailed] = useState(false);
  const { run, lost = false } = useRun<ExportProgress>(runId);

  const begin = () => {
    setFailed(false);
    setRunId(undefined);
    start({
      operation_id: operations.export,
      input: { separator: separatorFor(locale) },
      search: true,
      announce: false,
    }).then(setRunId, () => setFailed(true));
  };
  useEffect(begin, []);

  const file = run?.status === 'completed' ? run.artifacts.find((item) => item.completed_at) : undefined;
  const skipped = run?.progress.outcome?.skipped ?? 0;
  const download = async (close: boolean) => {
    if (!run || !file) return;
    setFailed(false);
    try {
      await attricat.operations.download({ run_id: run.id, artifact_id: file.id });
      if (close) await attricat.dialog.close();
    } catch {
      setFailed(true);
    }
  };
  useEffect(() => {
    // Records left out are worth reading about first.
    if (file) void download(skipped === 0);
  }, [file?.id]);

  const stopped = failed || lost || (hasEnded(run) && !file);
  const { completed = 0, total = 0 } = run?.progress ?? {};
  return (
    <Stack gap="md">
      {!stopped && !file && (
        <>
          <Text>
            {total > 0
              ? fill(text.records, {
                  done: numbers.format(completed),
                  total: numbers.format(total),
                })
              : text.preparing}
          </Text>
          <Stack direction="horizontal">
            <Button
              disabled={!run}
              onPress={() => {
                if (run) attricat.operations.cancel({ run_id: run.id }).catch(() => undefined);
              }}
            >
              {copy.progress.stop}
            </Button>
          </Stack>
        </>
      )}
      {file && (
        <Text>
          {fill(text.ready, { count: numbers.format(run?.progress.outcome?.succeeded ?? 0) })}
        </Text>
      )}
      {file && skipped > 0 && (
        <Text tone="warning">{fill(text.skipped, { count: numbers.format(skipped) })}</Text>
      )}
      {stopped && (
        <Text tone={run?.status === 'cancelled' ? 'warning' : 'error'}>
          {run?.status === 'cancelled'
            ? copy.runCancelled
            : run?.status === 'failed'
              ? run.failure_message || copy.runFailed
              : copy.tryAgain}
        </Text>
      )}
      {(stopped || file) && (
        <Stack direction="horizontal" gap="sm">
          {file ? (
            <Button variant="primary" icon="download" onPress={() => download(false)}>
              {text.download}
            </Button>
          ) : (
            <Button variant="primary" onPress={begin}>
              {text.retry}
            </Button>
          )}
        </Stack>
      )}
    </Stack>
  );
};
