/* The mapping screen: which attribute each column of the file fills. */
import { useFormatLocale } from '@attricat/extension';
import { Button, Divider, Grid, Select, Stack, Text } from '@attricat/ui-kit';
import { useState } from 'preact/hooks';
import { fill, useCopy } from './copy';
import {
  DEFAULT_CONTEXT,
  choiceFor,
  missingKeyAttributes,
  repeatedColumns,
  withContext,
  type Choice,
  type Draft,
  type Inspection,
} from './mapping';

/* Select values that are no code: codes hold no spaces. */
const IGNORE = ' ignore';
const CREATE_ONLY = ' create';

/** Options all selects of one page may hold together, within the host's limits. */
const OPTIONS_PER_PAGE = 4_000;
const MAX_COLUMNS_PER_PAGE = 25;
/** The most options one select takes, less the one for leaving a column out. */
const MAX_ATTRIBUTES = 499;

type Props = {
  file: string;
  inspection: Inspection;
  /** Attribute names by code. */
  names: Record<string, string>;
  draft: Draft;
  busy: boolean;
  onChange(draft: Draft): void;
  onCheck(): void;
  onRestart(): void;
};

export const ColumnMapping = ({
  file,
  inspection,
  names,
  draft,
  busy,
  onChange,
  onCheck,
  onRestart,
}: Props) => {
  const copy = useCopy();
  const text = copy.mapping;
  const numbers = new Intl.NumberFormat(useFormatLocale());
  const [page, setPage] = useState(0);
  const { columns, contexts, identifiers: keys } = inspection;

  const nameOf = (code: string) => names[code] ?? code;
  const attributes = [...inspection.attributes]
    .sort((a, b) => nameOf(a.code).localeCompare(nameOf(b.code)))
    .slice(0, MAX_ATTRIBUTES);
  const byCode = new Map(inspection.attributes.map((attribute) => [attribute.code, attribute]));
  const options = [
    { value: IGNORE, label: text.ignore },
    ...attributes.map(({ code }) => ({
      value: code,
      label: nameOf(code) === code ? code : `${nameOf(code)} (${code})`,
    })),
  ];

  const pageSize = Math.max(
    1,
    Math.min(
      MAX_COLUMNS_PER_PAGE,
      Math.floor(OPTIONS_PER_PAGE / (options.length + contexts.length)),
    ),
  );
  const pages = Math.ceil(columns.length / pageSize);
  const first = page * pageSize;

  const repeated = repeatedColumns(draft);
  const missing = missingKeyAttributes(draft, keys);
  const nothingMapped = draft.choices.every((choice) => !choice);
  const blocked =
    nothingMapped || repeated.size > 0 || missing.length > 0 || inspection.rows === 0;

  const setChoice = (column: number, choice: Choice | undefined) =>
    onChange({
      ...draft,
      choices: draft.choices.map((item, index) => (index === column ? choice : item)),
    });

  const labels = (codes: string[]) => codes.map(nameOf).join(', ');

  return (
    <Stack gap="md">
      <Text>
        {fill(text.summary, {
          file,
          rows: numbers.format(inspection.rows),
          separator: copy.separators[inspection.separator],
        })}
      </Text>
      <Text tone="muted">{text.description}</Text>
      {columns.slice(first, first + pageSize).map(({ header, samples }, offset) => {
        const column = first + offset;
        const name = header || fill(text.unnamedColumn, { number: column + 1 });
        const choice = draft.choices[column];
        const attribute = choice && byCode.get(choice.attribute);
        return (
          <Stack key={column} gap="sm">
            <Divider />
            <Text emphasis="strong">{name}</Text>
            {samples !== '' && (
              <Text size="sm" tone="muted">
                {fill(text.samples, { samples })}
              </Text>
            )}
            <Grid columns={2} gap="sm">
              <Select
                label={fill(text.attributeFor, { column: name })}
                error={repeated.has(column) ? text.repeated : undefined}
                value={choice?.attribute ?? IGNORE}
                options={options}
                onChange={({ value }) => {
                  const chosen = value === null ? undefined : byCode.get(value);
                  setChoice(column, chosen && choiceFor(chosen));
                }}
              />
              {choice && attribute?.contextual && contexts.length > 1 && (
                <Select
                  label={fill(text.contextFor, { column: name })}
                  value={choice.context ?? DEFAULT_CONTEXT}
                  options={contexts.map((code) => ({ value: code, label: code }))}
                  onChange={({ value }) =>
                    setChoice(column, withContext(choice, value ?? DEFAULT_CONTEXT))
                  }
                />
              )}
              {choice && attribute && attribute.matches.length > 0 && (
                <Select
                  label={fill(text.matchFor, { column: name })}
                  value={choice.match ?? null}
                  options={attribute.matches.map((way) => ({
                    value: way,
                    label: text.matches[way as keyof typeof text.matches] ?? way,
                  }))}
                  onChange={({ value }) => value && setChoice(column, { ...choice, match: value })}
                />
              )}
            </Grid>
          </Stack>
        );
      })}
      {pages > 1 && (
        <Stack direction="horizontal" gap="sm" align="center" wrap>
          <Button variant="text" disabled={page === 0} onPress={() => setPage(page - 1)}>
            {text.previous}
          </Button>
          <Text size="sm" tone="muted">
            {fill(text.page, {
              first: first + 1,
              last: Math.min(first + pageSize, columns.length),
              total: columns.length,
            })}
          </Text>
          <Button variant="text" disabled={page === pages - 1} onPress={() => setPage(page + 1)}>
            {text.next}
          </Button>
        </Stack>
      )}
      <Divider />
      {keys.length > 0 && (
        <Select
          label={text.updateKey}
          helperText={text.updateKeyHint}
          error={
            missing.length > 0
              ? fill(text.missingKey, { attributes: labels(missing) })
              : undefined
          }
          value={draft.updateKey ?? CREATE_ONLY}
          options={[
            { value: CREATE_ONLY, label: text.createOnly },
            ...keys.map((key) => ({
              value: key.code,
              label: fill(text.matchByKey, { attributes: labels(key.attributes) }),
            })),
          ]}
          onChange={({ value }) =>
            onChange({ ...draft, updateKey: value === CREATE_ONLY ? null : value })
          }
        />
      )}
      {inspection.rows === 0 ? (
        <Text tone="warning">{text.noRows}</Text>
      ) : (
        nothingMapped && <Text tone="warning">{text.nothingMapped}</Text>
      )}
      {/* The column at fault may be on another page. */}
      {repeated.size > 0 && <Text tone="error">{text.repeated}</Text>}
      <Stack direction="horizontal" gap="sm" wrap>
        <Button variant="primary" disabled={blocked} loading={busy} onPress={onCheck}>
          {text.check}
        </Button>
        <Button disabled={busy} onPress={onRestart}>
          {text.anotherFile}
        </Button>
      </Stack>
    </Stack>
  );
};
