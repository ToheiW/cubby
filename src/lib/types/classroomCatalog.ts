export interface ClassroomColorOption {
  id: string;
  label: string;
  swatchClass: string;
  avatarBgClass: string;
  avatarTextClass: string;
  badgeBgClass: string;
  badgeTextClass: string;
}

export const CLASSROOM_COLORS: readonly ClassroomColorOption[] = [
  {
    id: 'blue',
    label: 'Blue',
    swatchClass: 'bg-blue-500',
    avatarBgClass: 'bg-blue-100',
    avatarTextClass: 'text-blue-700',
    badgeBgClass: 'bg-blue-500/15',
    badgeTextClass: 'text-blue-700',
  },
  {
    id: 'teal',
    label: 'Teal',
    swatchClass: 'bg-teal-500',
    avatarBgClass: 'bg-teal-100',
    avatarTextClass: 'text-teal-700',
    badgeBgClass: 'bg-teal-500/15',
    badgeTextClass: 'text-teal-700',
  },
  {
    id: 'amber',
    label: 'Amber',
    swatchClass: 'bg-amber-500',
    avatarBgClass: 'bg-amber-100',
    avatarTextClass: 'text-amber-800',
    badgeBgClass: 'bg-amber-500/15',
    badgeTextClass: 'text-amber-800',
  },
  {
    id: 'violet',
    label: 'Violet',
    swatchClass: 'bg-violet-500',
    avatarBgClass: 'bg-violet-100',
    avatarTextClass: 'text-violet-700',
    badgeBgClass: 'bg-violet-500/15',
    badgeTextClass: 'text-violet-700',
  },
  {
    id: 'emerald',
    label: 'Emerald',
    swatchClass: 'bg-emerald-500',
    avatarBgClass: 'bg-emerald-100',
    avatarTextClass: 'text-emerald-700',
    badgeBgClass: 'bg-emerald-500/15',
    badgeTextClass: 'text-emerald-700',
  },
  {
    id: 'rose',
    label: 'Rose',
    swatchClass: 'bg-rose-500',
    avatarBgClass: 'bg-rose-100',
    avatarTextClass: 'text-rose-700',
    badgeBgClass: 'bg-rose-500/15',
    badgeTextClass: 'text-rose-700',
  },
  {
    id: 'sky',
    label: 'Sky',
    swatchClass: 'bg-sky-500',
    avatarBgClass: 'bg-sky-100',
    avatarTextClass: 'text-sky-700',
    badgeBgClass: 'bg-sky-500/15',
    badgeTextClass: 'text-sky-700',
  },
  {
    id: 'orange',
    label: 'Orange',
    swatchClass: 'bg-orange-500',
    avatarBgClass: 'bg-orange-100',
    avatarTextClass: 'text-orange-700',
    badgeBgClass: 'bg-orange-500/15',
    badgeTextClass: 'text-orange-700',
  },
  {
    id: 'indigo',
    label: 'Indigo',
    swatchClass: 'bg-indigo-500',
    avatarBgClass: 'bg-indigo-100',
    avatarTextClass: 'text-indigo-700',
    badgeBgClass: 'bg-indigo-500/15',
    badgeTextClass: 'text-indigo-700',
  },
  {
    id: 'pink',
    label: 'Pink',
    swatchClass: 'bg-pink-500',
    avatarBgClass: 'bg-pink-100',
    avatarTextClass: 'text-pink-700',
    badgeBgClass: 'bg-pink-500/15',
    badgeTextClass: 'text-pink-700',
  },
  {
    id: 'slate',
    label: 'Slate',
    swatchClass: 'bg-slate-500',
    avatarBgClass: 'bg-slate-200',
    avatarTextClass: 'text-slate-700',
    badgeBgClass: 'bg-slate-500/15',
    badgeTextClass: 'text-slate-700',
  },
] as const;

export const DEFAULT_STUDENT_AVATAR_COLOR = 'blue';
export const DEFAULT_LEARNING_DOMAIN_COLOR = 'slate';

export function getClassroomColorOption(colorId: string): ClassroomColorOption {
  return CLASSROOM_COLORS.find((c) => c.id === colorId) ?? CLASSROOM_COLORS[0];
}

export function getStudentInitials(fullName: string, shortName?: string): string {
  const parts = fullName
    .trim()
    .split(/\s+/)
    .filter((part) => part.length > 0);
  if (parts.length >= 2) {
    return `${parts[0][0]}${parts[parts.length - 1][0]}`.toUpperCase();
  }
  const base = (shortName?.trim() || parts[0] || '?').slice(0, 2);
  return base.toUpperCase();
}

export function suggestShortName(fullName: string): string {
  const firstToken = fullName
    .trim()
    .split(/\s+/)
    .find((part) => part.length > 0);
  return firstToken ?? '';
}

export function parseAliasesInput(raw: string): string[] {
  return raw
    .split(/[,，\n]/)
    .map((entry) => entry.trim())
    .filter((entry) => entry.length > 0);
}

/**
 * Strictly validates that a managed avatar relative path belongs to
 * `classroom_photos/avatars/` and never points to `enrolments/` or traversal segments.
 */
export function isSafeAvatarRelativePath(relativePath: string | null | undefined): boolean {
  if (!relativePath) {
    return false;
  }
  const normalized = relativePath.trim();
  if (!normalized.startsWith('classroom_photos/avatars/')) {
    return false;
  }
  if (normalized.includes('\\') || normalized.includes('\0')) {
    return false;
  }
  const segments = normalized.split('/');
  if (segments.length < 5) {
    return false;
  }
  return segments.every((segment) => segment.length > 0 && segment !== '.' && segment !== '..');
}

/**
 * Strictly validates that a Classroom Photo or Activity Cover relative path belongs to
 * `classroom_photos/photos/` or `classroom_photos/covers/` and never points to
 * `enrolments/`, `avatars/`, or path traversal segments.
 */
export function isSafeClassroomPhotoMediaPath(relativePath: string | null | undefined): boolean {
  if (!relativePath) {
    return false;
  }
  const normalized = relativePath.trim();
  if (normalized.includes('\\') || normalized.includes('\0')) {
    return false;
  }
  const segments = normalized.split('/');
  if (!segments.every((segment) => segment.length > 0 && segment !== '.' && segment !== '..')) {
    return false;
  }
  if (segments[0] !== 'classroom_photos') {
    return false;
  }
  if (segments[1] === 'photos') {
    return segments.length === 4;
  }
  if (segments[1] === 'covers') {
    return segments.length === 5;
  }
  return false;
}

export interface ActivityCategoryOption {
  id: 'english' | 'ib' | 'art';
  label: string;
  badgeClass: string;
}

export const ACTIVITY_CATEGORY_OPTIONS: readonly ActivityCategoryOption[] = [
  {
    id: 'english',
    label: 'English',
    badgeClass: 'bg-sky-50 text-sky-700 border-sky-200',
  },
  {
    id: 'ib',
    label: 'IB',
    badgeClass: 'bg-violet-50 text-violet-700 border-violet-200',
  },
  {
    id: 'art',
    label: 'Art',
    badgeClass: 'bg-amber-50 text-amber-800 border-amber-200',
  },
] as const;

export function getActivityCategoryOption(
  category: 'english' | 'ib' | 'art' | null | undefined
): ActivityCategoryOption | null {
  if (!category) {
    return null;
  }
  return ACTIVITY_CATEGORY_OPTIONS.find((opt) => opt.id === category) ?? null;
}

export interface SuggestedSemesterDefaults {
  name: string;
  startDate: string;
  endDate: string;
}

/**
 * Generates a calm, school-year-aligned default Semester name and optional date range
 * from the current local date (e.g. `2026–27 Fall` for Aug–Jan, `2026–27 Spring` for Feb–Jul).
 */
export function suggestDefaultSemesterDefaults(now: Date = new Date()): SuggestedSemesterDefaults {
  const year = now.getFullYear();
  const month = now.getMonth() + 1; // 1..12
  if (month >= 8) {
    const nextShort = String((year + 1) % 100).padStart(2, '0');
    return {
      name: `${year}–${nextShort} Fall`,
      startDate: `${year}-09-01`,
      endDate: `${year + 1}-01-31`,
    };
  }
  if (month === 1) {
    const prevYear = year - 1;
    const yearShort = String(year % 100).padStart(2, '0');
    return {
      name: `${prevYear}–${yearShort} Fall`,
      startDate: `${prevYear}-09-01`,
      endDate: `${year}-01-31`,
    };
  }
  const prevYear = year - 1;
  const yearShort = String(year % 100).padStart(2, '0');
  return {
    name: `${prevYear}–${yearShort} Spring`,
    startDate: `${year}-02-01`,
    endDate: `${year}-06-30`,
  };
}

const ACTIVE_SEMESTER_STORAGE_PREFIX = 'cubby:classroom-active-semester:';

export function readPreferredSemesterId(vaultPath: string | null): string | null {
  if (!vaultPath || typeof localStorage === 'undefined') {
    return null;
  }
  try {
    const raw = localStorage.getItem(`${ACTIVE_SEMESTER_STORAGE_PREFIX}${vaultPath}`);
    return raw && raw.trim().length > 0 ? raw.trim() : null;
  } catch {
    return null;
  }
}

export function writePreferredSemesterId(vaultPath: string | null, semesterId: string | null): void {
  if (!vaultPath || typeof localStorage === 'undefined') {
    return;
  }
  const key = `${ACTIVE_SEMESTER_STORAGE_PREFIX}${vaultPath}`;
  try {
    if (semesterId) {
      localStorage.setItem(key, semesterId);
    } else {
      localStorage.removeItem(key);
    }
  } catch {
    // Ignore storage quota / private mode failures
  }
}

export const FACE_GALLERY_CAP = 20;

export interface FaceBoxRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export function faceBoxOverlayStyle(box: FaceBoxRect): string {
  const left = Math.max(0, Math.min(100, box.x * 100));
  const top = Math.max(0, Math.min(100, box.y * 100));
  const width = Math.max(0, Math.min(100 - left, box.w * 100));
  const height = Math.max(0, Math.min(100 - top, box.h * 100));
  return `left:${left.toFixed(2)}%;top:${top.toFixed(2)}%;width:${width.toFixed(2)}%;height:${height.toFixed(2)}%;`;
}

export function faceBoxCropStyle(box: FaceBoxRect): string {
  const cx = Math.max(0, Math.min(100, (box.x + box.w / 2) * 100));
  const cy = Math.max(0, Math.min(100, (box.y + box.h / 2) * 100));
  return `object-position:${cx.toFixed(1)}% ${cy.toFixed(1)}%;`;
}

export function formatMatchConfidencePercent(score: number): string {
  const clamped = Math.max(0, Math.min(1, Number.isFinite(score) ? score : 0));
  return `${Math.round(clamped * 100)}%`;
}

export function formatPhotoTagSourceLabel(source: string): string {
  switch (source) {
    case 'face chip':
      return 'Face chip';
    case 'review queue':
      return 'Review queue';
    case 'backfill':
      return 'Backfill';
    case 'was a face tag':
      return 'Was a face tag';
    default:
      return 'Manual';
  }
}
