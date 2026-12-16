import { describe, expect, it } from 'vitest';
import type {
  ActivityFaceSuggestion,
  ActivityReviewQueueItem,
  ClassroomPhoto,
  Student,
} from '$lib/types';
import {
  buildOrderedPendingFaces,
  filterRosterStudents,
  findAdjacentPendingPhotoId,
  planBatchAcceptPhotoFaces,
  resolveNextFocusedFaceId,
} from './faceTaggingShortcuts';

function makeSuggestion(
  faceId: string,
  studentId: string,
  x: number,
  score = 0.9
): ActivityFaceSuggestion {
  return {
    photoId: 'p1',
    faceId,
    faceBox: { x, y: 0.2, w: 0.15, h: 0.2 },
    studentId,
    score,
    margin: 0.4,
  };
}

function makeReview(
  faceId: string,
  x: number,
  candidates: Array<{ studentId: string; score: number }>
): ActivityReviewQueueItem {
  return {
    photoId: 'p1',
    faceId,
    faceBox: { x, y: 0.2, w: 0.15, h: 0.2 },
    candidates,
  };
}

describe('faceTaggingShortcuts', () => {
  it('orders unified suggestions and reviews left-to-right by face center', () => {
    const ordered = buildOrderedPendingFaces(
      [makeSuggestion('sug-right', 's1', 0.7)],
      [
        makeReview('rev-mid', 0.4, [{ studentId: 's2', score: 0.7 }]),
        makeReview('rev-left', 0.1, [{ studentId: 's3', score: 0.72 }]),
      ]
    );
    expect(ordered.map((item) => item.faceId)).toEqual(['rev-left', 'rev-mid', 'sug-right']);
  });

  it('keeps focused face when still present and auto-advances with wrap when resolved', () => {
    const items = buildOrderedPendingFaces(
      [makeSuggestion('f1', 's1', 0.1), makeSuggestion('f2', 's2', 0.4)],
      [makeReview('f3', 0.7, [{ studentId: 's3', score: 0.7 }])]
    );

    expect(resolveNextFocusedFaceId(items, 'f2', 1)).toBe('f2');
    // Resolved f2 (index 1) -> remaining [f1, f3] -> focuses f3 at index 1
    expect(resolveNextFocusedFaceId([items[0], items[2]], 'f2', 1)).toBe('f3');
    // Resolved f3 (index 2) -> remaining [f1, f2] -> wraps 2 % 2 = 0 -> focuses f1
    expect(resolveNextFocusedFaceId([items[0], items[1]], 'f3', 2)).toBe('f1');
    expect(resolveNextFocusedFaceId([], 'f1', 0)).toBeNull();
  });

  it('plans batch accept prioritizing high-confidence chips and skipping duplicate student conflicts', () => {
    const plan = planBatchAcceptPhotoFaces(
      [makeSuggestion('sug-maya', 'maya', 0.1)],
      [
        // Conflicts with maya high-confidence suggestion
        makeReview('rev-dup-maya', 0.3, [
          { studentId: 'maya', score: 0.78 },
          { studentId: 'leo', score: 0.71 },
        ]),
        // Higher score for leo wins over lower-score duplicate leo
        makeReview('rev-leo-high', 0.5, [{ studentId: 'leo', score: 0.76 }]),
        makeReview('rev-leo-low', 0.7, [{ studentId: 'leo', score: 0.65 }]),
      ],
      new Set(['already-tagged'])
    );

    expect(plan.suggestionsToAccept.map((s) => s.faceId)).toEqual(['sug-maya']);
    expect(plan.reviewsToAccept).toEqual([
      {
        review: expect.objectContaining({ faceId: 'rev-leo-high' }),
        studentId: 'leo',
      },
    ]);
    expect(plan.skippedConflicts).toBe(2);
  });

  it('filters roster students by shortName or fullName and finds adjacent pending photos', () => {
    const students = [
      { id: '1', shortName: 'Maya', fullName: 'Maya Chen' },
      { id: '2', shortName: 'Leo', fullName: 'Leo Park' },
      { id: '3', shortName: 'Zoe', fullName: 'Zoe Lin' },
    ] as Student[];

    expect(filterRosterStudents(students, 'park').map((s) => s.id)).toEqual(['2']);
    expect(filterRosterStudents(students, 'MA').map((s) => s.id)).toEqual(['1']);
    expect(filterRosterStudents(students, '   ')).toHaveLength(3);

    const photos = [{ id: 'p1' }, { id: 'p2' }, { id: 'p3' }, { id: 'p4' }] as ClassroomPhoto[];
    const pending = new Set(['p1', 'p4']);
    expect(findAdjacentPendingPhotoId(photos, 0, 1, pending)).toBe('p4');
    expect(findAdjacentPendingPhotoId(photos, 3, -1, pending)).toBe('p1');
    expect(findAdjacentPendingPhotoId(photos, 3, 1, pending)).toBeNull();
  });
});
