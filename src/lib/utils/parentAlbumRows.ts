import type { ActivityRosterEntry, ClassroomPhoto, PhotoTag, Student } from '$lib/types';

export interface ParentAlbumStudentRow {
  studentId: string;
  student: Student;
  photos: ClassroomPhoto[];
  pickedCount: number;
  isCovered: boolean;
}

export interface ParentAlbumGroupedRows {
  studentRows: ParentAlbumStudentRow[];
  untaggedPhotos: ClassroomPhoto[];
  untaggedStudents: Student[];
}

/**
 * Computes a stable initial ordering of rostered students who have at least one tagged photo
 * in the active Activity: uncovered tagged students first, then covered tagged students,
 * alphabetical by shortName within each group.
 *
 * Freezing this order on entry prevents rows from jumping under the cursor while picking.
 */
export function computeInitialParentRowOrder(
  roster: readonly ActivityRosterEntry[],
  tagsByPhotoId: ReadonlyMap<string, readonly PhotoTag[]>,
  photos: readonly ClassroomPhoto[],
  studentById: ReadonlyMap<string, Student>,
  selectedPhotoIds: ReadonlySet<string>
): string[] {
  const taggedStudentIds = new Set<string>();
  const coveredStudentIds = new Set<string>();

  for (const photo of photos) {
    const tags = tagsByPhotoId.get(photo.id) ?? [];
    const isSelected = selectedPhotoIds.has(photo.id);
    for (const tag of tags) {
      taggedStudentIds.add(tag.studentId);
      if (isSelected) {
        coveredStudentIds.add(tag.studentId);
      }
    }
  }

  const taggedStudents: Student[] = [];
  for (const entry of roster) {
    if (!taggedStudentIds.has(entry.studentId)) {
      continue;
    }
    const student = studentById.get(entry.studentId);
    if (student) {
      taggedStudents.push(student);
    }
  }

  taggedStudents.sort((lhs, rhs) => {
    const lhsCovered = coveredStudentIds.has(lhs.id);
    const rhsCovered = coveredStudentIds.has(rhs.id);
    if (lhsCovered !== rhsCovered) {
      return lhsCovered ? 1 : -1;
    }
    return lhs.shortName.localeCompare(rhs.shortName, undefined, { sensitivity: 'base' });
  });

  return taggedStudents.map((s) => s.id);
}

/**
 * Groups activity photos into per-student rows using a stable `rowOrder`, plus trailing
 * untagged photos and rostered students who have no tagged photos yet.
 */
export function buildParentAlbumGroupedRows(params: {
  photos: readonly ClassroomPhoto[];
  roster: readonly ActivityRosterEntry[];
  tagsByPhotoId: ReadonlyMap<string, readonly PhotoTag[]>;
  studentById: ReadonlyMap<string, Student>;
  selectedPhotoIds: ReadonlySet<string>;
  rowOrder: readonly string[];
  uncoveredOnly?: boolean;
}): ParentAlbumGroupedRows {
  const {
    photos,
    roster,
    tagsByPhotoId,
    studentById,
    selectedPhotoIds,
    rowOrder,
    uncoveredOnly = false,
  } = params;

  const photosByStudent = new Map<string, ClassroomPhoto[]>();
  const untaggedPhotos: ClassroomPhoto[] = [];

  for (const photo of photos) {
    const tags = tagsByPhotoId.get(photo.id) ?? [];
    if (tags.length === 0) {
      untaggedPhotos.push(photo);
      continue;
    }
    const seenStudentIds = new Set<string>();
    for (const tag of tags) {
      if (seenStudentIds.has(tag.studentId)) {
        continue;
      }
      seenStudentIds.add(tag.studentId);
      const list = photosByStudent.get(tag.studentId);
      if (list) {
        list.push(photo);
      } else {
        photosByStudent.set(tag.studentId, [photo]);
      }
    }
  }

  const rosterStudentIds = new Set(roster.map((entry) => entry.studentId));
  const orderedIds: string[] = [];
  const seenOrderIds = new Set<string>();

  for (const id of rowOrder) {
    if (
      !seenOrderIds.has(id) &&
      rosterStudentIds.has(id) &&
      photosByStudent.has(id) &&
      studentById.has(id)
    ) {
      seenOrderIds.add(id);
      orderedIds.push(id);
    }
  }

  for (const entry of roster) {
    const id = entry.studentId;
    if (!seenOrderIds.has(id) && photosByStudent.has(id) && studentById.has(id)) {
      seenOrderIds.add(id);
      orderedIds.push(id);
    }
  }

  const studentRows: ParentAlbumStudentRow[] = [];
  for (const studentId of orderedIds) {
    const student = studentById.get(studentId);
    const studentPhotos = photosByStudent.get(studentId);
    if (!student || !studentPhotos || studentPhotos.length === 0) {
      continue;
    }
    let pickedCount = 0;
    for (const photo of studentPhotos) {
      if (selectedPhotoIds.has(photo.id)) {
        pickedCount += 1;
      }
    }
    const isCovered = pickedCount > 0;
    if (uncoveredOnly && isCovered) {
      continue;
    }
    studentRows.push({
      studentId,
      student,
      photos: studentPhotos,
      pickedCount,
      isCovered,
    });
  }

  const untaggedStudents: Student[] = [];
  for (const entry of roster) {
    if (!photosByStudent.has(entry.studentId)) {
      const student = studentById.get(entry.studentId);
      if (student) {
        untaggedStudents.push(student);
      }
    }
  }

  return {
    studentRows,
    untaggedPhotos,
    untaggedStudents,
  };
}

/**
 * Formats companion student names for a group photo inside a student's row
 * (e.g. "with Leo" or "with Leo +1").
 */
export function formatCompanionNamesLabel(
  tags: readonly PhotoTag[],
  excludingStudentId: string,
  studentById: ReadonlyMap<string, Student>
): string | null {
  const others: string[] = [];
  const seen = new Set<string>([excludingStudentId]);
  for (const tag of tags) {
    if (seen.has(tag.studentId)) {
      continue;
    }
    seen.add(tag.studentId);
    const student = studentById.get(tag.studentId);
    if (student) {
      others.push(student.shortName);
    }
  }
  if (others.length === 0) {
    return null;
  }
  if (others.length === 1) {
    return `with ${others[0]}`;
  }
  return `with ${others[0]} +${others.length - 1}`;
}
