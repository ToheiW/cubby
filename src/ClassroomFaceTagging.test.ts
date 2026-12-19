import fs from 'node:fs';
import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import type { FakeInferredFace } from './test/stdioVaultClient';
import { renderApp } from './test/testVaultHarness';

function basisEmbedding(axis: number): number[] {
  const v = new Array<number>(128).fill(0);
  v[axis % 128] = 1.0;
  return v;
}

function blendedEmbedding(axisA: number, weightA: number, axisB: number, weightB: number): number[] {
  const v = new Array<number>(128).fill(0);
  v[axisA % 128] += weightA;
  v[axisB % 128] += weightB;
  const norm = Math.hypot(...v);
  return v.map((x) => x / norm);
}

function makeFakeFace(opts: {
  x?: number;
  y?: number;
  w?: number;
  h?: number;
  pixelWidth?: number;
  score?: number;
  sharpness?: number;
  frontal?: boolean;
  embedding: number[];
}): FakeInferredFace {
  const pw = opts.pixelWidth ?? 160;
  return {
    faceBox: {
      x: opts.x ?? 0.2,
      y: opts.y ?? 0.2,
      w: opts.w ?? 0.25,
      h: opts.h ?? 0.3,
    },
    pixelWidth: pw,
    pixelHeight: pw,
    score: opts.score ?? 0.95,
    sharpness: opts.sharpness ?? 85.0,
    frontal: opts.frontal ?? true,
    landmarks: [
      [0.35, 0.45],
      [0.65, 0.45],
      [0.5, 0.6],
      [0.4, 0.78],
      [0.6, 0.78],
    ],
    embedding: opts.embedding,
  };
}

describe('Desktop CoreML Face Analysis, Chips, Review Queue & Student Enrolment', () => {
  it('supports Students status pills, opt-in consent, quality-gated enrolment + multi-face crop picker, individual remove, and permanent-unlink Forget face data bypassing Trash', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'FaceEnrolmentUiVault' });

    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const sem = await ctx.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026–27 Fall', startDate: '2026-09-01', endDate: '2027-01-31' },
    });
    const maya = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Maya Chen', shortName: 'Maya' },
    });
    const act = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Autumn Walk',
        activityDate: '2026-10-12',
        category: 'art',
      },
    });
    const samplePhotoSrc = await ctx.createFixtureFile('enrol-test/walk.jpg', {
      content: 'walk-photo-bytes',
    });
    const imported = await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [samplePhotoSrc],
      activityId: act.id,
    });
    const walkPhoto = imported.imported[0];

    // Give Maya manual photo_count = 2 and a face-bound Photo Tag to verify Forget face data behavior
    await ctx.bridge.mutate({
      op: 'setActivityPhotoCount',
      activityId: act.id,
      studentId: maya.id,
      photoCount: 2,
    });
    await ctx.bridge.mutate({
      op: 'upsertPhotoTag',
      input: {
        photoId: walkPhoto.id,
        studentId: maya.id,
        source: 'face chip',
        faceBox: { x: 0.2, y: 0.2, w: 0.2, h: 0.25 },
      },
    });

    // Navigate to Classroom → Students
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    const header = await screen.findByTestId('classroom-header');
    await user.click(await within(header).findByRole('tab', { name: /students/i }));

    // Initially Consent off
    const statusPill = await screen.findByTestId(`student-face-status-${maya.id}`);
    expect(statusPill).toHaveTextContent('Consent off');

    // Open Student Inspector for Maya
    await user.click(screen.getByTestId(`student-row-${maya.id}`));
    const card = await screen.findByTestId('student-face-enrolment-card');
    const consentToggle = within(card).getByTestId('student-face-consent-toggle');
    expect(consentToggle).toHaveAttribute('aria-checked', 'false');

    // Opt in Maya
    await user.click(consentToggle);
    await waitFor(() => {
      expect(within(card).getByTestId('student-face-consent-toggle')).toHaveAttribute(
        'aria-checked',
        'true'
      );
      expect(within(card).getByTestId('reference-gallery-count')).toHaveTextContent('0 / 20');
      expect(screen.getByTestId(`student-face-status-${maya.id}`)).toHaveTextContent('Enrolled · 0');
    });

    // 1. Quality-gate failure feedback (too blurry < 40.0)
    const blurryPath = await ctx.createFixtureFile('portraits/maya_blurry.jpg', {
      content: 'blurry-jpeg',
    });
    await ctx.bridge.setFakeEnrolmentFaces({
      sourcePath: blurryPath,
      faces: [makeFakeFace({ sharpness: 18.5, embedding: basisEmbedding(0) })],
    });
    ctx.shell.queueImageFileResponse(blurryPath);
    await user.click(within(card).getByTestId('add-enrolment-photo-button'));

    const alert = await within(card).findByTestId('enrolment-feedback-alert');
    expect(alert).toHaveTextContent(/40\.0/);
    expect(within(card).getByTestId('reference-gallery-count')).toHaveTextContent('0 / 20');

    // 2. Multi-face enrolment portrait -> inline crop picker (face 0 too small 60px, face 1 good 180px)
    const multiPath = await ctx.createFixtureFile('portraits/two_kids.jpg', {
      content: 'multi-jpeg',
    });
    await ctx.bridge.setFakeEnrolmentFaces({
      sourcePath: multiPath,
      faces: [
        makeFakeFace({
          x: 0.05,
          y: 0.1,
          w: 0.08,
          h: 0.1,
          pixelWidth: 60,
          embedding: basisEmbedding(4),
        }),
        makeFakeFace({
          x: 0.55,
          y: 0.15,
          w: 0.25,
          h: 0.35,
          pixelWidth: 180,
          embedding: basisEmbedding(0),
        }),
      ],
    });
    ctx.shell.queueImageFileResponse(multiPath);
    await user.click(within(card).getByTestId('add-enrolment-photo-button'));

    const picker = await within(card).findByTestId('enrolment-face-picker');
    expect(within(picker).getByTestId('enrolment-face-option-0')).toHaveTextContent(/80px/);
    expect(within(picker).getByTestId('enrolment-face-option-1')).toHaveTextContent(/Good quality/);
    // Recommended valid face 1 is pre-selected -> commit!
    await user.click(within(picker).getByTestId('confirm-enrolment-face-pick-button'));

    await waitFor(() => {
      expect(within(card).getByTestId('reference-gallery-count')).toHaveTextContent('1 / 20');
      expect(screen.getByTestId(`student-face-status-${maya.id}`)).toHaveTextContent('Enrolled · 1');
    });

    // Verify enrolment card has `Enrolment` badge and file exists inside classroom_photos/enrolments/
    const inspectorDetail = await ctx.bridge.query({
      op: 'getStudentInspectorDetail',
      studentId: maya.id,
    });
    expect(inspectorDetail.faceReferences).toHaveLength(1);
    const ref1 = inspectorDetail.faceReferences[0];
    expect(ref1.enrolmentRelativePath).toContain('classroom_photos/enrolments/');
    const enrolDiskPath = `${ctx.vaultInfo!.path}/${ref1.enrolmentRelativePath}`;
    expect(fs.existsSync(enrolDiskPath)).toBe(true);
    expect(within(card).getByTestId(`face-reference-card-${ref1.id}`)).toHaveTextContent(
      'Enrolment'
    );

    // Individual remove permanently unlinks enrolment file without ever touching TrashAdapter
    await user.click(within(card).getByTestId(`remove-face-reference-${ref1.id}`));
    await waitFor(() => {
      expect(within(card).getByTestId('reference-gallery-count')).toHaveTextContent('0 / 20');
    });
    expect(fs.existsSync(enrolDiskPath)).toBe(false);
    expect(await ctx.trashedPaths()).toHaveLength(0);

    // Re-add enrolment portrait, then test confirmed Forget face data
    const portrait2 = await ctx.createFixtureFile('portraits/maya_clear.jpg', {
      content: 'clear-jpeg',
    });
    await ctx.bridge.setFakeEnrolmentFaces({
      sourcePath: portrait2,
      faces: [makeFakeFace({ pixelWidth: 160, embedding: basisEmbedding(0) })],
    });
    ctx.shell.queueImageFileResponse(portrait2);
    await user.click(within(card).getByTestId('add-enrolment-photo-button'));
    await waitFor(() => {
      expect(within(card).getByTestId('reference-gallery-count')).toHaveTextContent('1 / 20');
    });

    const detailBeforeForget = await ctx.bridge.query({
      op: 'getStudentInspectorDetail',
      studentId: maya.id,
    });
    const enrol2Path = `${ctx.vaultInfo!.path}/${detailBeforeForget.faceReferences[0].enrolmentRelativePath}`;
    expect(fs.existsSync(enrol2Path)).toBe(true);

    await user.click(within(card).getByTestId('forget-face-data-button'));
    const confirmDialog = await screen.findByTestId('forget-face-data-dialog');
    expect(confirmDialog).toHaveTextContent(/permanently unlinked/i);
    expect(confirmDialog).toHaveTextContent(/never moved to macOS Trash/i);
    await user.click(within(confirmDialog).getByTestId('confirm-forget-face-data-button'));

    await waitFor(() => {
      expect(screen.queryByTestId('forget-face-data-dialog')).not.toBeInTheDocument();
      expect(within(card).getByTestId('reference-gallery-count')).toHaveTextContent('0 / 20');
    });

    // Verify permanent unlink (0 Trash!), tag demoted to `was a face tag`, manual count still 2!
    expect(fs.existsSync(enrol2Path)).toBe(false);
    expect(await ctx.trashedPaths()).toHaveLength(0);

    const actAfterForget = await ctx.bridge.query({
      op: 'getPhotoActivityDetail',
      activityId: act.id,
    });
    expect(actAfterForget.tags).toHaveLength(1);
    expect(actAfterForget.tags[0].source).toBe('was a face tag');
    expect(actAfterForget.tags[0].faceBox).toBeNull();
    const mayaRoster = actAfterForget.roster.find((r) => r.studentId === maya.id)!;
    expect(mayaRoster.photoCount).toBe(2);
  });

  it('runs gated background CoreML analysis with unreadable skip, one-tap Name ✓ chips without bumping manual count, auto reference growth, × IoU reject, Review Suggestions (Not listed + Dismiss), Lightbox boxes & post-sync purge', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'FaceActivityUiVault' });

    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Owls', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const sem = await ctx.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026–27 Fall', startDate: '2026-09-01', endDate: '2027-01-31' },
    });
    const maya = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Maya Chen', shortName: 'Maya', faceConsent: true },
    });
    const leo = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Leo Park', shortName: 'Leo', faceConsent: true },
    });
    const zoe = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Zoe Lin', shortName: 'Zoe', faceConsent: false },
    });

    // Enrol Maya (axis 0) and Leo (axis 1)
    const mayaPortrait = await ctx.createFixtureFile('enrol/maya.jpg', { content: 'maya-enrol' });
    await ctx.bridge.setFakeEnrolmentFaces({
      sourcePath: mayaPortrait,
      faces: [makeFakeFace({ embedding: basisEmbedding(0) })],
    });
    await ctx.bridge.mutate({
      op: 'addEnrolmentFaceReference',
      input: { studentId: maya.id, sourcePath: mayaPortrait },
    });

    const leoPortrait = await ctx.createFixtureFile('enrol/leo.jpg', { content: 'leo-enrol' });
    await ctx.bridge.setFakeEnrolmentFaces({
      sourcePath: leoPortrait,
      faces: [makeFakeFace({ embedding: basisEmbedding(1) })],
    });
    await ctx.bridge.mutate({
      op: 'addEnrolmentFaceReference',
      input: { studentId: leo.id, sourcePath: leoPortrait },
    });

    const act = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Clay Sculpting',
        activityDate: '2026-10-15',
        category: 'art',
      },
    });

    // Import 3 photos:
    // - p1: Maya clear match (non-dup blended 0.85 axis 0 + 0.52 axis 2) + borderline face (0.72 axis 0 + 0.69 axis 1)
    // - p2: Leo clear match (for testing × reject) + second borderline face (for testing Dismiss)
    // - p3: Corrupt/unreadable file (skipped with unreadable_reason)
    const p1Src = await ctx.createFixtureFile('clay/p1.jpg', { content: 'clay-1' });
    const p2Src = await ctx.createFixtureFile('clay/p2.jpg', { content: 'clay-2' });
    const p3Src = await ctx.createFixtureFile('clay/p3_bad.jpg', { content: 'bad-jpg' });
    const imported = await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [p1Src, p2Src, p3Src],
      activityId: act.id,
    });
    const p1 = imported.imported.find((p) => p.originalFilename === 'p1.jpg')!;
    const p2 = imported.imported.find((p) => p.originalFilename === 'p2.jpg')!;
    const p3 = imported.imported.find((p) => p.originalFilename === 'p3_bad.jpg')!;

    await ctx.bridge.setFakePhotoFaces({
      photoId: p1.id,
      faces: [
        makeFakeFace({
          x: 0.1,
          y: 0.15,
          w: 0.22,
          h: 0.28,
          score: 0.93,
          sharpness: 75.0,
          embedding: blendedEmbedding(0, 0.85, 2, 0.52),
        }),
        makeFakeFace({
          x: 0.58,
          y: 0.18,
          w: 0.22,
          h: 0.28,
          score: 0.91,
          sharpness: 72.0,
          embedding: blendedEmbedding(0, 0.72, 1, 0.69),
        }),
      ],
    });
    await ctx.bridge.setFakePhotoFaces({
      photoId: p2.id,
      faces: [
        makeFakeFace({
          x: 0.12,
          y: 0.2,
          w: 0.24,
          h: 0.28,
          score: 0.94,
          sharpness: 80.0,
          embedding: basisEmbedding(1),
        }),
        makeFakeFace({
          x: 0.62,
          y: 0.22,
          w: 0.2,
          h: 0.25,
          score: 0.88,
          sharpness: 65.0,
          embedding: blendedEmbedding(0, 0.68, 1, 0.73),
        }),
      ],
    });
    await ctx.bridge.setFakePhotoUnreadable({
      photoId: p3.id,
      code: 'corrupt_image',
      message: 'Truncated JPEG payload',
    });

    // Navigate to Classroom → Photo Activities and open Clay Sculpting
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    const header = await screen.findByTestId('classroom-header');
    await user.click(await within(header).findByRole('tab', { name: /photo activities/i }));
    await user.click(await screen.findByTestId(`photo-activity-card-${act.id}`));
    await screen.findByTestId('photo-activity-workspace');

    // Automatic analysis runs and surfaces Maya ✓ chip on p1, Leo ✓ chip on p2, 1 unreadable badge on p3, and Review Suggestions (2)!
    const mayaChip = await screen.findByTestId(`face-suggestion-chip-${p1.id}-${maya.id}`);
    expect(mayaChip).toHaveTextContent('Maya ✓');
    expect(await screen.findByTestId(`face-suggestion-chip-${p2.id}-${leo.id}`)).toHaveTextContent(
      'Leo ✓'
    );
    expect(await screen.findByTestId('face-analysis-unreadable-badge')).toHaveTextContent(
      '1 unreadable skipped'
    );
    expect(await screen.findByTestId(`photo-unreadable-notice-${p3.id}`)).toBeInTheDocument();
    expect(await screen.findByTestId('review-suggestions-toggle')).toHaveTextContent(
      'Review Suggestions (2)'
    );

    // 1. Accept one-tap `Maya ✓` chip on p1 -> confirmed tag with `face chip` provenance,
    //    manual photo_count stays 0, AND Maya's Reference Gallery auto-grows to 2 (1 Enrolment + 1 From photo)!
    await user.click(mayaChip);
    await waitFor(() => {
      expect(screen.queryByTestId(`face-suggestion-chip-${p1.id}-${maya.id}`)).not.toBeInTheDocument();
      const pill = screen.getByTestId(`photo-tag-pill-${p1.id}-${maya.id}`);
      expect(pill).toHaveTextContent('Maya');
      expect(pill).toHaveAttribute('data-source', 'face chip');
    });
    expect(screen.getByTestId(`roster-photo-count-${maya.id}`)).toHaveTextContent('0');

    const mayaDetailAfterChip = await ctx.bridge.query({
      op: 'getStudentInspectorDetail',
      studentId: maya.id,
    });
    expect(mayaDetailAfterChip.faceReferences).toHaveLength(2);
    expect(mayaDetailAfterChip.faceReferences.some((r) => r.photoId === p1.id)).toBe(true);

    // 2. Open Lightbox on p1 -> verify interactive face bounding boxes (confirmed Maya tag + borderline review box)
    await user.click(
      within(screen.getByTestId(`activity-photo-card-${p1.id}`)).getByRole('button', {
        name: /p1\.jpg/i,
      })
    );
    const lightbox = await screen.findByTestId('classroom-photo-lightbox');
    expect(within(lightbox).getByTestId(`lightbox-face-box-tag-${maya.id}`)).toBeInTheDocument();
    expect(within(lightbox).getByTestId('lightbox-face-suggestions')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('classroom-photo-lightbox')).not.toBeInTheDocument();
    });

    // 3. Reject Leo ✓ chip on p2 via × button -> disappears via IoU face_rejections
    await user.click(screen.getByTestId(`face-suggestion-reject-${p2.id}-${leo.id}`));
    await waitFor(() => {
      expect(screen.queryByTestId(`face-suggestion-chip-${p2.id}-${leo.id}`)).not.toBeInTheDocument();
    });

    // 4. Expand collapsible Review Suggestions bar -> pick `Not listed` → Zoe on first borderline face,
    //    then `Dismiss` on second borderline face!
    await user.click(screen.getByTestId('review-suggestions-toggle'));
    const tray = await screen.findByTestId('review-suggestions-tray');
    expect(within(tray).getByTestId('review-face-crop')).toBeInTheDocument();

    await user.click(within(tray).getByTestId('review-not-listed-button'));
    const notListedPicker = await within(tray).findByTestId('review-not-listed-picker');
    await user.click(within(notListedPicker).getByTestId(`review-not-listed-student-${zoe.id}`));

    // Zoe tagged with `review queue` provenance (manual count still 0!) and Review Suggestions drops to (1)
    await waitFor(() => {
      expect(screen.getByTestId('review-suggestions-toggle')).toHaveTextContent(
        'Review Suggestions (1)'
      );
    });
    expect(screen.getByTestId(`roster-photo-count-${zoe.id}`)).toHaveTextContent('0');

    // Dismiss the remaining borderline face -> Review Suggestions bar vanishes completely!
    await user.click(screen.getByTestId('review-dismiss-button'));
    await waitFor(() => {
      expect(screen.queryByTestId('review-suggestions-bar')).not.toBeInTheDocument();
    });

    // 5. Post-sync FaceCache privacy purge via external consent revocation + vault-changed event!
    await ctx.bridge.revokeStudentFaceConsentExternally(leo.id);
    ctx.shell.emitVaultChanged();

    // Switch to Students tab and verify Leo now displays `Consent off` after live refresh
    await user.click(within(header).getByRole('tab', { name: /students/i }));
    await waitFor(() => {
      expect(screen.getByTestId(`student-face-status-${leo.id}`)).toHaveTextContent('Consent off');
      expect(screen.getByTestId(`student-face-status-${maya.id}`)).toHaveTextContent('Enrolled · 2');
    });
  });

  it('strictly gates analysis when zero rostered students are enrolled, supports Pause/Resume strip, and accepts Review candidate chips without raising manual count', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'FaceGatingAndResumeUiVault' });

    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Foxes', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const sem = await ctx.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026–27 Fall', startDate: '2026-09-01', endDate: '2027-01-31' },
    });
    const maya = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Maya Chen', shortName: 'Maya', faceConsent: false },
    });
    const leo = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Leo Park', shortName: 'Leo', faceConsent: false },
    });
    const act = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Story Circle',
        activityDate: '2026-10-16',
        category: 'english',
      },
    });
    const phSrc = await ctx.createFixtureFile('story/s1.jpg', { content: 'story-1' });
    const imported = await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [phSrc],
      activityId: act.id,
    });
    const s1 = imported.imported[0];

    // Open Story Circle with 0 consented students -> strictly gated, no progress strip!
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    const header = await screen.findByTestId('classroom-header');
    await user.click(await within(header).findByRole('tab', { name: /photo activities/i }));
    await user.click(await screen.findByTestId(`photo-activity-card-${act.id}`));
    await screen.findByTestId('photo-activity-workspace');

    expect(screen.queryByTestId('face-analysis-progress-strip')).not.toBeInTheDocument();
    const initialState = await ctx.bridge.query({
      op: 'getActivityFaceState',
      activityId: act.id,
    });
    expect(initialState.eligibleForAnalysis).toBe(false);
    expect(initialState.evaluation.jobProgress.analysedPhotos).toBe(0);

    // Enrol Maya & Leo, pause the activity job before opening, then verify Pause/Resume strip resumes cleanly
    await ctx.bridge.mutate({ op: 'setStudentFaceConsent', studentId: maya.id, faceConsent: true });
    await ctx.bridge.mutate({ op: 'setStudentFaceConsent', studentId: leo.id, faceConsent: true });
    const mayaPortrait = await ctx.createFixtureFile('story/maya_enrol.jpg', { content: 'm-e' });
    const leoPortrait = await ctx.createFixtureFile('story/leo_enrol.jpg', { content: 'l-e' });
    await ctx.bridge.setFakeEnrolmentFaces({
      sourcePath: mayaPortrait,
      faces: [makeFakeFace({ embedding: basisEmbedding(0) })],
    });
    await ctx.bridge.setFakeEnrolmentFaces({
      sourcePath: leoPortrait,
      faces: [makeFakeFace({ embedding: basisEmbedding(1) })],
    });
    await ctx.bridge.mutate({
      op: 'addEnrolmentFaceReference',
      input: { studentId: maya.id, sourcePath: mayaPortrait },
    });
    await ctx.bridge.mutate({
      op: 'addEnrolmentFaceReference',
      input: { studentId: leo.id, sourcePath: leoPortrait },
    });
    await ctx.bridge.setFakePhotoFaces({
      photoId: s1.id,
      faces: [
        makeFakeFace({
          x: 0.25,
          y: 0.2,
          w: 0.25,
          h: 0.3,
          embedding: blendedEmbedding(0, 0.74, 1, 0.67),
        }),
      ],
    });

    // Pause before reopening -> opening respects Pause and shows the Resume button!
    await ctx.bridge.mutate({ op: 'pauseActivityFaceAnalysis', activityId: act.id });
    await user.click(screen.getByTestId('back-to-activities-button'));
    await user.click(await screen.findByTestId(`photo-activity-card-${act.id}`));

    const strip = await screen.findByTestId('face-analysis-progress-strip');
    expect(strip).toHaveAttribute('data-status', 'paused');
    const resumeBtn = within(strip).getByTestId('resume-face-analysis-button');

    // Click Resume -> runs CoreML and surfaces Review Suggestions (1) with Maya & Leo candidates
    await user.click(resumeBtn);
    const reviewToggle = await screen.findByTestId('review-suggestions-toggle');
    expect(reviewToggle).toHaveTextContent('Review Suggestions (1)');

    // Expand and click Maya candidate chip -> tags Maya with `review queue` provenance, manual count stays 0!
    await user.click(reviewToggle);
    const tray = await screen.findByTestId('review-suggestions-tray');
    await user.click(within(tray).getByTestId(`review-candidate-${maya.id}`));

    await waitFor(() => {
      expect(screen.queryByTestId('review-suggestions-bar')).not.toBeInTheDocument();
      const pill = screen.getByTestId(`photo-tag-pill-${s1.id}-${maya.id}`);
      expect(pill).toHaveAttribute('data-source', 'review queue');
    });
    expect(screen.getByTestId(`roster-photo-count-${maya.id}`)).toHaveTextContent('0');
  });

  it('supports keyboard-driven face tagging in Lightbox (auto-focus, 1/2/3, Tab, Cmd+Enter, N type-to-filter, X, Shift+Arrow) and expanded Review Suggestions bar (1/2/3, Tab, Space, N, X, Esc)', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'FaceKeyboardShortcutsUiVault' });

    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Pandas', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const sem = await ctx.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026–27 Fall', startDate: '2026-09-01', endDate: '2027-01-31' },
    });
    const maya = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Maya Chen', shortName: 'Maya', faceConsent: true },
    });
    const leo = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Leo Park', shortName: 'Leo', faceConsent: true },
    });
    const noah = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Noah Wu', shortName: 'Noah', faceConsent: true },
    });
    const zoe = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Zoe Lin', shortName: 'Zoe', faceConsent: false },
    });

    // Enrol Maya (axis 0), Leo (axis 1), Noah (axis 2)
    for (const [stu, axis, name] of [
      [maya, 0, 'maya'],
      [leo, 1, 'leo'],
      [noah, 2, 'noah'],
    ] as const) {
      const src = await ctx.createFixtureFile(`kbd_enrol/${name}.jpg`, { content: `${name}-kb` });
      await ctx.bridge.setFakeEnrolmentFaces({
        sourcePath: src,
        faces: [makeFakeFace({ embedding: basisEmbedding(axis) })],
      });
      await ctx.bridge.mutate({
        op: 'addEnrolmentFaceReference',
        input: { studentId: stu.id, sourcePath: src },
      });
    }

    const act = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Garden Picnic',
        activityDate: '2026-10-18',
        category: 'ib',
      },
    });

    // 4 photos:
    // - k1: left = Maya high-confidence, mid = borderline (Maya #1, Leo #2), right = borderline (Noah #1, Leo #2)
    // - k2: no faces (tests Shift+Arrow skipping clean photos)
    // - k3: left = Maya high-confidence, right = borderline (Leo #1, Noah #2) -> tests Cmd+Enter batch accept
    // - k4: borderline (Maya #1, Leo #2) + borderline (Leo #1, Noah #2) -> tests Review bar shortcuts
    const k1Src = await ctx.createFixtureFile('picnic/k1.jpg', { content: 'picnic-1' });
    const k2Src = await ctx.createFixtureFile('picnic/k2.jpg', { content: 'picnic-2' });
    const k3Src = await ctx.createFixtureFile('picnic/k3.jpg', { content: 'picnic-3' });
    const k4Src = await ctx.createFixtureFile('picnic/k4.jpg', { content: 'picnic-4' });
    const imported = await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [k1Src, k2Src, k3Src, k4Src],
      activityId: act.id,
    });
    const k1 = imported.imported.find((p) => p.originalFilename === 'k1.jpg')!;
    const k3 = imported.imported.find((p) => p.originalFilename === 'k3.jpg')!;
    const k4 = imported.imported.find((p) => p.originalFilename === 'k4.jpg')!;

    await ctx.bridge.setFakePhotoFaces({
      photoId: k1.id,
      faces: [
        // Intentionally out of left-to-right order to verify visual left-to-right sorting
        makeFakeFace({ x: 0.7, y: 0.2, embedding: blendedEmbedding(2, 0.74, 1, 0.67) }),
        makeFakeFace({ x: 0.08, y: 0.2, embedding: basisEmbedding(0) }),
        makeFakeFace({ x: 0.38, y: 0.2, embedding: blendedEmbedding(1, 0.73, 2, 0.68) }),
      ],
    });
    await ctx.bridge.setFakePhotoFaces({
      photoId: k3.id,
      faces: [
        makeFakeFace({ x: 0.15, y: 0.2, embedding: basisEmbedding(0) }),
        makeFakeFace({ x: 0.6, y: 0.2, embedding: blendedEmbedding(1, 0.75, 0, 0.66) }),
      ],
    });
    await ctx.bridge.setFakePhotoFaces({
      photoId: k4.id,
      faces: [
        makeFakeFace({ x: 0.15, y: 0.2, embedding: blendedEmbedding(0, 0.74, 1, 0.67) }),
        makeFakeFace({ x: 0.6, y: 0.2, embedding: blendedEmbedding(1, 0.74, 2, 0.67) }),
      ],
    });

    // Open Garden Picnic
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    const header = await screen.findByTestId('classroom-header');
    await user.click(await within(header).findByRole('tab', { name: /photo activities/i }));
    await user.click(await screen.findByTestId(`photo-activity-card-${act.id}`));
    await screen.findByTestId('photo-activity-workspace');

    // Wait for analysis to finish and surface suggestions + Review bar
    await screen.findByTestId(`face-suggestion-chip-${k1.id}-${maya.id}`);
    await screen.findByTestId('review-suggestions-toggle');

    // 1. Open Lightbox on k1 -> first pending face (leftmost Maya suggestion) is auto-focused!
    await user.click(
      within(screen.getByTestId(`activity-photo-card-${k1.id}`)).getByRole('button', {
        name: /k1\.jpg/i,
      })
    );
    const lightbox = await screen.findByTestId('classroom-photo-lightbox');
    expect(
      within(lightbox).getByTestId(`lightbox-face-box-suggestion-${maya.id}`)
    ).toHaveAttribute('data-focused', 'true');

    // Press `1` -> accepts Maya suggestion and auto-advances to middle borderline face (Leo/Noah)
    await user.keyboard('1');
    await waitFor(() => {
      expect(within(lightbox).getByTestId(`lightbox-face-box-tag-${maya.id}`)).toBeInTheDocument();
      expect(
        within(lightbox).queryByTestId(`lightbox-face-box-suggestion-${maya.id}`)
      ).not.toBeInTheDocument();
    });

    const middleReviews = within(lightbox).getAllByTestId(/^lightbox-review-item-/);
    expect(middleReviews).toHaveLength(2);
    expect(middleReviews[0]).toHaveAttribute('data-focused', 'true');

    const reviewBoxes = within(lightbox).getAllByTestId(/^lightbox-face-box-review-/);
    expect(reviewBoxes).toHaveLength(2);
    expect(reviewBoxes.map((box) => box.textContent?.trim()).sort()).toEqual(['Leo?', 'Noah?']);

    // Press `Tab` to skip middle face to right face, then `Shift+Tab` back to middle face
    await user.keyboard('{Tab}');
    await waitFor(() => {
      expect(middleReviews[1]).toHaveAttribute('data-focused', 'true');
    });
    await user.keyboard('{Shift>}{Tab}{/Shift}');
    await waitFor(() => {
      expect(middleReviews[0]).toHaveAttribute('data-focused', 'true');
    });

    // Use `N` + type-to-filter `zoe` + `Enter` on middle face -> tags Zoe!
    await user.keyboard('n');
    const searchInput = await within(lightbox).findByTestId(/^lightbox-not-listed-search-/);
    expect(searchInput).toHaveFocus();
    // Hold the face refresh after the tag write. A confirmed tag must not be
    // shown alongside the old keyboard target while shortcuts are still blocked.
    const query = ctx.vault.query;
    let resume!: () => void;
    const gate = new Promise<void>(resolve => { resume = resolve; });
    let refreshing = false;
    ctx.vault.query = async request => {
      if (request.op === 'getActivityFaceState') {
        refreshing = true;
        await gate;
      }
      return query(request);
    };
    try {
      await user.type(searchInput, 'zoe{Enter}');
      await waitFor(() => expect(refreshing).toBe(true));
      expect(within(lightbox).queryByTestId(`lightbox-face-box-tag-${zoe.id}`)).toBeNull();
    } finally {
      ctx.vault.query = query;
      resume();
    }
    await waitFor(() => {
      expect(within(lightbox).getByTestId(`lightbox-face-box-tag-${zoe.id}`)).toBeInTheDocument();
    });

    // Right face is now auto-focused -> press `1` to accept Noah (#1), leaving 0 pending faces & staying on k1!
    await user.keyboard('1');
    await waitFor(() => {
      expect(within(lightbox).getByTestId(`lightbox-face-box-tag-${noah.id}`)).toBeInTheDocument();
      expect(within(lightbox).queryByTestId('lightbox-face-suggestions')).not.toBeInTheDocument();
    });
    expect(within(lightbox).getByRole('heading', { name: 'k1.jpg' })).toBeInTheDocument();

    // Tagging makes k1 sort last in the grid, but must not move the lightbox cursor.
    expect(within(lightbox).getByText('1 / 4')).toBeInTheDocument();

    // 2. Press `Shift+ArrowRight` -> skips clean k2 and jumps straight to k3!
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}');
    await waitFor(() => {
      expect(within(lightbox).getByRole('heading', { name: 'k3.jpg' })).toBeInTheDocument();
    });

    // Press `⌘↵` (`Meta+Enter`) on k3 -> accepts BOTH Maya suggestion and Leo #1 borderline in one batch, staying on k3!
    await user.keyboard('{Meta>}{Enter}{/Meta}');
    await waitFor(() => {
      expect(within(lightbox).getByTestId(`lightbox-face-box-tag-${maya.id}`)).toBeInTheDocument();
      expect(within(lightbox).getByTestId(`lightbox-face-box-tag-${leo.id}`)).toBeInTheDocument();
      expect(within(lightbox).queryByTestId('lightbox-face-suggestions')).not.toBeInTheDocument();
    });
    expect(within(lightbox).getByRole('heading', { name: 'k3.jpg' })).toBeInTheDocument();

    // Close Lightbox with Escape
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('classroom-photo-lightbox')).not.toBeInTheDocument();
    });

    // 3. Review Suggestions bar (k4 has 2 borderline faces): while collapsed, `1` does nothing
    expect(screen.getByTestId('review-suggestions-toggle')).toHaveTextContent(
      'Review Suggestions (2)'
    );
    await user.keyboard('1');
    expect(screen.getByTestId('review-suggestions-toggle')).toHaveTextContent(
      'Review Suggestions (2)'
    );

    // Expand Review bar -> `Tab` cycles index 1/2 -> 2/2, `1` accepts top candidate on 2/2, `Space` opens Lightbox on remaining face!
    await user.click(screen.getByTestId('review-suggestions-toggle'));
    const tray = await screen.findByTestId('review-suggestions-tray');
    expect(tray).toHaveTextContent('1 / 2');

    await user.keyboard('{Tab}');
    await waitFor(() => {
      expect(tray).toHaveTextContent('2 / 2');
    });

    // Press `X` to dismiss face 2/2 -> queue drops to (1)
    await user.keyboard('x');
    await waitFor(() => {
      expect(screen.getByTestId('review-suggestions-toggle')).toHaveTextContent(
        'Review Suggestions (1)'
      );
    });

    // Press `Space` -> opens k4 in Lightbox focused on that remaining borderline face
    await user.keyboard(' ');
    const k4Lightbox = await screen.findByTestId('classroom-photo-lightbox');
    expect(within(k4Lightbox).getByRole('heading', { name: 'k4.jpg' })).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('classroom-photo-lightbox')).not.toBeInTheDocument();
    });

    // Press `Escape` -> collapses Review bar; reopen and press `1` -> tags remaining face on k4!
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('review-suggestions-tray')).not.toBeInTheDocument();
    });
    await user.click(screen.getByTestId('review-suggestions-toggle'));
    await screen.findByTestId('review-suggestions-tray');

    await user.keyboard('1');
    await waitFor(() => {
      expect(screen.queryByTestId('review-suggestions-bar')).not.toBeInTheDocument();
      const k4Card = screen.getByTestId(`activity-photo-card-${k4.id}`);
      const pills = within(k4Card).getAllByTestId(new RegExp(`^photo-tag-pill-${k4.id}-`));
      expect(pills).toHaveLength(1);
      expect(pills[0]).toHaveAttribute('data-source', 'review queue');
    });
  });
});
