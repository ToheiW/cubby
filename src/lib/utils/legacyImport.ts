import type {
  LegacyImportCounts,
  LegacyImportEntityCount,
  StudentMappingOverride,
  StudentMappingTarget,
  StudentMatchPlanRow,
} from '$lib/types';

export interface LegacyCountSummaryRow {
  key: keyof LegacyImportCounts;
  label: string;
  newCount: number;
  skippedCount: number;
}

export interface LegacyCountsSummary {
  totalNew: number;
  totalSkipped: number;
  rows: LegacyCountSummaryRow[];
}

const COUNT_LABELS: ReadonlyArray<readonly [keyof LegacyImportCounts, string]> = [
  ['classes', 'Classes'],
  ['students', 'Students'],
  ['learningDomains', 'Learning Domains'],
  ['observations', 'Observations'],
  ['unsortedNotes', 'Unsorted Notes'],
  ['monthlyReports', 'Monthly Reports'],
  ['synthesizedMonthlyReports', 'Synthesized Reports'],
  ['collationGroups', 'Collation Groups'],
  ['collationOverrides', 'Collation Overrides'],
  ['semesters', 'Semesters'],
  ['photoActivities', 'Photo Activities'],
  ['activityRosters', 'Activity Rosters'],
  ['classroomPhotos', 'Classroom Photos'],
  ['unassignedInboxPhotos', 'Unassigned Inbox Photos'],
  ['studentAvatars', 'Student Avatars'],
  ['activityCovers', 'Activity Covers'],
  ['photoTags', 'Photo Tags'],
  ['photoReportSelections', 'Photo Report Selections'],
  ['photoReportDone', 'Report Sign-Offs'],
  ['photoReportNotices', 'Report Notices'],
  ['faceReferences', 'Reference Gallery Items'],
  ['faceEnrolments', 'Enrolment Portraits'],
  ['faceRejections', 'Face Rejections'],
  ['faceDismissals', 'Face Dismissals'],
];

export function summarizeLegacyImportCounts(counts: LegacyImportCounts): LegacyCountsSummary {
  let totalNew = 0;
  let totalSkipped = 0;
  const rows: LegacyCountSummaryRow[] = [];

  for (const [key, label] of COUNT_LABELS) {
    const entry: LegacyImportEntityCount = counts[key];
    totalNew += entry.newCount;
    totalSkipped += entry.alreadyImportedSkipped;
    if (entry.newCount > 0 || entry.alreadyImportedSkipped > 0) {
      rows.push({
        key,
        label,
        newCount: entry.newCount,
        skippedCount: entry.alreadyImportedSkipped,
      });
    }
  }

  return { totalNew, totalSkipped, rows };
}

export interface PhotoCoverageStudentOption {
  id: string;
  name: string;
}

export function listPhotoCoverageStudentsFromRows(
  rows: StudentMatchPlanRow[]
): PhotoCoverageStudentOption[] {
  const seen = new Set<string>();
  const options: PhotoCoverageStudentOption[] = [];
  for (const row of rows) {
    if (row.photoCoverageStudentId && !seen.has(row.photoCoverageStudentId)) {
      seen.add(row.photoCoverageStudentId);
      options.push({
        id: row.photoCoverageStudentId,
        name: row.photoCoverageName ?? row.resolvedFullName,
      });
    }
  }
  options.sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
  return options;
}

export function findOverrideForRow(
  overrides: StudentMappingOverride[],
  row: StudentMatchPlanRow
): StudentMappingOverride | undefined {
  return overrides.find(
    (ov) =>
      (row.fieldnotesStudentId !== null && ov.fieldnotesStudentId === row.fieldnotesStudentId) ||
      (row.photoCoverageStudentId !== null &&
        ov.photoCoverageStudentId === row.photoCoverageStudentId)
  );
}

/**
 * Updates `StudentMappingOverride[]` when the user pairs/re-pairs/unpairs a
 * FieldNotes student with a Photo Coverage student in Student Match Review.
 * Ensures no FieldNotes or Photo Coverage student ID appears in more than one override.
 */
export function applyStudentPairingChange(
  overrides: StudentMappingOverride[],
  rows: StudentMatchPlanRow[],
  fieldnotesStudentId: string,
  nextPhotoCoverageStudentId: string | null
): StudentMappingOverride[] {
  const currentRow = rows.find((r) => r.fieldnotesStudentId === fieldnotesStudentId);
  const previousFnOverride = overrides.find((ov) => ov.fieldnotesStudentId === fieldnotesStudentId);
  const previousPcId =
    previousFnOverride !== undefined
      ? (previousFnOverride.photoCoverageStudentId ?? null)
      : (currentRow?.photoCoverageStudentId ?? null);
  const preservedTarget = previousFnOverride?.target ?? null;

  const previousOwnerOfNextPc = nextPhotoCoverageStudentId
    ? rows.find(
        (r) =>
          r.photoCoverageStudentId === nextPhotoCoverageStudentId &&
          r.fieldnotesStudentId !== null &&
          r.fieldnotesStudentId !== fieldnotesStudentId
      )
    : undefined;

  let next = overrides
    .map((ov) => {
      if (ov.fieldnotesStudentId === fieldnotesStudentId) {
        return null;
      }
      if (nextPhotoCoverageStudentId && ov.photoCoverageStudentId === nextPhotoCoverageStudentId) {
        if (ov.fieldnotesStudentId) {
          return {
            fieldnotesStudentId: ov.fieldnotesStudentId,
            photoCoverageStudentId: null,
            target: ov.target ?? null,
          };
        }
        return null;
      }
      if (previousPcId && ov.photoCoverageStudentId === previousPcId && !ov.fieldnotesStudentId) {
        return null;
      }
      return { ...ov };
    })
    .filter((ov): ov is StudentMappingOverride => ov !== null);

  if (
    previousOwnerOfNextPc?.fieldnotesStudentId &&
    !next.some((ov) => ov.fieldnotesStudentId === previousOwnerOfNextPc.fieldnotesStudentId)
  ) {
    next.push({
      fieldnotesStudentId: previousOwnerOfNextPc.fieldnotesStudentId,
      photoCoverageStudentId: null,
      target: null,
    });
  }

  next.push({
    fieldnotesStudentId,
    photoCoverageStudentId: nextPhotoCoverageStudentId,
    target: preservedTarget,
  });

  if (nextPhotoCoverageStudentId === null && previousPcId !== null) {
    if (!next.some((ov) => ov.photoCoverageStudentId === previousPcId)) {
      next.push({
        fieldnotesStudentId: null,
        photoCoverageStudentId: previousPcId,
        target: null,
      });
    }
  }

  return next;
}

/**
 * Updates `StudentMappingOverride[]` when the user chooses a target Cubby
 * Student action (`Auto`, `Create new`, or `Existing Student`) for a row.
 */
export function applyStudentTargetChange(
  overrides: StudentMappingOverride[],
  row: StudentMatchPlanRow,
  nextTarget: StudentMappingTarget | null
): StudentMappingOverride[] {
  const fnId = row.fieldnotesStudentId;
  const pcId = row.photoCoverageStudentId;
  const existing = findOverrideForRow(overrides, row);

  const filtered = overrides.filter(
    (ov) =>
      !(fnId !== null && ov.fieldnotesStudentId === fnId) &&
      !(pcId !== null && ov.photoCoverageStudentId === pcId)
  );

  // If reverting target to Auto and pairing was not explicitly altered, drop the override.
  if (nextTarget === null && !existing) {
    return filtered;
  }
  if (
    nextTarget === null &&
    existing &&
    row.autoMatched &&
    existing.fieldnotesStudentId === fnId &&
    existing.photoCoverageStudentId === pcId
  ) {
    return filtered;
  }
  if (nextTarget === null && (fnId === null || pcId === null) && existing?.target) {
    // Only drop if it wasn't an explicit unpair override
    const isUnpair = fnId !== null && pcId === null;
    if (!isUnpair) {
      return filtered;
    }
  }

  filtered.push({
    fieldnotesStudentId: fnId,
    photoCoverageStudentId: pcId,
    target: nextTarget,
  });
  return filtered;
}
