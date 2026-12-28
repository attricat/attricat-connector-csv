/* A check or an import under way, and what it found. */
import { useAttricat, useFormatLocale } from '@attricat/extension';
import { Button, Heading, Stack, Table, Text } from '@attricat/ui-kit';
import { useEffect, useState } from 'preact/hooks';
import { fill, useCopy } from './copy';
import { hasEnded, type Run } from './runs';

export type Issue = {
  /** The spreadsheet row; 0 when the whole file is the problem. */
  row: number;
  column?: number;
  code: string;
  message: string;
  details?: Record<string, unknown>;
};
export type ImportProgress = {
  import: {
    dry_run: boolean;
    total: number;
    done: number;
    created: number;
    updated: number;
    failed: number;
    issues: Issue[];
    problem: Issue | null;
  };
};

/** The report `import-file` writes. */
const REPORT = 'problems.csv';

/** Issues as text in the viewer's language: this extension's own, or Attricat's. */
export const useIssueTexts = (issues: Issue[]) => {
  const attricat = useAttricat();
  const copy = useCopy();
  const [described, setDescribed] = useState<Record<string, string>>({});
  const own = (issue: Issue) => {
    const text = copy.issues[issue.code];
    if (!text) return undefined;
    const details = issue.details ?? {};
    const expected = copy.types[String(details.expected)] ?? details.expected;
    return fill(text, { ...details, expected });
  };
  const foreign = issues.filter((issue) => !own(issue));
  const key = (issue: Issue) => JSON.stringify([issue.code, issue.message, issue.details]);
  const wanted = JSON.stringify(foreign.map(key));
  useEffect(() => {
    if (foreign.length === 0) return;
    let stopped = false;
    attricat.errors
      .describe({ errors: foreign.map(({ code, message, details }) => ({ code, message, details })) })
      .then(({ texts }) => {
        if (stopped) return;
        setDescribed(Object.fromEntries(foreign.map((issue, index) => [key(issue), texts[index]])));
      })
      // The message is still shown, in English.
      .catch(() => undefined);
    return () => {
      stopped = true;
    };
  }, [wanted]);
  return issues.map((issue) => own(issue) ?? described[key(issue)] ?? issue.message);
};

type Props = {
  dryRun: boolean;
  headers: string[];
  run: Run<ImportProgress> | undefined;
  lost: boolean;
  starting: boolean;
  onImport(): void;
  onBack(): void;
  onRestart(): void;
};

export const ImportRun = ({
  dryRun,
  headers,
  run,
  lost,
  starting,
  onImport,
  onBack,
  onRestart,
}: Props) => {
  const attricat = useAttricat();
  const copy = useCopy();
  const text = copy.progress;
  const numbers = new Intl.NumberFormat(useFormatLocale());
  const [stopping, setStopping] = useState(false);
  const progress = run?.progress.import;
  const over = hasEnded(run);
  const problem = progress?.problem ?? undefined;
  // Texts are asked for once, when the run is over.
  const issues = over ? (progress?.issues ?? []) : [];
  const texts = useIssueTexts(problem ? [problem] : issues);
  const counts = (template: string) =>
    fill(template, {
      created: numbers.format(progress?.created ?? 0),
      updated: numbers.format(progress?.updated ?? 0),
      failed: numbers.format(progress?.failed ?? 0),
    });
  const ready = (progress?.created ?? 0) + (progress?.updated ?? 0);
  const report = run?.artifacts.find(
    (artifact) => artifact.name === REPORT && artifact.completed_at,
  );
  const columnName = (column: number | undefined) =>
    column === undefined
      ? ''
      : headers[column] || fill(copy.mapping.unnamedColumn, { number: column + 1 });

  return (
    <Stack gap="md">
      <Heading level={2}>{over
          ? dryRun
            ? text.checkEnded
            : text.importEnded
          : dryRun
            ? text.checking
            : text.importing}</Heading>
      {!over && !lost && (
        <>
          <Text>
            {progress && progress.total > 0
              ? fill(text.rows, {
                  done: numbers.format(progress.done),
                  total: numbers.format(progress.total),
                })
              : text.preparing}
          </Text>
          {!dryRun && <Text tone="muted">{text.background}</Text>}
          <Stack direction="horizontal" gap="sm">
            <Button
              disabled={!run}
              loading={stopping}
              onPress={() => {
                if (!run) return;
                setStopping(true);
                attricat.operations.cancel({ run_id: run.id }).catch(() => setStopping(false));
              }}
            >
              {text.stop}
            </Button>
          </Stack>
        </>
      )}
      {lost && <Text tone="error">{copy.tryAgain}</Text>}
      {run?.status === 'cancelled' && <Text tone="warning">{copy.runCancelled}</Text>}
      {run?.status === 'failed' && (
        <Text tone="error">{run.failure_message || copy.runFailed}</Text>
      )}
      {problem && <Text tone="error">{texts[0]}</Text>}
      {over && progress && !problem && (
        <Text>{counts(dryRun ? text.checked : text.imported)}</Text>
      )}
      {over && !problem && issues.length > 0 && progress && (
        <Stack gap="sm">
          <Heading level={3}>{copy.problems.title}</Heading>
          <Table
            label={copy.problems.title}
            columns={[
              { key: 'row', label: copy.problems.row, align: 'end' },
              { key: 'column', label: copy.problems.column },
              { key: 'problem', label: copy.problems.problem },
            ]}
            rows={issues.map((issue, index) => ({
              id: String(index),
              cells: {
                row: issue.row,
                column: columnName(issue.column),
                problem: texts[index] ?? issue.message,
              },
            }))}
          />
          {new Set(issues.map((issue) => issue.row)).size < progress.failed && (
            <Text size="sm" tone="muted">
              {copy.problems.more}
            </Text>
          )}
        </Stack>
      )}
      {(over || lost) && (
        <Stack direction="horizontal" gap="sm" wrap>
          {dryRun && run?.status === 'completed' && !problem && ready > 0 && (
            <Button variant="primary" loading={starting} onPress={onImport}>
              {fill(text.import, { count: numbers.format(ready) })}
            </Button>
          )}
          {dryRun && (
            <Button disabled={starting} onPress={onBack}>
              {text.back}
            </Button>
          )}
          {run && report && (
            <Button
              icon="download"
              onPress={() =>
                attricat.operations.download({ run_id: run.id, artifact_id: report.id })
              }
            >
              {text.report}
            </Button>
          )}
          <Button disabled={starting} onPress={onRestart}>
            {dryRun ? copy.mapping.anotherFile : text.another}
          </Button>
        </Stack>
      )}
    </Stack>
  );
};
