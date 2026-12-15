import { describe, expect, it } from 'vitest';
import type {
  LegacyImportCounts,
  StudentMappingOverride,
  StudentMatchPlanRow,
} from '$lib/types';
import {
  applyStudentPairingChange,
  applyStudentTargetChange,
  summarizeLegacyImportCounts,
} from './legacyImport';

function makeCounts(overrides: Partial<LegacyImportCounts> = {}): LegacyImportCounts {
  const zero = { newCount: 0, alreadyImportedSkipped: 0 };
  return {
    classes: { ...zero },
    students: { ...zero },
    learningDomains: { ...zero },
    observations: { ...zero },
    unsortedNotes: { ...zero },
    monthlyReports: { ...zero },
    synthesizedMonthlyReports: { ...zero },
    collationGroups: { ...zero },
    collationOverrides: { ...zero },
    semesters: { ...zero },
    photoActivities: { ...zero },
    activityRosters: { ...zero },
    classroomPhotos: { ...zero },
    unassignedInboxPhotos: { ...zero },
    studentAvatars: { ...zero },
    activityCovers: { ...zero },
    photoTags: { ...zero },
    photoReportSelections: { ...zero },
    photoReportDone: { ...zero },
    photoReportNotices: { ...zero },
    faceReferences: { ...zero },
    faceEnrolments: { ...zero },
    faceRejections: { ...zero },
    faceDismissals: { ...zero },
    ...overrides,
  };
}

function makeRow(partial: Partial<StudentMatchPlanRow> & { resolvedStudentId: string }): StudentMatchPlanRow {
  return {
    fieldnotesStudentId: null,
    fieldnotesFullName: null,
    fieldnotesShortName: null,
    fieldnotesPronouns: null,
    photoCoverageStudentId: null,
    photoCoverageName: null,
    photoCoverageHasAvatar: false,
    photoCoverageFaceConsent: false,
    resolvedFullName: 'Student',
    resolvedShortName: 'Student',
    resolvedAliases: [],
    resolvedPronouns: null,
    resolvedAvatarColor: 'blue',
    resolvedActive: true,
    resolvedFaceConsent: false,
    resolution: 'createNew',
    matchedExistingName: null,
    autoMatched: false,
    collisionWarning: null,
    ...partial,
  };
}

describe('legacyImport helpers', () => {
  it('summarizes non-zero entity counts and totals cleanly', () => {
    const counts = makeCounts({
      classes: { newCount: 1, alreadyImportedSkipped: 0 },
      students: { newCount: 4, alreadyImportedSkipped: 2 },
      observations: { newCount: 12, alreadyImportedSkipped: 3 },
      classroomPhotos: { newCount: 20, alreadyImportedSkipped: 5 },
    });

    const summary = summarizeLegacyImportCounts(counts);
    expect(summary.totalNew).toBe(37);
    expect(summary.totalSkipped).toBe(10);
    expect(summary.rows.map((r) => r.key)).toEqual([
      'classes',
      'students',
      'observations',
      'classroomPhotos',
    ]);
  });

  it('pairs, re-pairs, and unpairs students without duplicate IDs in StudentMappingOverride', () => {
    const rows: StudentMatchPlanRow[] = [
      makeRow({
        resolvedStudentId: 'res-1',
        fieldnotesStudentId: 'fn-1',
        fieldnotesFullName: 'Mia Chen',
        photoCoverageStudentId: 'pc-1',
        photoCoverageName: 'Mia',
        autoMatched: true,
      }),
      makeRow({
        resolvedStudentId: 'res-2',
        fieldnotesStudentId: 'fn-2',
        fieldnotesFullName: 'Leo Park',
        photoCoverageStudentId: null,
      }),
      makeRow({
        resolvedStudentId: 'res-3',
        fieldnotesStudentId: null,
        photoCoverageStudentId: 'pc-2',
        photoCoverageName: 'Leo P',
      }),
    ];

    // 1. Pair fn-2 with pc-2
    let overrides: StudentMappingOverride[] = applyStudentPairingChange([], rows, 'fn-2', 'pc-2');
    expect(overrides).toEqual([
      { fieldnotesStudentId: 'fn-2', photoCoverageStudentId: 'pc-2', target: null },
    ]);

    // 2. Steal pc-1 from auto-matched fn-1 onto fn-2 -> fn-1 becomes explicitly unpaired
    overrides = applyStudentPairingChange(overrides, rows, 'fn-2', 'pc-1');
    expect(overrides).toEqual([
      { fieldnotesStudentId: 'fn-1', photoCoverageStudentId: null, target: null },
      { fieldnotesStudentId: 'fn-2', photoCoverageStudentId: 'pc-1', target: null },
    ]);

    // 3. Unpair fn-2 from pc-1 -> keeps fn-2 unpaired and releases pc-1 standalone
    overrides = applyStudentPairingChange(overrides, rows, 'fn-2', null);
    expect(overrides).toEqual([
      { fieldnotesStudentId: 'fn-1', photoCoverageStudentId: null, target: null },
      { fieldnotesStudentId: 'fn-2', photoCoverageStudentId: null, target: null },
      { fieldnotesStudentId: null, photoCoverageStudentId: 'pc-1', target: null },
    ]);
  });

  it('sets and clears manual target overrides while preserving existing pairing', () => {
    const row = makeRow({
      resolvedStudentId: 'res-1',
      fieldnotesStudentId: 'fn-1',
      photoCoverageStudentId: 'pc-1',
      autoMatched: true,
    });

    const withTarget = applyStudentTargetChange([], row, {
      kind: 'existingStudent',
      studentId: 'cubby-1',
    });
    expect(withTarget).toEqual([
      {
        fieldnotesStudentId: 'fn-1',
        photoCoverageStudentId: 'pc-1',
        target: { kind: 'existingStudent', studentId: 'cubby-1' },
      },
    ]);

    // Reverting an auto-matched row target back to Auto removes the redundant override
    const reverted = applyStudentTargetChange(withTarget, row, null);
    expect(reverted).toEqual([]);
  });
});
