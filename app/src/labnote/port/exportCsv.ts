// Ported from app/vendor/labnoteo/src/exportCsv.ts:35-839 sha256:6e9efc97ac4bde3f
// labnoteO 0.143.0, Apache-2.0.
// Changes: LabnotePlugin → CsvCtx (host, vaultRoot, refresh); TFile → a vault-relative path string (noteLabel and the CSV names use its base name); plugin.t → host.t; plugin.app.vault.read and plugin.fs → host.fs, the editor-aware fs, so an open note's buffer with unsaved edits is what is exported (A-R1); vault.adapter.write → host.fs.write with the BOM-led string (Rust writes it as UTF-8, EF BB BF).
// Changes: fileManager.renameFile → host.fs.rename, without link updates (A-R4); the "not in the vault index" check is gone (a missing CSV fails the rename instead); vault.getFileByPath for the experiment's notes → every `.md` name host.fs.list gives (the app has no file index to check them against).
// Changes: new Notice(text) → host.notify('info', text); new Notice(`⚠️ ${text}`, 15000) → host.notify('warn', text, { ms: 15000 }) (the warn toast marks it, so no ⚠️ prefix, A-R5); confirmModal → host.confirm(msg, { confirmLabel, destructive }); listFileNames / trashTableCsvs from ./tableCsvFiles; windowsPathsOver(app, …) → windowsPathsOver(ctx.vaultRoot, …) from ./experiments.
// Changes: offerStaleCsvCleanup picks between two host.t calls instead of passing a ternary key to one (same text; the ko coverage test reads keys off the call).
// Changes: isFileLocked (still used for writes) also accepts FsCommandError.code EBUSY (the Rust `locked` kind); EPERM/EACCES kept.
// Changes: withCaretGuard / CARET_GRACE_MS removed (an Obsidian focus quirk, #470; A-R2); explorerHint removed (the app tree lists .csv files, A-R7).
// Changes: the active file → ctx.activePath(); the vault is re-read (ctx.refresh()) after an export or cleanup that may have changed files.
// Changes: 0.142.0 (#590): NoteCsvPlan also keeps the text and path it was planned from (source, sourcePath) and the lines of issue markers inside a table (invalidMarkers, from core parseIssueMarkers); an export that finds a marker in a table refuses with the list of positions (refuseInvalidMarkers); before writing, and before the stale-CSV cleanup trashes anything, sourcesMatch re-reads the notes (and, for a folder, lists them again) and stops with 'The notes changed during export…' when they differ; offerStaleCsvCleanup takes the stillCurrent check and re-reads the orphan CSVs so only still-orphaned ones are trashed. new Notice(…, 10000) → host.notify('warn', …, { ms: 10000 }); vault.read → host.fs.read.
// Changes: 0.143.0: a note with a table that has no blank line above it exports nothing (its CSVs are kept; skippedText names the lines: 'CSV files for these notes were kept: {0}.'); the plan reads every CSV it touches once (csvSnapshot, port/csvSnapshot.ts; an unreadable one is locked, replacing readCsv) and renames only from a readable CSV to an absent name; the export stops with 'CSV files changed during export…' when a CSV differs from what was read, and writeNoteCsvExport checks the note and each CSV again before each rename and write and stops with 'Notes or CSV files changed during export…'; a write that fails for another reason than a lock is listed ('Could not write these CSV files: {0}.') instead of throwing; the unchanged count is counted, not derived; the stale-CSV cleanup (cleanupAfterExport) runs only after an export with no change, failure, lock or rename left undone, offers only readable CSVs of notes still as planned, and trashes one only while its text is unchanged (trashTableCsvs mayTrash); a folder export goes note by note (a changed note is named and skipped, the others are written) instead of stopping when any note or the folder's note list changed. csvTableBlankLineRepair is ported as is.
// Changes: 0.143.0, app adaptations: the plugin's `unsaved` plan field, hasUnsavedText and the 'Save these notes and export again…' sentence have no app equivalent: host.fs reads an open note's buffer, so the export already uses the unsaved text (A-R1). offerBlankLineRepair becomes blankLineRepair, which returns the 'Add blank lines and export again' button as a toast action (host.notify opts.action) put on the held or export notice (a 'warn' notice, so it stays until closed) instead of a separate 15 s Notice built from a DOM fragment; confirmModal → host.confirm; plugin.run → a caught promise; vault.process plus the re-read → processNote (port of the editor-aware note write: one undo step in an open note, refused while it is busy) with a transform that changes only the planned text, which it gets without a BOM and with LF line ends, so the repair is planned on that form; new Notice(text) for the failures → host.notify('warn', …).
import * as posix from '@labnoteo/core/posix';
import { isInFrontMatter, parseIssueMarkers } from '@labnoteo/core';
import {
  classifyCsvOverwrites,
  csvRowCount,
  excelRiskCells,
  firstDifferingRow,
  scanMarkdownTables,
  tableToCsv,
  type CsvOverwriteKind,
  type ExcelRiskCell,
  type ExcelRiskKind,
  type MarkdownTableRange,
} from '@labnoteo/core/lib/exportTablesCsv';
import { getExperimentDir } from '@labnoteo/core/lib/labnoteStructure';
import { EXCEL_PATH_MAX } from '@labnoteo/core/lib/regexUtils';
import {
  orphanTableCsvs,
  planTableCsvNames,
  siblingTableCsvs,
  staleTableCsvs,
} from '@labnoteo/core/lib/workflowStructure';
import type { CommandContext } from '../commands/context';
import { processNote } from '../openNotes';
import type { ToastAction } from '../host/toastStore';
import { csvSnapshot } from './csvSnapshot';
import { windowsPathsOver } from './experiments';
import { listFileNames, trashTableCsvs } from './tableCsvFiles';

/** What the export needs from a command context; `host.fs` is the editor-aware fs (A-R1). */
export type CsvCtx = Pick<CommandContext, 'host' | 'vaultRoot' | 'refresh'>;

/** One table's CSV: where it goes, what is written, and the CSV already there (BOM and CRLF dropped). */
interface CsvOutput {
  path: string;
  csv: string;
  fresh: string;
  old?: string;
  /** The table's header row, and the cells Excel would change (#375). */
  header: string[];
  risky: ExcelRiskCell[];
  /** Cells past the header width, left out of the CSV as the note shows them (#510). */
  dropped?: { row: number; cells: string[] }[];
  /** Whether a dropped cell came from a `|` inside a code span. */
  codePipe?: boolean;
  /** Another program (Excel) holds the CSV, or it is read-only: it is left as it is (#476). */
  locked?: boolean;
}

/**
 * A read or write refused because another program has the file open or it is
 * read-only (#476). The app's fs gives a `locked` refusal the code EBUSY.
 */
function isFileLocked(err: unknown): boolean {
  const code = (err as { code?: unknown } | null)?.code;
  if (typeof code === 'string') return ['EBUSY', 'EPERM', 'EACCES'].includes(code);
  return /^(EBUSY|EPERM|EACCES)\b/.test(err instanceof Error ? err.message : String(err));
}

/** A note's tables as CSVs, worked out before anything is written. */
interface NoteCsvPlan {
  /** The note's vault path. */
  file: string;
  /** The note's text and path as they were planned from; an export that finds them changed stops (#590). */
  source: string;
  sourcePath: string;
  /** Lines of issue markers inside a table, which the export refuses (#590). */
  invalidMarkers: number[];
  dir: string;
  /** Tables left out: no blank line above them, or inside a comment. */
  notRendered: number;
  /** 1-based lines where the tables with no blank line above them start; while there are any, nothing is exported. */
  missingLines: number[];
  /** Every CSV path the plan touches, as read when it was planned (csvSnapshot: text, null when absent, undefined when unreadable). */
  csvs: Map<string, string | null | undefined>;
  hidden: number;
  outputs: CsvOutput[];
  renames: ReadonlyArray<{ from: string; to: string }>;
  /** Overwrite prompt lines: CSVs that would hold another table, and CSVs whose header changed. */
  moved: string[];
  headerChanged: string[];
}

async function planNoteCsvExport(ctx: CsvCtx, file: string): Promise<NoteCsvPlan> {
  const { host } = ctx;
  const content = await host.fs.read(file);
  const ranges: MarkdownTableRange[] = [];
  const { tables, notRendered, hidden } = scanMarkdownTables(content, ranges);
  const dir = posix.dirname(file);
  const name = posix.basename(file);
  const plan: NoteCsvPlan = {
    file,
    source: content,
    sourcePath: file,
    invalidMarkers: parseIssueMarkers(content.replace(/\r\n/g, '\n')).malformed.filter(m => m.reason === 'table').map(m => m.line),
    dir,
    notRendered,
    missingLines: ranges.filter(range => range.kind === 'not-rendered').map(range => range.startLine + 1),
    csvs: new Map(),
    hidden,
    outputs: [],
    renames: [],
    moved: [],
    headerChanged: [],
  };
  if (notRendered || tables.length === 0) return plan;

  const siblings = await host.fs.list(dir);
  const names = planTableCsvNames(name, siblings, tables.length);
  const paths = new Set([...names.names, ...names.renames.map(r => r.from), ...names.stale]);
  await Promise.all(
    [...paths].map(async csvName => {
      const path = posix.join(dir, csvName);
      plan.csvs.set(path, await csvSnapshot(host.fs, path));
    })
  );
  const renamedFrom = new Map(names.renames.map(r => [r.to, r.from]));
  const outputs = tables.map(table => {
    const csvName = names.names[table.index];
    const path = posix.join(dir, csvName);
    // A CSV still to be renamed holds the old content of this table.
    const current = posix.join(dir, renamedFrom.get(csvName) ?? csvName);
    const csv = tableToCsv(table.rows, { bom: true });
    const read = plan.csvs.get(current);
    const output: CsvOutput = {
      path,
      csv,
      fresh: normalizeCsv(csv),
      header: table.rows[0] ?? [],
      risky: excelRiskCells(table.rows),
      ...(table.dropped ? { dropped: table.dropped } : {}),
      ...(table.codePipe ? { codePipe: true } : {}),
    };
    if (read === undefined || plan.csvs.get(path) === undefined) output.locked = true;
    else if (read !== null) output.old = normalizeCsv(read);
    return output;
  });
  // `a → a` says nothing when two tables share a header: show what differs (#110).
  const sameHeaderHint = (old: string, fresh: string): string => {
    if (firstLine(old) !== firstLine(fresh)) return '';
    const before = csvRowCount(old);
    const after = csvRowCount(fresh);
    if (before !== after) return ` (${host.t('{0} rows → {1} rows', String(before), String(after))})`;
    const diff = firstDifferingRow(old, fresh);
    return diff
      ? ` (${host.t('row {0}: {1} → {2}', String(diff.row), clip(diff.from), clip(diff.to))})`
      : '';
  };
  const existingCount = Math.max(
    0,
    ...siblingTableCsvs(name, siblings).map(f => Number(/_table(\d+)\.csv$/.exec(f)![1]))
  );
  const staleOld = names.stale.map(stale => normalizeCsv(plan.csvs.get(posix.join(dir, stale)) ?? ''));
  const kinds = classifyCsvOverwrites(outputs, existingCount, staleOld);
  // A locked CSV is not written, so there is nothing to ask about it.
  const linesOf = (kind: CsvOverwriteKind) =>
    outputs
      .filter((o, k) => !o.locked && kinds[k] === kind)
      .map(
        o =>
          `- ${posix.basename(o.path)}: ${firstLine(o.old!)} → ${firstLine(o.fresh)}${sameHeaderHint(o.old!, o.fresh)}`
      );
  const renames = names.renames.filter(
    r => plan.csvs.get(posix.join(dir, r.from)) !== undefined && plan.csvs.get(posix.join(dir, r.to)) === null
  );
  return { ...plan, outputs, renames, moved: linesOf('moved'), headerChanged: linesOf('headerChanged') };
}

/** Ask once before overwriting CSVs that would change table or header; true when there is nothing to ask. */
async function confirmOverwrites(ctx: CsvCtx, plans: readonly NoteCsvPlan[]): Promise<boolean> {
  const { host } = ctx;
  const sections: string[] = [];
  const moved = plans.flatMap(p => p.moved).join('\n');
  if (moved) {
    sections.push(
      host.t(
        'These CSV files would now hold a different table (a table was added, removed or moved). Overwrite them?\n\n{0}',
        moved
      )
    );
  }
  const headerChanged = plans.flatMap(p => p.headerChanged).join('\n');
  if (headerChanged) {
    sections.push(host.t('The header of these CSV files changed. Overwrite them?\n\n{0}', headerChanged));
  }
  if (sections.length === 0) return true;
  return host.confirm(sections.join('\n\n'), { confirmLabel: host.t('Overwrite'), destructive: true });
}

interface CsvWriteResult {
  /** Paths of the CSVs written. */
  written: string[];
  /** Paths of the CSVs another program held or that were read-only, left as they were (#476). */
  locked: string[];
  renamed: string[];
  notRenamed: number;
  /** Paths of the CSVs whose write failed for another reason than a lock. */
  failed: string[];
  /** The note or a CSV changed while writing: the rest was not written. */
  changed: boolean;
  unchanged: number;
}

async function writeNoteCsvExport(ctx: CsvCtx, plan: NoteCsvPlan): Promise<CsvWriteResult> {
  const { fs } = ctx.host;
  // Renamed before writing: the new name must be free when the CSV moves to it.
  const renamed: string[] = [];
  const notRenamed = new Set<string>();
  const expected = new Map(plan.csvs);
  const result: CsvWriteResult = { renamed, notRenamed: 0, written: [], locked: [], failed: [], changed: false, unchanged: 0 };
  for (const r of plan.renames) {
    const from = posix.join(plan.dir, r.from);
    const to = posix.join(plan.dir, r.to);
    if (
      !(await sourceMatches(ctx, plan)) ||
      (await csvSnapshot(fs, from)) !== expected.get(from) ||
      (await csvSnapshot(fs, to)) !== null
    ) {
      return { ...result, changed: true, notRenamed: notRenamed.size };
    }
    try {
      await fs.rename(from, to);
      expected.set(to, expected.get(from));
      renamed.push(`${r.from} → ${r.to}`);
    } catch (err) {
      console.warn('[labnoteo] could not rename table CSV:', err);
      notRenamed.add(r.to);
    }
  }

  const { written, locked, failed } = result;
  for (const o of plan.outputs) {
    if (o.locked) {
      locked.push(o.path);
      continue;
    }
    if (!(await sourceMatches(ctx, plan)) || (await csvSnapshot(fs, o.path)) !== expected.get(o.path)) {
      return { ...result, changed: true, notRenamed: notRenamed.size };
    }
    if (o.old === o.fresh && !notRenamed.has(posix.basename(o.path))) {
      result.unchanged++;
      continue;
    }
    try {
      await fs.write(o.path, o.csv);
      written.push(o.path);
    } catch (err) {
      if (isFileLocked(err)) locked.push(o.path);
      else {
        console.error('[labnoteo] CSV write failed:', o.path, err);
        failed.push(o.path);
      }
    }
  }
  return { ...result, notRenamed: notRenamed.size };
}

/** CSVs named after `file` that no longer match one of its `tableCount` tables (#74). */
async function staleCsvsOf(ctx: CsvCtx, file: string, tableCount: number): Promise<string[]> {
  return staleTableCsvs(posix.basename(file), await ctx.host.fs.list(posix.dirname(file)), tableCount);
}

/** The lab note CSVs in `dir` whose note is gone (#374). */
async function orphanCsvsIn(ctx: CsvCtx, dir: string): Promise<string[]> {
  return orphanTableCsvs(await ctx.host.fs.list(dir));
}

/**
 * Offer to trash the CSVs in `dir` of tables the notes no longer have (#74),
 * and those whose note is gone (#374). `notes` says whether more than one
 * note was exported, for the wording (#370). Returns the feedback to append
 * to the export notice, or '' when there were none.
 */
async function offerStaleCsvCleanup(
  ctx: CsvCtx,
  dir: string,
  stale: readonly string[],
  orphans: readonly string[] = [],
  notes: 'one' | 'many' = 'one',
  eligible?: (name: string) => Promise<boolean>
): Promise<string> {
  const { host } = ctx;
  const snapshots = new Map<string, string>();
  for (const name of [...stale, ...orphans]) {
    const raw = await csvSnapshot(host.fs, posix.join(dir, name));
    if (typeof raw === 'string' && (!eligible || (await eligible(name)))) snapshots.set(name, raw);
  }
  stale = stale.filter(name => snapshots.has(name));
  orphans = orphans.filter(name => snapshots.has(name));
  const total = snapshots.size;
  if (total === 0) return '';
  const sections = [
    stale.length > 0
      ? notes === 'one'
        ? host.t(
            'These table CSV files no longer match a table in the note. Move them to the trash?\n\n{0}',
            listFileNames(host, stale)
          )
        : host.t(
            'These table CSV files no longer match a table in their notes. Move them to the trash?\n\n{0}',
            listFileNames(host, stale)
          )
      : '',
    orphans.length > 0
      ? host.t(
          'These table CSV files have no note of their name in the folder: the note was deleted, or renamed while a CSV of its new name was there. Move them to the trash?\n\n{0}',
          listFileNames(host, orphans)
        )
      : '',
  ].filter(Boolean);
  const ok = await host.confirm(sections.join('\n\n'), { confirmLabel: host.t('Move to trash'), destructive: true });
  if (!ok) return host.t('{0} old CSV file(s) kept.', String(total));
  const kept = await trashTableCsvs(
    host,
    dir,
    [...snapshots.keys()],
    async name =>
      (!eligible || (await eligible(name))) &&
      (!orphans.includes(name) || (await orphanCsvsIn(ctx, dir)).includes(name)) &&
      (await csvSnapshot(host.fs, posix.join(dir, name))) === snapshots.get(name)
  );
  const moved = host.t('{0} CSV file(s) moved to the trash.', String(total - kept));
  return kept > 0 ? `${moved} ${host.t('{0} old CSV file(s) kept.', String(kept))}` : moved;
}

/** The name a note goes by in the notices: `001_WT020_A` for `001_WT020_A.labnote.md`. */
function noteLabel(file: string): string {
  return posix.basename(file).replace(/(?:\.labnote)?\.md$/i, '');
}

/**
 * Why some tables were left out, or ''. With `plans` of several notes, each
 * reason names the notes it applies to (#370).
 */
function skippedText(ctx: CsvCtx, plans: readonly NoteCsvPlan[]): string {
  const { host } = ctx;
  const notRendered = plans.reduce((n, p) => n + p.notRendered, 0);
  const hidden = plans.reduce((n, p) => n + p.hidden, 0);
  const where = (count: (p: NoteCsvPlan) => number): string =>
    plans.length > 1
      ? ` ${host.t(
          'In: {0}.',
          plans
            .filter(p => count(p) > 0)
            .map(p => `${noteLabel(p.file)} ${count(p)}`)
            .join(', ')
        )}`
      : '';
  return [
    notRendered > 0
      ? host.t(
          '{0} table(s) were not exported: with no blank line above, the reading view shows them as text. Add a blank line above a table to export it.',
          String(notRendered)
        ) +
        ' ' +
        host.t(
          'CSV files for these notes were kept: {0}.',
          plans.flatMap(p => p.missingLines.map(line => `${p.sourcePath}:${line}`)).join(', ')
        )
      : '',
    hidden > 0
      ? host.t(
          '{0} table(s) were not exported: they are inside a comment, so the reading view does not show them at all.',
          String(hidden)
        ) + where(p => p.hidden)
      : '',
  ]
    .filter(Boolean)
    .join(' ');
}

/** The CSVs left unwritten because they were locked, said first in the notice (#476), or ''. */
function lockedText(ctx: CsvCtx, locked: readonly string[]): string {
  if (locked.length === 0) return '';
  return ctx.host.t(
    'Could not write {0} CSV file(s) because another program (such as Excel) has them open or they are read-only: {1}. Close them and export again.',
    String(locked.length),
    listInline(ctx, locked.map(p => posix.basename(p)), 3)
  );
}

/**
 * The export notice, held longer and marked as a warning when a CSV was locked (#476). With a blank-line `repair`
 * (0.143.0) it carries the repair button and stays until closed, as the plugin's separate 15 s button notice would.
 */
function showExportNotice(ctx: CsvCtx, parts: readonly string[], result: CsvWriteResult, repair?: ToastAction): void {
  const text = parts.filter(Boolean).join(' ');
  if (result.locked.length > 0 || repair) ctx.host.notify('warn', text, { ms: 15000, ...(repair ? { action: repair } : {}) });
  else ctx.host.notify(result.failed.length > 0 ? 'warn' : 'info', text);
}

/** The opening line of the export notice. */
function exportedText(ctx: CsvCtx, result: CsvWriteResult): string {
  const { host } = ctx;
  const written = result.written.length;
  const { unchanged } = result;
  if (written === 0 && unchanged === 0) return '';
  return written === 0
    ? host.t('The CSV files are already up to date ({0}).', String(unchanged))
    : unchanged > 0
      ? host.t('Exported {0} CSV file(s) ({1} unchanged file(s) left as they were).', String(written), String(unchanged))
      : host.t('Exported {0} CSV file(s).', String(written));
}

function renameText(ctx: CsvCtx, result: CsvWriteResult): string {
  const { host } = ctx;
  const { renamed, notRenamed } = result;
  return [
    renamed.length > 0
      ? host.t(
          'Renamed {0} CSV file(s) so their numbers sort in table order: {1}. Update these paths in any analysis script.',
          String(renamed.length),
          renamed.length > 1 ? host.t('{0} (+{1} more)', renamed[0], String(renamed.length - 1)) : renamed[0]
        )
      : '',
    notRenamed > 0
      ? host.t('Could not rename {0} old CSV file(s); they keep their old names.', String(notRenamed))
      : '',
  ]
    .filter(Boolean)
    .join(' ');
}

/** Whether the note still holds the text the export was planned from (#590). */
async function sourceMatches(ctx: CsvCtx, p: NoteCsvPlan): Promise<boolean> {
  try {
    return p.file === p.sourcePath && (await ctx.host.fs.read(p.file)) === p.source;
  } catch {
    return false;
  }
}

/** Whether every CSV the plan read still has the text it read (an unreadable one is not compared). */
async function csvsMatch(ctx: CsvCtx, plan: NoteCsvPlan): Promise<boolean> {
  for (const [path, expected] of plan.csvs) {
    if (expected !== undefined && (await csvSnapshot(ctx.host.fs, path)) !== expected) return false;
  }
  return true;
}

/** A note with a table that has no blank line above it exports nothing, so its CSVs stay as they are. */
const exportHeld = (plan: NoteCsvPlan): boolean => plan.notRendered > 0;

function writeFailureText(ctx: CsvCtx, result: CsvWriteResult): string {
  return result.failed.length
    ? ctx.host.t('Could not write these CSV files: {0}.', result.failed.map(path => posix.basename(path)).join(', '))
    : '';
}

/** The stale-CSV cleanup after an export, for the notes in `eligible`; the CSVs of every note in `plans` are not orphans. */
async function cleanupAfterExport(
  ctx: CsvCtx,
  dir: string,
  plans: readonly NoteCsvPlan[],
  eligible: readonly NoteCsvPlan[],
  mode: 'one' | 'many'
): Promise<string> {
  const staleOwners = new Map<string, NoteCsvPlan>();
  for (const p of eligible) {
    if (!(await sourceMatches(ctx, p))) continue;
    for (const name of await staleCsvsOf(ctx, p.file, p.outputs.length)) staleOwners.set(name, p);
  }
  const names = await ctx.host.fs.list(dir);
  const protectedNames = new Set(plans.flatMap(p => siblingTableCsvs(posix.basename(p.sourcePath), names)));
  return offerStaleCsvCleanup(
    ctx,
    dir,
    [...staleOwners.keys()],
    (await orphanCsvsIn(ctx, dir)).filter(name => !protectedNames.has(name)),
    mode,
    async name => {
      const owner = staleOwners.get(name);
      return !owner || (await sourceMatches(ctx, owner));
    }
  );
}

/** Insert a blank line above the tables starting at the 1-based `lines`, where that makes a top-level table render. */
export function csvTableBlankLineRepair(source: string, lines: readonly number[]): { text: string; lines: number[] } {
  const rows = source.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  let changed = source;
  const offsets = [0];
  const repaired: number[] = [];
  for (const row of rows) offsets.push(offsets[offsets.length - 1] + row.length);
  for (const line of [...new Set(lines)].sort((a, b) => b - a)) {
    const index = line - 1;
    const row = rows[index];
    const previous = rows[index - 1];
    if (!row || !previous || /^[ \t>]/.test(row) || /^[ \t>]|^(?:[-+*]|\d+[.)])[ \t]/.test(previous)) continue;
    const at = offsets[index];
    if (isInFrontMatter(source, at)) continue;
    changed = changed.slice(0, at) + (previous.endsWith('\r\n') ? '\r\n' : '\n') + changed.slice(at);
    repaired.unshift(line);
  }
  return { text: changed, lines: repaired };
}

/**
 * The 'Add blank lines and export again' button for the notes whose tables have no blank line above them, or
 * undefined when none can be repaired. Each note is changed through processNote (one undo step in an open note)
 * only while it still has the planned text, then exported again.
 */
function blankLineRepair(ctx: CsvCtx, plans: readonly NoteCsvPlan[]): ToastAction | undefined {
  const { host } = ctx;
  const repairs = plans
    .filter(p => p.missingLines.length > 0)
    .flatMap(plan => {
      // processNote hands the transform the text without a BOM and with LF line ends.
      const source = plan.source.replace(/^\uFEFF/, '').replace(/\r\n/g, '\n');
      const { text, lines } = csvTableBlankLineRepair(source, plan.missingLines);
      return lines.length ? [{ plan, source, text, lines: lines.map(line => `${plan.sourcePath}:${line}`) }] : [];
    });
  if (!repairs.length) return undefined;
  const label = host.t('Add blank lines and export again');
  const run = async (): Promise<void> => {
    const approved = await host.confirm(
      host.t('Add a blank line above each of these tables and export again?\n\n{0}', repairs.flatMap(r => r.lines).join('\n')),
      { confirmLabel: label }
    );
    if (!approved) return;
    const failed: string[] = [];
    for (const { plan, source, text } of repairs) {
      try {
        const changed =
          (await sourceMatches(ctx, plan)) &&
          (await processNote(host.fs, plan.file, current => (current === source ? text : current)));
        if (!changed) {
          failed.push(plan.sourcePath);
          continue;
        }
      } catch (error) {
        console.error('[labnoteo] could not add blank lines:', plan.sourcePath, error);
        failed.push(plan.sourcePath);
        continue;
      }
      await exportTablesToCsv(ctx, plan.file);
    }
    if (failed.length) host.notify('warn', host.t('Could not save these notes. Their CSV files were kept: {0}.', failed.join(', ')));
  };
  return {
    label,
    run: () => {
      run().catch(error => console.error('[labnoteo] blank line repair failed:', error));
    },
  };
}

function refuseInvalidMarkers(ctx: CsvCtx, plans: readonly NoteCsvPlan[]): boolean {
  const positions = plans.flatMap(p => p.invalidMarkers.map(line => `${p.sourcePath}:${line}`));
  if (!positions.length) return false;
  ctx.host.notify(
    'warn',
    ctx.host.t('Issue markers cannot go inside a table. Move these markers below the table and export again: {0}', positions.join(', ')),
    { ms: 10000 }
  );
  return true;
}

export async function exportTablesToCsv(ctx: CsvCtx, notePath: string): Promise<void> {
  const plan = await planNoteCsvExport(ctx, notePath);
  if (refuseInvalidMarkers(ctx, [plan])) return;
  const skipped = skippedText(ctx, [plan]);
  if (exportHeld(plan)) {
    const repair = blankLineRepair(ctx, [plan]);
    ctx.host.notify('warn', skipped, { ms: 10000, ...(repair ? { action: repair } : {}) });
    return;
  }
  if (plan.outputs.length === 0) {
    const cleanup = await cleanupAfterExport(ctx, plan.dir, [plan], [plan], 'one');
    if (cleanup) ctx.refresh();
    ctx.host.notify('info', [ctx.host.t('No tables found in this note.'), skipped, cleanup].filter(Boolean).join(' '));
    return;
  }
  if (!(await confirmOverwrites(ctx, [plan]))) {
    ctx.host.notify('info', ctx.host.t('No changes made.'));
    return;
  }
  if (!(await sourceMatches(ctx, plan))) {
    ctx.host.notify('info', ctx.host.t('The notes changed during export. Run the export again.'));
    return;
  }
  if (!(await csvsMatch(ctx, plan))) {
    ctx.host.notify('info', ctx.host.t('CSV files changed during export. Export again: {0}.', plan.sourcePath));
    return;
  }
  const result = await writeNoteCsvExport(ctx, plan);
  const cleanup =
    result.changed || result.failed.length || result.locked.length || result.notRenamed
      ? ''
      : await cleanupAfterExport(ctx, plan.dir, [plan], [plan], 'one');
  ctx.refresh();
  const paths = plan.outputs.map(o => o.path);
  showExportNotice(
    ctx,
    [
      lockedText(ctx, result.locked),
      writeFailureText(ctx, result),
      result.changed ? ctx.host.t('Notes or CSV files changed during export. Export again: {0}.', plan.sourcePath) : '',
      exportedText(ctx, result),
      renameText(ctx, result),
      savedIn(ctx, plan.dir, plan.outputs, result),
      skipped,
      droppedText(ctx, plan.outputs),
      excelHint(ctx, plan.outputs),
      excelPathHint(ctx, paths),
      cleanup,
    ],
    result
  );
}

/**
 * Export the tables of every note in an experiment folder (#347): the README
 * first, then the other notes by name — workflow notes and plain `.md` notes
 * alike, as exporting one of them does (#369). The overwrite and cleanup
 * prompts are asked once for all of them.
 */
export async function exportExperimentTablesToCsv(ctx: CsvCtx, dir: string): Promise<void> {
  const { host } = ctx;
  const names = (await host.fs.list(dir)).filter(n => /\.md$/i.test(n));
  const ordered = [
    ...names.filter(n => n === 'README.labnote.md'),
    ...names.filter(n => n !== 'README.labnote.md').sort((a, b) => a.localeCompare(b)),
  ];
  const plans: NoteCsvPlan[] = [];
  for (const name of ordered) plans.push(await planNoteCsvExport(ctx, posix.join(dir, name)));
  const skipped = skippedText(ctx, plans);
  if (refuseInvalidMarkers(ctx, plans)) return;
  const repair = blankLineRepair(ctx, plans);
  const eligible = plans.filter(p => !exportHeld(p));
  const noTables = eligible.filter(p => p.outputs.length === 0);
  const withTables = plans.filter(p => p.outputs.length > 0);
  if (withTables.length === 0) {
    const cleanup = eligible.length ? await cleanupAfterExport(ctx, dir, plans, noTables, 'many') : '';
    if (cleanup) ctx.refresh();
    const text = [eligible.length ? host.t('No tables found in the notes of {0}.', posix.basename(dir)) : '', skipped, cleanup]
      .filter(Boolean)
      .join(' ');
    if (repair) host.notify('warn', text, { ms: 15000, action: repair });
    else host.notify('info', text);
    return;
  }
  if (!(await confirmOverwrites(ctx, withTables))) {
    host.notify('info', host.t('No changes made.'));
    return;
  }
  const result: CsvWriteResult = {
    written: [],
    locked: [],
    renamed: [],
    notRenamed: 0,
    failed: [],
    changed: false,
    unchanged: 0,
  };
  const processed: NoteCsvPlan[] = [];
  const cleanupPlans = [...noTables];
  const changed: string[] = [];
  for (const plan of withTables) {
    if (!(await sourceMatches(ctx, plan)) || !(await csvsMatch(ctx, plan))) {
      changed.push(plan.sourcePath);
      continue;
    }
    const r = await writeNoteCsvExport(ctx, plan);
    if (r.changed) changed.push(plan.sourcePath);
    else processed.push(plan);
    if (!r.changed && !r.failed.length && !r.locked.length && !r.notRenamed) cleanupPlans.push(plan);
    result.written.push(...r.written);
    result.locked.push(...r.locked);
    result.renamed.push(...r.renamed);
    result.notRenamed += r.notRenamed;
    result.failed.push(...r.failed);
    result.unchanged += r.unchanged;
  }
  const cleanup = cleanupPlans.length ? await cleanupAfterExport(ctx, dir, plans, cleanupPlans, 'many') : '';
  ctx.refresh();
  const paths = processed.flatMap(p => p.outputs.map(o => o.path));
  const perNote = processed.map(p => `${noteLabel(p.file)} ${p.outputs.length}`);
  const outputs = processed.flatMap(p => p.outputs);
  showExportNotice(
    ctx,
    [
      lockedText(ctx, result.locked),
      writeFailureText(ctx, result),
      exportedText(ctx, result),
      perNote.length ? host.t('Tables per note: {0}.', listInline(ctx, perNote, 5)) : '',
      noTables.length ? host.t('{0} note(s) without tables were skipped.', String(noTables.length)) : '',
      changed.length ? host.t('Notes or CSV files changed during export. Export again: {0}.', changed.join(', ')) : '',
      renameText(ctx, result),
      savedIn(ctx, dir, outputs, result),
      skipped,
      droppedText(ctx, outputs),
      excelHint(ctx, outputs),
      excelPathHint(ctx, paths),
      cleanup,
    ],
    result,
    repair
  );
}

/** How Excel would change cells of `kind`, with the examples. */
function excelRiskText(ctx: CsvCtx, kind: ExcelRiskKind, examples: string): string {
  const { host } = ctx;
  switch (kind) {
    case 'dateTime':
      return host.t('{0} become dates or times', examples);
    case 'negative':
      return host.t('{0} become negative numbers', examples);
    case 'precision':
      return host.t('{0} lose the digits past the 15th', examples);
    case 'leadingZero':
      return host.t('{0} lose their leading zeros', examples);
    case 'eNotation':
      return host.t('{0} become numbers in E notation (2E4 → 20000)', examples);
  }
}

/** CSVs the Excel warning names before counting the rest. */
const EXCEL_HINT_FILES = 5;

/**
 * How to open the CSV in Excel without it rewriting cells like `3-1`, `2:1`,
 * `007`, `(1)`, `2E4` or a 16-digit barcode (#256, #272, #343, #345, #346,
 * #376). Each CSV is named with the columns to set to Text, and each kind of
 * change with up to three examples and a count of the rest (#375). The file
 * keeps the text as typed; Excel is what changes it.
 */
function excelHint(ctx: CsvCtx, outputs: readonly CsvOutput[]): string {
  const { host } = ctx;
  const parts = outputs
    .filter(o => o.risky.length > 0)
    .map(o => {
      const byKind = new Map<ExcelRiskKind, string[]>();
      for (const { text, kind } of o.risky) byKind.set(kind, [...(byKind.get(kind) ?? []), text]);
      const changes = [...byKind]
        .map(([kind, texts]) => excelRiskText(ctx, kind, listInline(ctx, texts, 3)))
        .join('; ');
      const columns = [...new Set(o.risky.flatMap(c => c.columns))]
        .sort((a, b) => a - b)
        .map(c => o.header[c]?.trim() || host.t('column {0}', String(c + 1)));
      return host.t('{0}, column(s) {1}: {2}', posix.basename(o.path), columns.join(', '), changes);
    });
  if (parts.length === 0) return '';
  const more = parts.length - EXCEL_HINT_FILES;
  const listed = parts.slice(0, EXCEL_HINT_FILES).join(' / ');
  return host.t(
    'Excel would change cells when it opens the CSV: {0}. Open the CSV with Data → From Text/CSV and set those columns to Text.',
    more > 0 ? `${listed} ${host.t('(+{0} more CSV file(s))', String(more))}` : listed
  );
}

/** CSVs and rows the dropped-cell warning names before counting the rest. */
const DROPPED_HINT_FILES = 5;
const DROPPED_HINT_ROWS = 3;

/**
 * Cells past the header width, which the CSV leaves out the way the note
 * renders the table (#76). Dropping them silently read as lost data (#510), so
 * the notice names the rows and what they lost. A `|` inside a code span is
 * the usual cause: it splits the cell unless it is written `\|`.
 */
function droppedText(ctx: CsvCtx, outputs: readonly CsvOutput[]): string {
  const { host } = ctx;
  const over = outputs.filter(o => o.dropped && o.dropped.length > 0);
  if (over.length === 0) return '';
  const parts = over.map(o => {
    const rows = o.dropped!.map(d => host.t('row {0}: {1}', String(d.row), listInline(ctx, d.cells, 3)));
    return `${posix.basename(o.path)} (${listInline(ctx, rows, DROPPED_HINT_ROWS)})`;
  });
  const more = parts.length - DROPPED_HINT_FILES;
  const listed = parts.slice(0, DROPPED_HINT_FILES).join(' / ');
  return [
    host.t(
      'These rows have more cells than the header row, and the extra ones are left out of the CSV as the note shows them: {0}. Add the missing header columns if those cells belong in the table.',
      more > 0 ? `${listed} ${host.t('(+{0} more CSV file(s))', String(more))}` : listed
    ),
    over.some(o => o.codePipe) ? host.t('A "|" inside a code span splits the cell too: write it as "\\|".') : '',
  ]
    .filter(Boolean)
    .join(' ');
}

/**
 * Excel does not open a file whose full path is past {@link EXCEL_PATH_MAX}
 * (#348). The CSVs are still written; the notice says which is too long.
 */
function excelPathHint(ctx: CsvCtx, paths: readonly string[]): string {
  const { host } = ctx;
  const over = windowsPathsOver(ctx.vaultRoot, paths, EXCEL_PATH_MAX);
  if (over.length === 0) return '';
  const name = posix.basename(over[0].path);
  return host.t(
    'Excel cannot open a file whose path is longer than {0} characters, and {1} is {2} characters long including the vault folder. Shorten the note name or move the vault to a shorter folder path.',
    String(EXCEL_PATH_MAX),
    over.length > 1 ? host.t('{0} (+{1} more)', name, String(over.length - 1)) : name,
    String(over[0].length)
  );
}

/**
 * Where the CSVs are, so they can be found outside the app (#140): the folder
 * and the first few names, those just written first (#469). Among unchanged
 * ones, a CSV made by this export is marked new. Locked CSVs are named by
 * {@link lockedText} instead.
 */
function savedIn(ctx: CsvCtx, dir: string, outputs: readonly CsvOutput[], result: CsvWriteResult): string {
  const { host } = ctx;
  const written = outputs.filter(o => result.written.includes(o.path));
  const unchanged = outputs.filter(o => !result.written.includes(o.path) && !result.locked.includes(o.path));
  const names = [
    ...written.map(o =>
      unchanged.length > 0 && o.old === undefined ? `${posix.basename(o.path)} ${host.t('(new)')}` : posix.basename(o.path)
    ),
    ...unchanged.map(o => posix.basename(o.path)),
  ];
  if (names.length === 0) return '';
  return host.t('Saved in {0}: {1}.', dir === '.' ? '/' : `${dir}/`, listInline(ctx, names, 3));
}

/** The first `max` items joined by commas, and a count of the rest. */
function listInline(ctx: CsvCtx, items: readonly string[], max: number): string {
  const shown = items.slice(0, max).join(', ');
  return items.length > max ? ctx.host.t('{0} (+{1} more)', shown, String(items.length - max)) : shown;
}

/** CSV text without the BOM and CRLF a re-save in Excel may add or drop. */
function normalizeCsv(text: string): string {
  return text.replace(/^﻿/, '').replace(/\r\n/g, '\n');
}

/** The header row of a CSV as shown in the overwrite prompt, cut when long. */
function firstLine(csv: string): string {
  return clip(csv.split('\n', 1)[0]);
}

/** A CSV line as shown in the overwrite prompt, cut when long. */
function clip(line: string): string {
  return line.length > 60 ? `${line.slice(0, 59)}…` : line;
}

/** Export tables from the currently active markdown note (command palette). */
export async function exportActiveNoteTablesToCsv(ctx: CommandContext): Promise<void> {
  const file = ctx.activePath();
  if (!file || posix.extname(file) !== '.md') {
    ctx.host.notify('info', ctx.host.t('Open a markdown note first.'));
    return;
  }
  await exportTablesToCsv(ctx, file);
}

/** Export the tables of the experiment the active note belongs to (#347, command palette). */
export async function exportActiveExperimentTablesToCsv(ctx: CommandContext): Promise<void> {
  const file = ctx.activePath();
  const dir = file ? getExperimentDir(file) : undefined;
  if (!dir) {
    ctx.host.notify('info', ctx.host.t('Open a note of an experiment first.'));
    return;
  }
  await exportExperimentTablesToCsv(ctx, dir);
}
