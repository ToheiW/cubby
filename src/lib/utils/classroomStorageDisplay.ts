import type { ClassroomStorageSummary, PhotoFileState, SemesterStorageSummary } from '$lib/types';

export interface StorageBarSegment {
  id: string;
  label: string;
  bytes: number;
  percent: number;
  colorClass: string;
}

/**
 * Computes normalized percentage segments for the Classroom & Vault disk usage bar.
 */
export function buildStorageBarSegments(summary: ClassroomStorageSummary): StorageBarSegment[] {
  const semesterPhotosBytes = summary.semesters.reduce((acc, s) => acc + s.onDiskBytes, 0);
  const rawSegments = [
    {
      id: 'semesterPhotos',
      label: 'Semester Photos',
      bytes: semesterPhotosBytes,
      colorClass: 'bg-emerald-500',
    },
    {
      id: 'unassignedPhotos',
      label: 'Unassigned Photos',
      bytes: summary.unassignedBytes,
      colorClass: 'bg-amber-400',
    },
    {
      id: 'avatarsAndCovers',
      label: 'Avatars & Covers',
      bytes: summary.avatarsBytes + summary.coversBytes,
      colorClass: 'bg-sky-500',
    },
    {
      id: 'enrolments',
      label: 'Enrolment Portraits',
      bytes: summary.enrolmentsBytes,
      colorClass: 'bg-violet-500',
    },
    {
      id: 'assetsAndInbox',
      label: 'Assets & Inbox',
      bytes: summary.assetsBytes + summary.inboxBytes,
      colorClass: 'bg-indigo-400',
    },
    {
      id: 'vaultDb',
      label: 'Vault Database',
      bytes: summary.vaultDbBytes,
      colorClass: 'bg-slate-400',
    },
  ].filter((seg) => seg.bytes > 0);

  const total = rawSegments.reduce((acc, s) => acc + s.bytes, 0);
  if (total <= 0) {
    return [];
  }

  return rawSegments.map((seg) => ({
    ...seg,
    percent: Math.max(2, Math.round((seg.bytes / total) * 1000) / 10),
  }));
}

export function getSemesterUnprunedCount(semester: SemesterStorageSummary): number {
  return Math.max(0, semester.totalPhotoCount - semester.prunedPhotoCount);
}

export function canExportSemesterArchive(semester: SemesterStorageSummary): boolean {
  return getSemesterUnprunedCount(semester) > 0 && semester.onDiskPhotoCount > 0;
}

export function canPruneSemesterPhotos(semester: SemesterStorageSummary): boolean {
  return semester.archived && getSemesterUnprunedCount(semester) > 0;
}

export function isPrunedPhotoState(state: PhotoFileState | null | undefined): boolean {
  return state === 'pruned';
}

export function isAvailablePhotoState(state: PhotoFileState | null | undefined): boolean {
  return state === 'available';
}
