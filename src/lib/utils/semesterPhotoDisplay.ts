import type { PhotoReportStatus } from '$lib/types';

export function statusBadgeLabel(status: PhotoReportStatus): string {
  switch (status) {
    case 'done':
      return 'Done ✓';
    case 'ready':
      return 'Ready';
    case 'notReady':
      return 'Needs changes';
  }
}

export function statusBadgeClasses(status: PhotoReportStatus): string {
  switch (status) {
    case 'done':
      return 'bg-emerald-100 text-emerald-800';
    case 'ready':
      return 'bg-sky-100 text-sky-800';
    case 'notReady':
      return 'bg-amber-100 text-amber-800';
  }
}
