import { describe, expect, it } from 'vitest';
import type { ClassroomStorageSummary, SemesterStorageSummary } from '$lib/types';
import {
  buildStorageBarSegments,
  canExportSemesterArchive,
  canPruneSemesterPhotos,
  getSemesterUnprunedCount,
  isAvailablePhotoState,
  isPrunedPhotoState,
} from './classroomStorageDisplay';

function makeSemester(overrides: Partial<SemesterStorageSummary> = {}): SemesterStorageSummary {
  return {
    semesterId: 'sem-1',
    name: '2026-27 Fall',
    startDate: null,
    endDate: null,
    archived: false,
    activityCount: 1,
    totalPhotoCount: 10,
    onDiskPhotoCount: 8,
    offloadedPhotoCount: 2,
    prunedPhotoCount: 0,
    onDiskBytes: 8000,
    reportSelectedPhotoCount: 2,
    reportSelectedOnDiskBytes: 2000,
    ...overrides,
  };
}

describe('classroomStorageDisplay', () => {
  it('computes semester unpruned counts and export/prune eligibility', () => {
    const active = makeSemester({ archived: false });
    expect(getSemesterUnprunedCount(active)).toBe(10);
    expect(canExportSemesterArchive(active)).toBe(true);
    expect(canPruneSemesterPhotos(active)).toBe(false);

    const archivedWithPhotos = makeSemester({ archived: true, prunedPhotoCount: 4 });
    expect(getSemesterUnprunedCount(archivedWithPhotos)).toBe(6);
    expect(canPruneSemesterPhotos(archivedWithPhotos)).toBe(true);

    const archivedAllPruned = makeSemester({
      archived: true,
      totalPhotoCount: 5,
      onDiskPhotoCount: 0,
      offloadedPhotoCount: 0,
      prunedPhotoCount: 5,
      onDiskBytes: 0,
    });
    expect(getSemesterUnprunedCount(archivedAllPruned)).toBe(0);
    expect(canExportSemesterArchive(archivedAllPruned)).toBe(false);
    expect(canPruneSemesterPhotos(archivedAllPruned)).toBe(false);
  });

  it('builds storage bar segments omitting zero-byte categories', () => {
    const summary: ClassroomStorageSummary = {
      semesters: [makeSemester({ onDiskBytes: 600 })],
      unassignedPhotoCount: 1,
      unassignedBytes: 100,
      avatarsBytes: 50,
      coversBytes: 50,
      enrolmentsBytes: 0,
      assetsBytes: 200,
      inboxBytes: 0,
      vaultDbBytes: 0,
      faceCacheBytes: 300,
      totalVaultBytes: 1000,
    };

    const segments = buildStorageBarSegments(summary);
    expect(segments.map((s) => s.id)).toEqual([
      'semesterPhotos',
      'unassignedPhotos',
      'avatarsAndCovers',
      'assetsAndInbox',
    ]);
    expect(segments[0].percent).toBe(60);
  });

  it('identifies PhotoFileState predicates cleanly', () => {
    expect(isPrunedPhotoState('pruned')).toBe(true);
    expect(isPrunedPhotoState('available')).toBe(false);
    expect(isAvailablePhotoState('available')).toBe(true);
    expect(isAvailablePhotoState('offloaded')).toBe(false);
  });
});
