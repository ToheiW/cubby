import type {
  ActivityFaceSuggestion,
  ActivityReviewQueueItem,
  ClassroomPhoto,
  NormalizedFaceBox,
  Student,
} from '$lib/types';

export type PendingFaceItem =
  | {
      kind: 'suggestion';
      faceId: string;
      faceBox: NormalizedFaceBox;
      suggestion: ActivityFaceSuggestion;
    }
  | {
      kind: 'review';
      faceId: string;
      faceBox: NormalizedFaceBox;
      review: ActivityReviewQueueItem;
    };

function faceCenterX(box: NormalizedFaceBox): number {
  return box.x + box.w / 2;
}

function faceCenterY(box: NormalizedFaceBox): number {
  return box.y + box.h / 2;
}

/**
 * Unifies high-confidence Face Suggestions and borderline Review Queue items
 * for a single Classroom Photo into one left-to-right ordered triage queue.
 */
export function buildOrderedPendingFaces(
  suggestions: readonly ActivityFaceSuggestion[],
  reviews: readonly ActivityReviewQueueItem[]
): PendingFaceItem[] {
  const items: PendingFaceItem[] = [
    ...suggestions.map(
      (suggestion): PendingFaceItem => ({
        kind: 'suggestion',
        faceId: suggestion.faceId,
        faceBox: suggestion.faceBox,
        suggestion,
      })
    ),
    ...reviews.map(
      (review): PendingFaceItem => ({
        kind: 'review',
        faceId: review.faceId,
        faceBox: review.faceBox,
        review,
      })
    ),
  ];

  items.sort((a, b) => {
    const dx = faceCenterX(a.faceBox) - faceCenterX(b.faceBox);
    if (Math.abs(dx) > 0.0001) {
      return dx;
    }
    const dy = faceCenterY(a.faceBox) - faceCenterY(b.faceBox);
    if (Math.abs(dy) > 0.0001) {
      return dy;
    }
    return a.faceId.localeCompare(b.faceId);
  });

  return items;
}

/**
 * Resolves which pending face should remain focused after a mutation or refresh.
 * Keeps `previousFaceId` when still present; otherwise advances to the next face
 * in order (wrapping to index 0 when resolving the last item).
 */
export function resolveNextFocusedFaceId(
  pendingFaces: readonly PendingFaceItem[],
  previousFaceId: string | null,
  previousIndex: number
): string | null {
  if (pendingFaces.length === 0) {
    return null;
  }
  if (previousFaceId && pendingFaces.some((item) => item.faceId === previousFaceId)) {
    return previousFaceId;
  }
  if (previousIndex >= 0) {
    return pendingFaces[previousIndex % pendingFaces.length].faceId;
  }
  return pendingFaces[0].faceId;
}

/**
 * Filters rostered students for the `Not listed` type-to-filter picker.
 */
export function filterRosterStudents(students: readonly Student[], query: string): Student[] {
  const trimmed = query.trim().toLowerCase();
  if (!trimmed) {
    return [...students];
  }
  return students.filter(
    (student) =>
      student.shortName.toLowerCase().includes(trimmed) ||
      student.fullName.toLowerCase().includes(trimmed)
  );
}

/**
 * Finds the next or previous photo ID in `photosList` that still has pending faces.
 */
export function findAdjacentPendingPhotoId(
  photosList: readonly ClassroomPhoto[],
  currentPhotoIndex: number,
  direction: -1 | 1,
  pendingPhotoIds: ReadonlySet<string>
): string | null {
  if (currentPhotoIndex < 0 || photosList.length === 0) {
    return null;
  }
  for (let i = currentPhotoIndex + direction; i >= 0 && i < photosList.length; i += direction) {
    if (pendingPhotoIds.has(photosList[i].id)) {
      return photosList[i].id;
    }
  }
  return null;
}

export interface BatchAcceptPhotoFacesPlan {
  suggestionsToAccept: ActivityFaceSuggestion[];
  reviewsToAccept: Array<{ review: ActivityReviewQueueItem; studentId: string }>;
  skippedConflicts: number;
}

/**
 * Plans a safe single-photo `⌘↵` batch accept: accepts all high-confidence
 * Face Suggestions first, then candidate #1 for each borderline face, skipping
 * any face whose target Student is already tagged on this photo.
 */
export function planBatchAcceptPhotoFaces(
  suggestions: readonly ActivityFaceSuggestion[],
  reviews: readonly ActivityReviewQueueItem[],
  existingTaggedStudentIds: ReadonlySet<string>
): BatchAcceptPhotoFacesPlan {
  const claimed = new Set(existingTaggedStudentIds);
  const suggestionsToAccept: ActivityFaceSuggestion[] = [];
  const reviewsToAccept: Array<{ review: ActivityReviewQueueItem; studentId: string }> = [];
  let skippedConflicts = 0;

  for (const suggestion of suggestions) {
    if (claimed.has(suggestion.studentId)) {
      skippedConflicts += 1;
      continue;
    }
    claimed.add(suggestion.studentId);
    suggestionsToAccept.push(suggestion);
  }

  // Prefer higher-confidence top candidates when resolving borderline faces
  const orderedReviews = [...reviews].sort((a, b) => {
    const scoreA = a.candidates[0]?.score ?? -1;
    const scoreB = b.candidates[0]?.score ?? -1;
    return scoreB - scoreA;
  });

  for (const review of orderedReviews) {
    const topCandidate = review.candidates[0];
    if (!topCandidate) {
      continue;
    }
    if (claimed.has(topCandidate.studentId)) {
      skippedConflicts += 1;
      continue;
    }
    claimed.add(topCandidate.studentId);
    reviewsToAccept.push({ review, studentId: topCandidate.studentId });
  }

  return { suggestionsToAccept, reviewsToAccept, skippedConflicts };
}
