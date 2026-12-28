/* Starting this extension's operations and following their runs. */
import { useAttricat, type StartOperationRequest } from '@attricat/extension';
import { useEffect, useState } from 'preact/hooks';

export const operations = {
  inspect: 'inspect-file',
  import: 'import-file',
  export: 'export-file',
} as const;

export type RunStatus =
  | 'queued'
  | 'running'
  | 'cancelling'
  | 'cancelled'
  | 'completed'
  | 'failed';
export type Artifact = { id: string; name: string | null; completed_at: string | null };
export type Run<Progress> = {
  id: string;
  status: RunStatus;
  progress: Partial<Progress>;
  failure_message?: string | null;
  artifacts: Artifact[];
};

const POLL_MILLISECONDS = 1_000;
/** Answers lost in a row before the dialog says so. */
const TOLERATED_FAILURES = 5;

const ended: readonly RunStatus[] = ['cancelled', 'completed', 'failed'];
export const hasEnded = (run: { status: RunStatus } | undefined) =>
  run !== undefined && ended.includes(run.status);

/** `crypto.randomUUID` is missing on pages served without TLS. */
const newKey = () =>
  Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) =>
    byte.toString(16).padStart(2, '0'),
  ).join('');

export const useStart = () => {
  const attricat = useAttricat();
  return (request: Omit<StartOperationRequest, 'idempotency_key'>) =>
    attricat.operations
      .start({ ...request, idempotency_key: newKey() })
      .then(({ run_id }) => run_id);
};

/** The latest state of a run, until it ends. `lost` when it can't be read. */
export const useRun = <Progress>(runId: string | undefined) => {
  const attricat = useAttricat();
  const [state, setState] = useState<{ id?: string; run?: Run<Progress>; lost?: boolean }>({});
  useEffect(() => {
    if (!runId) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let failures = 0;
    const poll = async () => {
      try {
        const run = await attricat.operations.get<Run<Progress>>({ run_id: runId });
        if (stopped) return;
        failures = 0;
        setState({ id: runId, run });
        if (hasEnded(run)) return;
      } catch {
        if (stopped) return;
        failures += 1;
        if (failures >= TOLERATED_FAILURES) {
          setState((current) => ({ ...current, id: runId, lost: true }));
          return;
        }
      }
      timer = setTimeout(poll, POLL_MILLISECONDS);
    };
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [runId]);
  return state.id === runId ? state : {};
};
