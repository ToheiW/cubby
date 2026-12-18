import { describe, expect, it } from 'vitest';
import type { ActivityRosterEntry, ClassroomPhoto, PhotoTag, Student } from '$lib/types';
import {
  buildParentAlbumGroupedRows,
  computeInitialParentRowOrder,
  formatCompanionNamesLabel,
} from './parentAlbumRows';

function makeStudent(id: string, shortName: string, fullName = `${shortName} Smith`): Student {
  return {
    id,
    classId: 'class-1',
    fullName,
    shortName,
    aliases: [],
    pronouns: null,
    avatarColor: 'emerald',
    avatarRelativePath: null,
    avatarSha256: null,
    active: true,
    faceConsent: true,
    createdAt: '2026-01-01T00:00:00Z',
    updatedAt: '2026-01-01T00:00:00Z',
  };
}

function makePhoto(id: string, filename = `${id}.jpg`): ClassroomPhoto {
  return {
    id,
    activityId: 'act-1',
    relativePath: `classroom_photos/photos/${filename}`,
    contentSha256: `sha-${id}`,
    sizeBytes: 100,
    originalFilename: filename,
    capturedAt: null,
    filePruned: false,
    fileState: 'available',
    createdAt: '2026-01-01T00:00:00Z',
    updatedAt: '2026-01-01T00:00:00Z',
  };
}

function makeTag(photoId: string, studentId: string): PhotoTag {
  return {
    photoId,
    studentId,
    faceBox: null,
    source: 'manual',
    createdAt: '2026-01-01T00:00:00Z',
    updatedAt: '2026-01-01T00:00:00Z',
  };
}

function makeRosterEntry(studentId: string, taggedPhotoCount: number): ActivityRosterEntry {
  return {
    activityId: 'act-1',
    studentId,
    photoCount: taggedPhotoCount,
    taggedPhotoCount,
    isPhotographed: taggedPhotoCount > 0,
  };
}

describe('parentAlbumRows', () => {
  const leo = makeStudent('stu-leo', 'Leo', 'Leo Chen');
  const maya = makeStudent('stu-maya', 'Maya', 'Maya Lin');
  const zoe = makeStudent('stu-zoe', 'Zoe', 'Zoe Park');
  const sam = makeStudent('stu-sam', 'Sam', 'Sam Wu');
  const studentById = new Map<string, Student>([
    [leo.id, leo],
    [maya.id, maya],
    [zoe.id, zoe],
    [sam.id, sam],
  ]);

  const pGroup = makePhoto('p-group', 'group.jpg');
  const pZoe = makePhoto('p-zoe', 'zoe.jpg');
  const pScene = makePhoto('p-scene', 'scene.jpg');

  const tagsByPhotoId = new Map<string, PhotoTag[]>([
    [pGroup.id, [makeTag(pGroup.id, maya.id), makeTag(pGroup.id, leo.id)]],
    [pZoe.id, [makeTag(pZoe.id, zoe.id)]],
  ]);

  const roster: ActivityRosterEntry[] = [
    makeRosterEntry(zoe.id, 1),
    makeRosterEntry(maya.id, 1),
    makeRosterEntry(leo.id, 1),
    makeRosterEntry(sam.id, 0),
  ];

  it('orders uncovered tagged students first alphabetically, then covered students', () => {
    const orderAllUncovered = computeInitialParentRowOrder(
      roster,
      tagsByPhotoId,
      [pGroup, pZoe, pScene],
      studentById,
      new Set()
    );
    expect(orderAllUncovered).toEqual([leo.id, maya.id, zoe.id]);

    const orderWithGroupPicked = computeInitialParentRowOrder(
      roster,
      tagsByPhotoId,
      [pGroup, pZoe, pScene],
      studentById,
      new Set([pGroup.id])
    );
    expect(orderWithGroupPicked).toEqual([zoe.id, leo.id, maya.id]);
  });

  it('groups photos per student while keeping row order stable and separating untagged photos and students', () => {
    const rowOrder = [leo.id, maya.id, zoe.id];
    const grouped = buildParentAlbumGroupedRows({
      photos: [pGroup, pZoe, pScene],
      roster,
      tagsByPhotoId,
      studentById,
      selectedPhotoIds: new Set([pGroup.id]),
      rowOrder,
      uncoveredOnly: false,
    });

    // Order stays [Leo, Maya, Zoe] even though Leo and Maya are now covered
    expect(grouped.studentRows.map((r) => r.studentId)).toEqual([leo.id, maya.id, zoe.id]);
    expect(grouped.studentRows[0].isCovered).toBe(true);
    expect(grouped.studentRows[0].pickedCount).toBe(1);
    expect(grouped.studentRows[1].isCovered).toBe(true);
    expect(grouped.studentRows[2].isCovered).toBe(false);
    expect(grouped.untaggedPhotos.map((p) => p.id)).toEqual([pScene.id]);
    expect(grouped.untaggedStudents.map((s) => s.id)).toEqual([sam.id]);
  });

  it('filters to uncovered rows only when uncoveredOnly is enabled', () => {
    const grouped = buildParentAlbumGroupedRows({
      photos: [pGroup, pZoe, pScene],
      roster,
      tagsByPhotoId,
      studentById,
      selectedPhotoIds: new Set([pGroup.id]),
      rowOrder: [leo.id, maya.id, zoe.id],
      uncoveredOnly: true,
    });

    expect(grouped.studentRows.map((r) => r.studentId)).toEqual([zoe.id]);
  });

  it('formats companion student names for group photos', () => {
    expect(
      formatCompanionNamesLabel(
        [makeTag(pGroup.id, maya.id), makeTag(pGroup.id, leo.id)],
        maya.id,
        studentById
      )
    ).toBe('with Leo');

    expect(
      formatCompanionNamesLabel(
        [
          makeTag(pGroup.id, maya.id),
          makeTag(pGroup.id, leo.id),
          makeTag(pGroup.id, zoe.id),
        ],
        maya.id,
        studentById
      )
    ).toBe('with Leo +1');

    expect(
      formatCompanionNamesLabel([makeTag(pZoe.id, zoe.id)], zoe.id, studentById)
    ).toBeNull();
  });
});
