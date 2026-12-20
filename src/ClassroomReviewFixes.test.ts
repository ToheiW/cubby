import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { ClassroomStore } from './lib/store/classroom.svelte';
import type { FakeInferredFace } from './test/stdioVaultClient';
import { createTestVault, renderApp } from './test/testVaultHarness';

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

function makeFakeFace(embedding: number[]): FakeInferredFace {
  return {
    faceBox: { x: 0.2, y: 0.2, w: 0.25, h: 0.3 },
    pixelWidth: 160,
    pixelHeight: 160,
    score: 0.95,
    sharpness: 85.0,
    frontal: true,
    landmarks: [
      [0.35, 0.45],
      [0.65, 0.45],
      [0.5, 0.6],
      [0.4, 0.78],
      [0.6, 0.78],
    ],
    embedding,
  };
}

function createClassroomStoreForHarness(
  harness: Awaited<ReturnType<typeof createTestVault>>,
  getVaultGeneration: () => number = () => 1
): ClassroomStore {
  return new ClassroomStore({
    vault: harness.bridge,
    shell: harness.shell,
    getVaultPath: () => harness.vaultInfo!.path,
    getVaultGeneration,
    isClassroomNavActive: () => true,
    syncSnapshot: async () => {},
  });
}

describe('Phase 3 Review Fixes — Svelte Stores & UI Modals (real Rust Vault bridge)', () => {
  it('cross-workflow coordination: ClassroomStore keeps Semesters, Photo Activities, Semester Photo Reports, Storage, and Face References in sync', async () => {
    const harness = await createTestVault({ vaultName: 'ReviewSp6Vault' });

    const cls = await harness.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const student = await harness.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Maya Chen', shortName: 'Maya', faceConsent: true },
    });

    const classroom = createClassroomStoreForHarness(harness);
    await classroom.loadWorkspace();
    await Promise.all([
      classroom.photos.loadOverview(),
      classroom.semesterReports.loadOverview(),
      classroom.storage.loadSummary(),
    ]);

    // 1. Unified Semester CRUD updates single shared Semester state + reports overview + storage summary
    const sem = await classroom.createSemester({
      name: '2026-27 Fall',
      startDate: '2026-09-01',
      endDate: '2027-01-31',
    });
    expect(sem).not.toBeNull();
    expect(classroom.activeSemester?.id).toBe(sem!.id);
    expect(classroom.semesterReports.overview?.activeSemester?.id).toBe(sem!.id);
    expect(classroom.storage.summary?.semesters.some((s) => s.semesterId === sem!.id)).toBe(true);

    await classroom.updateSemester({ id: sem!.id, name: '2026-27 Autumn' });
    expect(classroom.activeSemester?.name).toBe('2026-27 Autumn');
    expect(classroom.semesterReports.overview?.activeSemester?.name).toBe('2026-27 Autumn');

    // 2. Activity creation + photo import + manual tag syncs into Semester Photo Reports
    const act = await classroom.photos.createActivity({
      classId: cls.id,
      semesterId: sem!.id,
      name: 'Leaf Prints',
      activityDate: '2026-10-05',
      category: 'art',
    });
    expect(act).not.toBeNull();

    const imgPath = await harness.createFixtureFile('leaf.jpg', { content: 'leaf-img' });
    const imported = await classroom.photos.importPhotos([imgPath], act!.id);
    const photoId = imported!.imported[0].id;
    await classroom.photos.openActivity(act!.id);
    await classroom.semesterReports.openStudentPicker(student.id);
    expect(
      classroom.semesterReports.pickerDetail?.activities.find((a) => a.activity.id === act!.id)
        ?.taggedPhotoCount
    ).toBe(0);

    const tagged = await classroom.photos.toggleManualTag(photoId, student.id);
    expect(tagged).toBe(true);
    expect(
      classroom.semesterReports.pickerDetail?.activities.find((a) => a.activity.id === act!.id)
        ?.taggedPhotoCount
    ).toBe(1);

    // 3. Starring a report photo refreshes BOTH Semester Photo Reports overview AND open Activity Detail
    const starred = await classroom.semesterReports.toggleReportPhoto(student.id, photoId, false);
    expect(starred).toBe(true);
    expect(classroom.photos.reportSelectionsByPhotoId.get(photoId)?.has(student.id)).toBe(true);
    expect(
      classroom.semesterReports.students
        .find((e) => e.student.id === student.id)
        ?.report.activities.flatMap((a) => a.photoIds)
    ).toEqual([photoId]);

    // 4. Accepting a face chip adds a Reference Gallery entry and refreshes workspace faceRefCountByStudentId
    const faceImgPath = await harness.createFixtureFile('leaf-face.jpg', { content: 'leaf-face' });
    const faceImported = await harness.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [faceImgPath],
      activityId: act!.id,
    });
    const facePhotoId = faceImported.imported[0].id;
    const enrolEmb = basisEmbedding(4);
    const photoEmb = blendedEmbedding(4, 0.85, 5, 0.52);
    await harness.bridge.setFakePhotoFaces({
      photoId: facePhotoId,
      faces: [makeFakeFace(photoEmb)],
    });
    const enrolPath = await harness.createFixtureFile('enrol-maya.jpg', { content: 'enrol-maya' });
    await harness.bridge.setFakeEnrolmentFaces({
      sourcePath: enrolPath,
      faces: [makeFakeFace(enrolEmb)],
    });
    await classroom.commitEnrolmentFaceReference(student.id, enrolPath, 0);
    expect(classroom.faceRefCountByStudentId.get(student.id)).toBe(1);

    await classroom.photos.loadActivityDetail(act!.id);
    await classroom.photos.faceReview.startOrResumeFaceAnalysis(act!.id);
    await waitFor(() => {
      expect(classroom.photos.faceReview.suggestionsByPhotoId.get(facePhotoId)?.[0]).toBeDefined();
    });
    const suggestion = classroom.photos.faceReview.suggestionsByPhotoId.get(facePhotoId)![0];
    expect(await classroom.photos.faceReview.acceptFaceChip(suggestion)).toBe(true);
    await waitFor(() => {
      expect(classroom.faceRefCountByStudentId.get(student.id)).toBe(2);
    });
    expect(
      classroom.semesterReports.pickerDetail?.activities.find((a) => a.activity.id === act!.id)
        ?.taggedPhotoCount
    ).toBe(2);

    // Clearing local face cache refreshes open Activity face state without auto-restarting
    await classroom.storage.clearLocalFaceCache();
    expect(classroom.photos.faceReview.activeFaceJobProgress?.pendingPhotos).toBeGreaterThan(0);

    // 5. Archiving via storage store refreshes shared Semesters, reports overview, and storage summary
    const tempSem = await classroom.createSemester({
      name: 'Temp Sem',
      startDate: '2027-02-01',
      endDate: '2027-06-30',
    });
    expect(tempSem).not.toBeNull();
    await classroom.selectSemester(sem!.id);
    expect(classroom.activeSemester?.id).toBe(sem!.id);

    await classroom.storage.setSemesterArchived(sem!.id, true);
    expect(classroom.semesters.find((s) => s.id === sem!.id)?.archived).toBe(true);
    expect(
      classroom.semesterReports.overview?.semesters.find((s) => s.id === sem!.id)?.archived
    ).toBe(true);

    // 6. Pruning archived semester (keepReportSelections) refreshes open Activity Detail, face refs, reports & storage
    await classroom.selectSemester(sem!.id);
    await classroom.photos.openActivity(act!.id);
    const pruneResult = await classroom.storage.pruneSemesterPhotos(
      sem!.id,
      'keepReportSelections'
    );
    expect(pruneResult?.prunedPhotoCount).toBe(1);
    expect(
      classroom.photos.activeActivityDetail?.photos.find((p) => p.id === facePhotoId)?.fileState
    ).toBe('pruned');
    expect(
      classroom.photos.activeActivityDetail?.photos.find((p) => p.id === photoId)?.fileState
    ).toBe('available');
    expect(classroom.faceRefCountByStudentId.get(student.id)).toBe(1);

    // 7. Deleting an empty semester removes it from shared Semesters and reports overview
    await classroom.deleteSemester(tempSem!.id);
    expect(classroom.semesters.some((s) => s.id === tempSem!.id)).toBe(false);
    expect(
      classroom.semesterReports.overview?.semesters.some((s) => s.id === tempSem!.id)
    ).toBe(false);
  });

  it('ST-5 & inFlightPhotoIds: allows concurrent star toggles for two students on the same group photo and guards stale Vault generation', async () => {
    const harness = await createTestVault({ vaultName: 'ReviewSt5Vault' });

    const cls = await harness.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const sem = await harness.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026-27 Fall', startDate: '2026-09-01', endDate: '2027-01-31' },
    });
    const maya = await harness.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Maya Chen', shortName: 'Maya' },
    });
    const leo = await harness.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Leo Park', shortName: 'Leo' },
    });
    const act = await harness.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Story Circle',
        activityDate: '2026-10-01',
        category: 'english',
      },
    });
    const imgPath = await harness.createFixtureFile('group.jpg', { content: 'group-photo' });
    const imported = await harness.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [imgPath],
      activityId: act.id,
    });
    const photoId = imported.imported[0].id;
    await harness.bridge.mutate({
      op: 'upsertPhotoTag',
      input: { photoId, studentId: maya.id, source: 'manual' },
    });
    await harness.bridge.mutate({
      op: 'upsertPhotoTag',
      input: { photoId, studentId: leo.id, source: 'manual' },
    });

    let generation = 1;
    const classroom = createClassroomStoreForHarness(harness, () => generation);
    await classroom.loadWorkspace();
    await classroom.photos.loadOverview();
    await classroom.photos.openActivity(act.id);
    await classroom.semesterReports.loadOverview();

    // Concurrent toggle for Maya and Leo on the SAME photoId must both succeed and sync to Activity Detail
    const [okMaya, okLeo] = await Promise.all([
      classroom.semesterReports.toggleReportPhoto(maya.id, photoId, false),
      classroom.semesterReports.toggleReportPhoto(leo.id, photoId, false),
    ]);
    expect(okMaya).toBe(true);
    expect(okLeo).toBe(true);
    expect(classroom.photos.reportSelectionsByPhotoId.get(photoId)?.has(maya.id)).toBe(true);
    expect(classroom.photos.reportSelectionsByPhotoId.get(photoId)?.has(leo.id)).toBe(true);

    // If Vault generation changes while pickFolder is open, chooseFolderAndExport aborts cleanly
    let resolveFolder!: (dir: string | null) => void;
    vi.spyOn(harness.shell, 'pickFolder').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveFolder = resolve;
        })
    );
    classroom.semesterReports.openExportModal();
    const exportPromise = classroom.semesterReports.chooseFolderAndExport();
    generation = 2;
    classroom.reset();
    expect(classroom.semesterReports.inFlightPhotoIds.size).toBe(0);
    expect(classroom.semesterReports.isTogglingDone).toBe(false);
    resolveFolder('/tmp/should-not-export');
    const exportRes = await exportPromise;
    expect(exportRes).toBeNull();
    expect(classroom.captureToastMessage).toBeNull();
  });

  it('ST-6: ClassroomStore guards post-picker mutations on Vault switch and prevents stale startOrResumeFaceAnalysis overwriting pause', async () => {
    const harness = await createTestVault({ vaultName: 'ReviewSt6Vault' });

    const cls = await harness.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const sem = await harness.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026-27 Fall', startDate: '2026-09-01', endDate: '2027-01-31' },
    });
    const act = await harness.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Clay Play',
        activityDate: '2026-10-02',
        category: 'art',
      },
    });

    let generation = 1;
    const mutateSpy = vi.spyOn(harness.bridge, 'mutate');
    const classroom = createClassroomStoreForHarness(harness, () => generation);

    await classroom.loadWorkspace();
    await classroom.photos.loadOverview();
    await classroom.photos.openActivity(act.id);

    // Picker resolves AFTER Vault generation advances -> must NOT call vault.mutate
    let resolvePick!: (paths: string[]) => void;
    vi.spyOn(harness.shell, 'pickImageFiles').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolvePick = resolve;
        })
    );
    mutateSpy.mockClear();
    const pickPromise = classroom.photos.pickAndImportPhotos(act.id);
    generation = 2;
    classroom.reset();
    resolvePick(['/tmp/fake.jpg']);
    expect(await pickPromise).toBeNull();
    expect(mutateSpy).not.toHaveBeenCalled();

    // Race: startOrResumeFaceAnalysis resolves AFTER pauseFaceAnalysis -> paused state must win
    generation = 3;
    await classroom.loadWorkspace();
    await classroom.photos.loadOverview();
    await classroom.photos.openActivity(act.id);

    const runningState = await harness.bridge.query({
      op: 'getActivityFaceState',
      activityId: act.id,
    });
    const fakeRunning = {
      ...runningState,
      evaluation: {
        ...runningState.evaluation,
        jobProgress: {
          ...runningState.evaluation.jobProgress,
          job: {
            activityId: act.id,
            status: 'running' as const,
            cursorPhotoId: null,
            message: null,
            updatedAt: '2026-10-02T00:00:00Z',
          },
        },
      },
    };
    const fakePaused = {
      ...runningState,
      evaluation: {
        ...runningState.evaluation,
        jobProgress: {
          ...runningState.evaluation.jobProgress,
          job: {
            activityId: act.id,
            status: 'paused' as const,
            cursorPhotoId: null,
            message: null,
            updatedAt: '2026-10-02T00:00:01Z',
          },
        },
      },
    };

    let resolveStart!: (state: typeof fakeRunning) => void;
    mutateSpy.mockImplementation(((req: { op: string }) => {
      if (req.op === 'startActivityFaceAnalysis') {
        return new Promise<typeof fakeRunning>((resolve) => {
          resolveStart = resolve;
        });
      }
      if (req.op === 'pauseActivityFaceAnalysis') {
        return Promise.resolve(fakePaused);
      }
      return Promise.reject(new Error(`unexpected op ${req.op}`));
    }) as unknown as typeof harness.bridge.mutate);

    const startPromise = classroom.photos.faceReview.startOrResumeFaceAnalysis(act.id);
    const pauseResult = await classroom.photos.faceReview.pauseFaceAnalysis(act.id);
    expect(pauseResult?.evaluation.jobProgress.job?.status).toBe('paused');

    // Now the earlier start resolves late -> must be ignored!
    resolveStart(fakeRunning);
    const startResult = await startPromise;
    expect(startResult).toBeNull();
    expect(
      classroom.photos.faceReview.activityFaceState?.evaluation.jobProgress.job?.status
    ).toBe('paused');
    mutateSpy.mockRestore();
  });

  it('ST-3 & ST-8: Escape dismisses FourthPhotoConfirmModal before Lightbox and dismisses delete confirmation alertdialogs', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ReviewEscapeModalsVault' });

    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const sem = await ctx.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026-27 Fall', startDate: '2026-09-01', endDate: '2027-01-31' },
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
        name: 'Story Circle',
        activityDate: '2026-10-01',
        category: 'english',
      },
    });

    const pPaths = await Promise.all([
      ctx.createFixtureFile('s1.jpg', { content: 's1' }),
      ctx.createFixtureFile('s2.jpg', { content: 's2' }),
      ctx.createFixtureFile('s3.jpg', { content: 's3' }),
      ctx.createFixtureFile('s4.jpg', { content: 's4' }),
    ]);
    const imported = await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: pPaths,
      activityId: act.id,
    });
    const photos = imported.imported;

    // Tag all 4 photos for Maya and select the first 3 for her Semester Report
    for (let i = 0; i < 4; i++) {
      await ctx.bridge.mutate({
        op: 'upsertPhotoTag',
        input: { photoId: photos[i].id, studentId: maya.id, source: 'manual' },
      });
      if (i < 3) {
        await ctx.bridge.mutate({
          op: 'selectPhotoForReport',
          input: { studentId: maya.id, photoId: photos[i].id, confirmFourthPhoto: false },
        });
      }
    }

    // Also import 1 Unassigned photo so we can test Unassigned delete alertdialog Escape
    const uPath = await ctx.createFixtureFile('u1.jpg', { content: 'u1' });
    const uImported = await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [uPath],
      activityId: null,
    });
    const uPhotoId = uImported.imported[0].id;

    // Navigate to Classroom -> Photo Activities -> open Story Circle
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    const header = await screen.findByTestId('classroom-header');
    await user.click(await within(header).findByRole('tab', { name: /photo activities/i }));
    await user.click(await screen.findByTestId(`photo-activity-card-${act.id}`));
    await screen.findByTestId('photo-activity-workspace');

    // ST-8 (PhotoActivityWorkspaceView): open delete activity confirmation alertdialog, press Escape -> closes!
    await user.click(screen.getByTestId('delete-activity-button'));
    expect(await screen.findByRole('alertdialog')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
    });

    // ST-3: open Lightbox on 4th photo -> click ★ Report -> FourthPhotoConfirmModal opens on top!
    const fourthCard = screen.getByTestId(`activity-photo-card-${photos[3].id}`);
    await user.click(within(fourthCard).getAllByRole('button')[0]);
    const lightbox = await screen.findByTestId('classroom-photo-lightbox');
    await user.click(await within(lightbox).findByTestId(`lightbox-report-star-${maya.id}`));
    expect(await screen.findByTestId('fourth-photo-confirm-modal')).toBeInTheDocument();

    // First Escape must close ONLY FourthPhotoConfirmModal, keeping Lightbox open!
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('fourth-photo-confirm-modal')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('classroom-photo-lightbox')).toBeInTheDocument();

    // Second Escape closes Lightbox!
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('classroom-photo-lightbox')).not.toBeInTheDocument();
    });

    // ST-8 (UnassignedPhotosView): navigate back, open Unassigned, select photo, open delete confirm, press Escape -> closes!
    await user.click(screen.getByTestId('back-to-activities-button'));
    await user.click(await screen.findByTestId('unassigned-bucket-banner'));
    await user.click(await screen.findByTestId(`unassigned-photo-card-${uPhotoId}`));
    await user.click(screen.getByTestId('unassigned-delete-selected-button'));
    expect(await screen.findByRole('alertdialog')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
    });
  }, 20_000);

  it('ST-2: StudentFaceEnrolmentCard fetches each enrolment preview only once without O(N^2) re-fetch churn', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ReviewSt2EnrolmentVault' });

    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const maya = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Maya Chen', shortName: 'Maya', faceConsent: true },
    });

    const p1 = await ctx.createFixtureFile('e1.jpg', { content: 'enrol-1' });
    const p2 = await ctx.createFixtureFile('e2.jpg', { content: 'enrol-2' });
    const p3 = await ctx.createFixtureFile('e3.jpg', { content: 'enrol-3' });
    await ctx.bridge.setFakeEnrolmentFaces({
      sourcePath: p1,
      faces: [makeFakeFace(basisEmbedding(0))],
    });
    await ctx.bridge.setFakeEnrolmentFaces({
      sourcePath: p2,
      faces: [makeFakeFace(basisEmbedding(1))],
    });
    await ctx.bridge.setFakeEnrolmentFaces({
      sourcePath: p3,
      faces: [makeFakeFace(basisEmbedding(2))],
    });
    for (const src of [p1, p2, p3]) {
      await ctx.bridge.mutate({
        op: 'addEnrolmentFaceReference',
        input: { studentId: maya.id, sourcePath: src, faceIndex: 0 },
      });
    }

    const previewSpy = vi.spyOn(ctx.shell, 'getFaceEnrolmentPreviewDataUrl');

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    const header = await screen.findByTestId('classroom-header');
    await user.click(await within(header).findByRole('tab', { name: /students/i }));
    await user.click(await screen.findByTestId(`student-row-${maya.id}`));
    await screen.findByTestId('student-face-enrolment-card');

    await waitFor(() => {
      expect(previewSpy.mock.calls.length).toBeGreaterThanOrEqual(3);
    });

    // Give any potential extra reactive effect re-runs a tick to settle
    await new Promise((resolve) => setTimeout(resolve, 60));

    // Exactly 3 calls (1 per enrolment ref), NOT 3 + 2 + 1 = 6!
    expect(previewSpy).toHaveBeenCalledTimes(3);
    previewSpy.mockRestore();
  }, 20_000);
});
