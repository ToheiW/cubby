import type { LessonReflectionCohortRelation, LessonReflectionSignal } from '$lib/types';

export interface LessonReflectionSignalMeta {
  id: LessonReflectionSignal;
  label: string;
  chipActiveClass: string;
  chipIdleClass: string;
  badgeClass: string;
}

/** Canonical signal order matching `cubby-core::vault::lesson_reflections::LessonReflectionSignal`. */
export const LESSON_REFLECTION_SIGNALS: readonly LessonReflectionSignalMeta[] = [
  {
    id: 'worked_well',
    label: 'Worked well',
    chipActiveClass: 'border-emerald-300 bg-emerald-50 text-emerald-800 ring-1 ring-emerald-200',
    chipIdleClass: 'border-slate-200 bg-white text-slate-600 hover:border-emerald-200 hover:text-emerald-700',
    badgeClass: 'bg-emerald-50 text-emerald-800 ring-1 ring-emerald-200/80',
  },
  {
    id: 'too_long',
    label: 'Too long',
    chipActiveClass: 'border-amber-300 bg-amber-50 text-amber-900 ring-1 ring-amber-200',
    chipIdleClass: 'border-slate-200 bg-white text-slate-600 hover:border-amber-200 hover:text-amber-800',
    badgeClass: 'bg-amber-50 text-amber-900 ring-1 ring-amber-200/80',
  },
  {
    id: 'too_hard',
    label: 'Too hard',
    chipActiveClass: 'border-rose-300 bg-rose-50 text-rose-800 ring-1 ring-rose-200',
    chipIdleClass: 'border-slate-200 bg-white text-slate-600 hover:border-rose-200 hover:text-rose-700',
    badgeClass: 'bg-rose-50 text-rose-800 ring-1 ring-rose-200/80',
  },
  {
    id: 'too_easy',
    label: 'Too easy',
    chipActiveClass: 'border-sky-300 bg-sky-50 text-sky-800 ring-1 ring-sky-200',
    chipIdleClass: 'border-slate-200 bg-white text-slate-600 hover:border-sky-200 hover:text-sky-700',
    badgeClass: 'bg-sky-50 text-sky-800 ring-1 ring-sky-200/80',
  },
  {
    id: 'needs_tweak',
    label: 'Needs tweak',
    chipActiveClass: 'border-violet-300 bg-violet-50 text-violet-800 ring-1 ring-violet-200',
    chipIdleClass: 'border-slate-200 bg-white text-slate-600 hover:border-violet-200 hover:text-violet-700',
    badgeClass: 'bg-violet-50 text-violet-800 ring-1 ring-violet-200/80',
  },
];

const SIGNAL_META_BY_ID = new Map<LessonReflectionSignal, LessonReflectionSignalMeta>(
  LESSON_REFLECTION_SIGNALS.map((meta) => [meta.id, meta])
);

export function getLessonReflectionSignalMeta(
  signal: LessonReflectionSignal
): LessonReflectionSignalMeta {
  return SIGNAL_META_BY_ID.get(signal) ?? LESSON_REFLECTION_SIGNALS[0];
}

export function sortSignalsCanonical(
  signals: readonly LessonReflectionSignal[]
): LessonReflectionSignal[] {
  const present = new Set(signals);
  return LESSON_REFLECTION_SIGNALS.filter((meta) => present.has(meta.id)).map((meta) => meta.id);
}

export function isLessonReflectionDraftValid(
  signals: readonly LessonReflectionSignal[],
  notes: string
): boolean {
  return signals.length > 0 || notes.trim().length > 0;
}

export function getTodayIsoDate(): string {
  const now = new Date();
  const year = now.getFullYear();
  const month = String(now.getMonth() + 1).padStart(2, '0');
  const day = String(now.getDate()).padStart(2, '0');
  return `${year}-${month}-${day}`;
}

export function formatShortIsoDate(isoDate: string): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(isoDate);
  if (!match) {
    return isoDate;
  }
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const date = new Date(year, month - 1, day);
  if (Number.isNaN(date.getTime())) {
    return isoDate;
  }
  return date.toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' });
}

export function formatPulseUpdatedLabel(ageDays: number): string {
  if (ageDays <= 0) {
    return 'Updated today';
  }
  if (ageDays === 1) {
    return 'Updated 1 day ago';
  }
  return `Updated ${ageDays} days ago`;
}

export function countWords(text: string): number {
  const trimmed = text.trim();
  if (!trimmed) {
    return 0;
  }
  return trimmed.split(/\s+/).length;
}

export function cohortRelationLabel(relation: LessonReflectionCohortRelation): string | null {
  switch (relation) {
    case 'active_class':
      return 'Active Class';
    case 'archived_class':
      return 'Archived';
    case 'other_active_class':
      return null;
    case 'unlinked':
      return 'Unlinked';
  }
}

export const CLASS_PULSE_SOFT_WORD_LIMIT = 150;
export const CLASS_PULSE_MAX_BODY_CHARS = 4000;
export const CLASS_PULSE_MAX_FOCUS_CHARS = 280;
export const CLASS_PULSE_STALE_DAYS = 21;
export const REFRESH_CLASS_PULSE_PROMPT = 'refresh-class-pulse';
