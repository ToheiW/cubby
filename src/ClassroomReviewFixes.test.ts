import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { ClassroomPhotosStore } from './lib/store/classroomPhotos.svelte';
import { SemesterPhotoReportsStore } from './lib/store/semesterPhotoReports.svelte';
import type { FakeInferredFace } from './test/stdioVaultClient';
import { createTestVault, renderApp } from './test/testVaultHarness';

function basisEmbedding(axis: number): number[] {
  const v = new Array<number>(128).fill(0);
  v[axis % 128] = 1.0;
  return v;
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

describe('Phase 3 Review Fixes — Svelte Stores & UI Modals (real Rust Vault bridge)', () => {
  it('SP-6: ClassroomPhotosStore notifies onReportsMayHaveChanged for semester, activity, and tag mutations', async () => {
    const harness = await createTestVault({ vaultName: 'ReviewSp6Vault' });
    const shell = harness.shell;
    const onReportsMayHaveChanged = vi.fn(async () => {});

    const cls = await harness.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const student = await harness.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Maya Chen', shortName: 'Maya' },
    });

    const store = new ClassroomPhotosStore({
      vault: harness.bridge,
      shell,
      getVaultPath: () => harness.vaultInfo!.path,
      getVaultGeneration: () => 1,
      getActiveClassId: () => cls.id,
      notifyToast: () => {},
      onReportsMayHaveChanged,
    });

    const sem = await store.createSemester({
      name: '2026-27 Fall',
      startDate: '2026-09-01',
      endDate: '2027-01-31',
    });
    expect(sem).not.toBeNull();
    expect(onReportsMayHaveChanged).toHaveBeenCalledTimes(1);

    await store.updateSemester({ id: sem!.id, name: '2026-27 Autumn' });
    expect(onReportsMayHaveChanged).toHaveBeenCalledTimes(2);

    const act = await store.createActivity({
      classId: cls.id,
      semesterId: sem!.id,
      name: 'Leaf Prints',
      activityDate: '2026-10-05',
      category: 'art',
    });
    expect(act).not.toBeNull();
    expect(onReportsMayHaveChanged).toHaveBeenCalledTimes(3);

    const imgPath = await harness.createFixtureFile('leaf.jpg', { content: 'leaf-img' });
    const imported = await store.importPhotos([imgPath], act!.id);
    const photoId = imported!.imported[0].id;
    await store.openActivity(act!.id);

    onReportsMayHaveChanged.mockClear();
    const tagged = await store.toggleManualTag(photoId, student.id);
    expect(tagged).toBe(true);
    expect(onReportsMayHaveChanged).toHaveBeenCalledTimes(1);

    await store.setSemesterArchived(sem!.id, true);
    expect(onReportsMayHaveChanged).toHaveBeenCalledTimes(2);

    const emptySem = await store.createSemester({
      name: 'Temp Sem',
      startDate: '2027-02-01',
      endDate: '2027-06-30',
    });
    expect(onReportsMayHaveChanged).toHaveBeenCalledTimes(3);
    await store.deleteSemester(emptySem!.id);
    expect(onReportsMayHaveChanged).toHaveBeenCalledTimes(4);
  });

  it('ST-5 & inFlightPhotoIds: allows concurrent star toggles for two students on the same group photo and guards stale Vault generation', async () => {
    const harness = await createTestVault({ vaultName: 'ReviewSt5Vault' });
    const shell = harness.shell;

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
    const toasts: string[] = [];
    const store = new SemesterPhotoReportsStore({
      vault: harness.bridge,
      shell,
      getVaultPath: () => harness.vaultInfo!.path,
      getVaultGeneration: () => generation,
      getActiveClassId: () => cls.id,
      getActiveActivityId: () => act.id,
      refreshActiveActivityDetail: async () => {},
      refreshSemesters: async () => {},
      notifyToast: (m) => toasts.push(m),
    });

    await store.loadOverview();

    // Concurrent toggle for Maya and Leo on the SAME photoId must both succeed
    const [okMaya, okLeo] = await Promise.all([
      store.toggleReportPhoto(maya.id, photoId, false),
      store.toggleReportPhoto(leo.id, photoId, false),
    ]);
    expect(okMaya).toBe(true);
    expect(okLeo).toBe(true);

    // If Vault generation changes while pickFolder is open, chooseFolderAndExport aborts cleanly
    let resolveFolder!: (dir: string | null) => void;
    vi.spyOn(shell, 'pickFolder').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveFolder = resolve;
        })
    );
    const exportPromise = store.chooseFolderAndExport();
    generation = 2;
    store.reset();
    expect(store.inFlightPhotoIds.size).toBe(0);
    expect(store.isTogglingDone).toBe(false);
    resolveFolder('/tmp/should-not-export');
    const exportRes = await exportPromise;
    expect(exportRes).toBeNull();
    expect(toasts).toHaveLength(0);
  });

  it('ST-6: ClassroomPhotosStore guards post-picker mutations on Vault switch and prevents stale startOrResumeFaceAnalysis overwriting pause', async () => {
    const harness = await createTestVault({ vaultName: 'ReviewSt6Vault' });
    const shell = harness.shell;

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
    const store = new ClassroomPhotosStore({
      vault: harness.bridge,
      shell,
      getVaultPath: () => harness.vaultInfo!.path,
      getVaultGeneration: () => generation,
      getActiveClassId: () => cls.id,
      notifyToast: () => {},
    });

    await store.loadOverview();
    await store.openActivity(act.id);

    // Picker resolves AFTER Vault generation advances -> must NOT call vault.mutate
    let resolvePick!: (paths: string[]) => void;
    vi.spyOn(shell, 'pickImageFiles').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolvePick = resolve;
        })
    );
    mutateSpy.mockClear();
    const pickPromise = store.pickAndImportPhotos(act.id);
    generation = 2;
    store.reset();
    resolvePick(['/tmp/fake.jpg']);
    expect(await pickPromise).toBeNull();
    expect(mutateSpy).not.toHaveBeenCalled();

    // Race: startOrResumeFaceAnalysis resolves AFTER pauseFaceAnalysis -> paused state must win
    generation = 3;
    await store.loadOverview();
    await store.openActivity(act.id);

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

    const startPromise = store.startOrResumeFaceAnalysis(act.id);
    const pauseResult = await store.pauseFaceAnalysis(act.id);
    expect(pauseResult?.evaluation.jobProgress.job?.status).toBe('paused');

    // Now the earlier start resolves late -> must be ignored!
    resolveStart(fakeRunning);
    const startResult = await startPromise;
    expect(startResult).toBeNull();
    expect(store.activityFaceState?.evaluation.jobProgress.job?.status).toBe('paused');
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
