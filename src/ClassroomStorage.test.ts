import fs from 'node:fs';
import path from 'node:path';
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

function makeFakeFace(embedding: number[]): FakeInferredFace {
  return {
    faceBox: { x: 0.2, y: 0.2, w: 0.3, h: 0.3 },
    pixelWidth: 180,
    pixelHeight: 180,
    score: 0.96,
    sharpness: 88,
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

describe('Classroom Storage Panel, Semester Archiving, Export & Prune Modal & Pruned Photo UX', () => {
  it('supports Manage Class -> Semesters Archive/Unarchive & Manage Storage link, Classroom Storage breakdown, Export & Prune (Keep Report Selections + Skip/All), Clear Local Face Cache, and calm Pruned Photo UX', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ClassroomStorageUiVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    // 1. Seed Class, consented Student with enrolment portrait, 2 Semesters, Activities, Photos, Tags, and Report Selection
    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const mia = await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: cls.id,
        fullName: 'Maya Chen',
        shortName: 'Maya',
        faceConsent: true,
      },
    });
    const semFall = await ctx.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026-27 Fall', startDate: '2026-09-01', endDate: '2027-01-31' },
    });
    const semSpring = await ctx.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026-27 Spring', startDate: '2027-02-01', endDate: '2027-06-30' },
    });

    const actFall = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: semFall.id,
        name: 'Autumn Leaves',
        activityDate: '2026-10-12',
        category: 'art',
      },
    });
    const actSpring = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: semSpring.id,
        name: 'Spring Garden',
        activityDate: '2027-03-10',
        category: 'ib',
      },
    });

    const enrolSrc = await ctx.createFixtureFile('storage-enrol/maya.jpg', { sizeBytes: 1200 });
    await ctx.bridge.setFakeEnrolmentFaces({
      sourcePath: enrolSrc,
      imageWidth: 400,
      imageHeight: 400,
      faces: [makeFakeFace(basisEmbedding(0))],
    });
    await ctx.bridge.mutate({
      op: 'addEnrolmentFaceReference',
      input: { studentId: mia.id, sourcePath: enrolSrc },
    });

    const selSrc = await ctx.createFixtureFile('storage-photos/selected.jpg', { sizeBytes: 4096 });
    const unselSrc = await ctx.createFixtureFile('storage-photos/unselected.jpg', {
      sizeBytes: 8192,
    });
    const springSrc = await ctx.createFixtureFile('storage-photos/spring.jpg', { sizeBytes: 5120 });
    const unassSrc = await ctx.createFixtureFile('storage-photos/unassigned.jpg', {
      sizeBytes: 2048,
    });

    const fallImported = await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [selSrc, unselSrc],
      activityId: actFall.id,
    });
    const pSel = fallImported.imported[0];
    const pUnsel = fallImported.imported[1];

    const springImported = await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [springSrc],
      activityId: actSpring.id,
    });
    const pSpring = springImported.imported[0];

    await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [unassSrc],
      activityId: null,
    });

    // Run fake face analysis on Fall first so FaceCache has cached faces, then acceptFaceMatch on pUnsel
    await ctx.bridge.setFakePhotoFaces({
      photoId: pSel.id,
      imageWidth: 800,
      imageHeight: 600,
      faces: [makeFakeFace(basisEmbedding(0))],
    });
    await ctx.bridge.setFakePhotoFaces({
      photoId: pUnsel.id,
      imageWidth: 800,
      imageHeight: 600,
      faces: [makeFakeFace(blendedEmbedding(0, 0.9, 1, 0.44))],
    });
    await ctx.bridge.mutate({
      op: 'startActivityFaceAnalysis',
      activityId: actFall.id,
    });
    await waitFor(async () => {
      const state = await ctx.bridge.query({
        op: 'getActivityFaceState',
        activityId: actFall.id,
      });
      expect(state.evaluation.jobProgress.analysedPhotos).toBe(2);
    });

    // Tag pSel manually, acceptFaceMatch on pUnsel (creates face-chip tag + photo-backed face_reference), and star pSel for Semester Report
    await ctx.bridge.mutate({
      op: 'upsertPhotoTag',
      input: { photoId: pSel.id, studentId: mia.id, source: 'manual' },
    });
    const accepted = await ctx.bridge.mutate({
      op: 'acceptFaceMatch',
      input: {
        photoId: pUnsel.id,
        studentId: mia.id,
        faceBox: { x: 0.2, y: 0.2, w: 0.3, h: 0.3 },
        source: 'face chip',
      },
    });
    expect(accepted.addedReference).not.toBeNull();
    await ctx.bridge.mutate({
      op: 'selectPhotoForReport',
      input: { studentId: mia.id, photoId: pSel.id, confirmFourthPhoto: false },
    });
    await ctx.bridge.mutate({
      op: 'upsertPhotoTag',
      input: { photoId: pSpring.id, studentId: mia.id, source: 'manual' },
    });
    await ctx.bridge.mutate({
      op: 'selectPhotoForReport',
      input: { studentId: mia.id, photoId: pSpring.id, confirmFourthPhoto: false },
    });

    // 2. Navigate to Classroom -> Students -> Manage Class -> Semesters
    await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.keyboard('g');
    await user.keyboard('s');
    await user.click(await screen.findByTestId('manage-class-button'));

    const manageModal = await screen.findByTestId('manage-class-modal');
    await user.click(within(manageModal).getByRole('tab', { name: /^semesters$/i }));
    const semPanel = await within(manageModal).findByTestId('manage-semesters-panel');

    // Archive & Unarchive buttons work on Semesters tab
    const fallRow = await within(semPanel).findByTestId(`semester-item-${semFall.id}`);
    await user.click(within(fallRow).getByRole('button', { name: /^archive$/i }));
    await waitFor(() => {
      expect(within(fallRow).getByText('Archived')).toBeInTheDocument();
      expect(within(fallRow).getByRole('button', { name: /^unarchive$/i })).toBeInTheDocument();
    });

    // Click subtle "Manage Storage…" link -> closes Manage Class and opens Settings -> Classroom Storage
    await user.click(within(semPanel).getByTestId('manage-storage-link'));
    await waitFor(() => {
      expect(screen.queryByTestId('manage-class-modal')).not.toBeInTheDocument();
    });

    const settingsModal = await screen.findByTestId('settings-modal');
    const storagePanel = await within(settingsModal).findByTestId('classroom-storage-panel');

    // Breakdown bar & categories render real Rust bytes
    expect(
      await within(storagePanel).findByTestId('classroom-storage-breakdown-bar')
    ).toBeInTheDocument();
    expect(within(storagePanel).getByTestId('storage-category-unassigned')).toHaveTextContent(
      '1 photo'
    );
    expect(within(storagePanel).getByTestId('storage-category-enrolments')).toBeInTheDocument();
    expect(within(storagePanel).getByTestId('storage-category-face-cache')).toBeInTheDocument();

    // Active Spring semester cannot be pruned; Archived Fall semester CAN be exported & pruned
    const springStorageRow = within(storagePanel).getByTestId(
      `storage-semester-row-${semSpring.id}`
    );
    expect(
      within(springStorageRow).getByTestId(`export-prune-semester-${semSpring.id}`)
    ).toBeDisabled();

    const fallStorageRow = within(storagePanel).getByTestId(`storage-semester-row-${semFall.id}`);
    const pruneBtn = within(fallStorageRow).getByTestId(`export-prune-semester-${semFall.id}`);
    expect(pruneBtn).toBeEnabled();

    // 3. Pressing Escape closes PruneSemesterModal while keeping SettingsModal open
    await user.click(pruneBtn);
    await screen.findByTestId('prune-semester-modal');
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('prune-semester-modal')).not.toBeInTheDocument();
      expect(screen.getByTestId('settings-modal')).toBeInTheDocument();
    });

    // Open 2-step Export & Prune Modal for Fall
    await user.click(pruneBtn);
    const pruneModal = await screen.findByTestId('prune-semester-modal');

    // Step 1: Include Semester Reports checked by default; Export -> Verify files -> Reveal in Finder -> Continue
    const includeReportsCheckbox = within(pruneModal).getByRole('checkbox', {
      name: /include semester reports/i,
    });
    expect(includeReportsCheckbox).toBeChecked();

    const exportDest = path.join(ctx.paths.exportsDir, 'FallArchiveDest');
    fs.mkdirSync(exportDest, { recursive: true });
    ctx.shell.queueFolderResponse(exportDest);

    await user.click(within(pruneModal).getByTestId('export-archive-step1-button'));
    const exportSummary = await within(pruneModal).findByTestId('archive-export-result-banner');
    expect(exportSummary).toHaveTextContent(/2 photos/i);
    expect(
      fs.existsSync(path.join(exportDest, '2026-27 Fall', 'Autumn Leaves', 'selected.jpg'))
    ).toBe(true);
    expect(
      fs.existsSync(path.join(exportDest, '2026-27 Fall', 'Autumn Leaves', 'unselected.jpg'))
    ).toBe(true);
    expect(
      fs.existsSync(
        path.join(
          exportDest,
          '2026-27 Fall',
          'Semester Reports',
          'Maya Chen',
          'Maya Chen Autumn Leaves 1.jpg'
        )
      )
    ).toBe(true);

    await user.click(within(pruneModal).getByTestId('reveal-archive-export-button'));
    expect(ctx.shell.getRevealedPaths()).toContain(path.join(exportDest, '2026-27 Fall'));

    // Advance to Step 2
    await user.click(within(pruneModal).getByTestId('continue-to-prune-step2-button'));

    // Step 2: AllPhotos is default; switch to KeepReportSelections and verify exact face-ref count notice
    const allRadio = within(pruneModal).getByTestId('prune-scope-allPhotos') as HTMLInputElement;
    const keepRadio = within(pruneModal).getByTestId(
      'prune-scope-keepReportSelections'
    ) as HTMLInputElement;
    expect(allRadio.checked).toBe(true);
    expect(within(pruneModal).getByTestId('prune-face-refs-notice')).toHaveTextContent(
      /1 photo-backed face reference/i
    );

    await user.click(keepRadio);
    expect(keepRadio.checked).toBe(true);
    expect(within(pruneModal).getByTestId('prune-face-refs-notice')).toHaveTextContent(
      /1 photo-backed face reference/i
    );

    await user.click(within(pruneModal).getByTestId('confirm-prune-semester-button'));
    await waitFor(() => {
      expect(screen.queryByTestId('prune-semester-modal')).not.toBeInTheDocument();
    });

    // Storage panel updates: Fall now shows 1 on disk, 1 pruned; pUnsel trashed, pSel kept on disk
    await waitFor(() => {
      expect(within(fallStorageRow).getByText(/1 pruned/i)).toBeInTheDocument();
    });
    expect(fs.existsSync(path.join(vaultRoot, pUnsel.relativePath))).toBe(false);
    expect(fs.existsSync(path.join(vaultRoot, pSel.relativePath))).toBe(true);
    expect((await ctx.bridge.trashedPaths()).some((p) => p.endsWith('unselected.jpg'))).toBe(true);

    // 4. Test Skip Export + AllPhotos prune on Spring semester
    await user.click(within(springStorageRow).getByRole('button', { name: /^archive$/i }));
    await waitFor(() => {
      expect(
        within(springStorageRow).getByTestId(`export-prune-semester-${semSpring.id}`)
      ).toBeEnabled();
    });
    await user.click(
      within(springStorageRow).getByTestId(`export-prune-semester-${semSpring.id}`)
    );
    const pruneSpringModal = await screen.findByTestId('prune-semester-modal');
    await user.click(within(pruneSpringModal).getByTestId('skip-export-to-prune-button'));
    await user.click(within(pruneSpringModal).getByTestId('confirm-prune-semester-button'));
    await waitFor(() => {
      expect(screen.queryByTestId('prune-semester-modal')).not.toBeInTheDocument();
      expect(within(springStorageRow).getByText(/1 pruned/i)).toBeInTheDocument();
    });
    expect(fs.existsSync(path.join(vaultRoot, pSpring.relativePath))).toBe(false);

    // 5. Clear Local Face Cache button in Classroom Storage
    const clearCacheBtn = within(storagePanel).getByTestId('clear-local-face-cache-button');
    await waitFor(() => expect(clearCacheBtn).toBeEnabled());
    await user.click(clearCacheBtn);
    await within(storagePanel).findByTestId('clear-face-cache-result-banner');

    // Enrolment portrait and face_consent remain intact in Vault!
    const inspectorAfterClear = await ctx.bridge.query({
      op: 'getStudentInspectorDetail',
      studentId: mia.id,
    });
    expect(inspectorAfterClear.student.faceConsent).toBe(true);
    expect(inspectorAfterClear.faceReferences.some((r) => r.enrolmentRelativePath !== null)).toBe(
      true
    );

    // 6. Keep Fall & Spring ARCHIVED, close Settings, and verify browsing archived pruned semesters directly without unarchiving
    await user.click(within(settingsModal).getByRole('button', { name: /close settings/i }));

    // Open Photo Activities -> switcher shows archived semesters labeled "(Archived)"
    await user.keyboard('g');
    await user.keyboard('p');
    const switcher = await screen.findByTestId('semester-switcher');
    expect(within(switcher).getByRole('option', { name: '2026-27 Fall (Archived)' })).toBeInTheDocument();
    expect(within(switcher).getByRole('option', { name: '2026-27 Spring (Archived)' })).toBeInTheDocument();
    await user.selectOptions(switcher, semFall.id);
    const fallCard = await screen.findByTestId(`photo-activity-card-${actFall.id}`);
    await user.click(fallCard);
    await screen.findByTestId('photo-activity-workspace');

    // Pruned pUnsel card renders calm "Archived externally" badge, filename, confirmed tag, and disabled unstarred report button
    const unselCard = await screen.findByTestId(`activity-photo-card-${pUnsel.id}`);
    expect(within(unselCard).getByTestId(`photo-pruned-badge-${pUnsel.id}`)).toHaveTextContent(
      /archived externally/i
    );
    expect(within(unselCard).getByText('unselected.jpg')).toBeInTheDocument();
    expect(within(unselCard).getByTestId(`photo-tag-pill-${pUnsel.id}-${mia.id}`)).toHaveTextContent(
      'Maya'
    );
    expect(within(unselCard).getByTestId(`card-report-star-${pUnsel.id}`)).toBeDisabled();

    // In Pick for Parents mode (student-grouped rows), pruned pUnsel cannot be picked; available pSel can be picked & copied to clipboard
    await user.click(screen.getByTestId('pick-for-parents-toggle'));
    const miaRow = await screen.findByTestId(`parent-student-row-${mia.id}`);
    const parentUnselTile = within(miaRow).getByTestId(
      `parent-row-photo-tile-${mia.id}-${pUnsel.id}`
    );
    expect(within(parentUnselTile).queryByTestId(`parent-pick-checkbox-${pUnsel.id}`)).toBeNull();
    const parentSelTile = within(miaRow).getByTestId(`parent-row-photo-tile-${mia.id}-${pSel.id}`);
    await user.click(within(parentSelTile).getByRole('button', { name: /Maya: selected\.jpg/i }));
    await user.click(screen.getByTestId('copy-parent-picks-clipboard-button'));
    expect(ctx.shell.getCopiedClassroomPhotoBatches()).toEqual([[pSel.id]]);
    await user.click(screen.getByTestId('pick-for-parents-toggle'));

    // Open Lightbox on pruned photo: shows "Archived externally", tags, disabled star toggle (unstarred + pruned), and disabled "Set as Activity Cover"
    const unselCardAfter = await screen.findByTestId(`activity-photo-card-${pUnsel.id}`);
    await user.click(
      within(unselCardAfter).getByRole('button', { name: /archived externally|unselected\.jpg/i })
    );
    const lightbox = await screen.findByTestId('classroom-photo-lightbox');
    expect(within(lightbox).getByTestId('lightbox-pruned-placeholder')).toHaveTextContent(
      /archived externally/i
    );
    expect(within(lightbox).getByTestId(`lightbox-tag-toggle-${mia.id}`)).toHaveAttribute(
      'aria-pressed',
      'true'
    );
    expect(within(lightbox).getByTestId(`lightbox-report-star-${mia.id}`)).toBeDisabled();
    expect(within(lightbox).getByTestId('lightbox-set-cover-button')).toBeDisabled();
    expect(within(lightbox).queryByTestId('lightbox-face-suggestions')).toBeNull();
    await user.keyboard('{Escape}');

    // Check Spring (100% pruned activity): Pick for Parents is disabled, and pSpring preserves "Archived externally", confirmed tag, and ★ indicator
    await user.click(screen.getByTestId('back-to-activities-button'));
    await user.selectOptions(await screen.findByTestId('semester-switcher'), semSpring.id);
    await user.click(await screen.findByTestId(`photo-activity-card-${actSpring.id}`));
    await screen.findByTestId('photo-activity-workspace');
    expect(screen.getByTestId('pick-for-parents-toggle')).toBeDisabled();
    const springCard = await screen.findByTestId(`activity-photo-card-${pSpring.id}`);
    expect(within(springCard).getByTestId(`photo-pruned-badge-${pSpring.id}`)).toHaveTextContent(
      /archived externally/i
    );
    expect(within(springCard).getByTestId(`photo-tag-pill-${pSpring.id}-${mia.id}`)).toHaveTextContent(
      'Maya'
    );
    expect(within(springCard).getByTestId(`card-report-star-${pSpring.id}`)).toHaveAttribute(
      'aria-pressed',
      'true'
    );
    await user.click(screen.getByTestId('back-to-activities-button'));

    // Switch back to Fall and check Reports -> Semester Photo Picker
    await user.selectOptions(await screen.findByTestId('semester-switcher'), semFall.id);
    const header = await screen.findByTestId('classroom-header');
    await user.click(await within(header).findByRole('tab', { name: /^reports$/i }));
    await screen.findByTestId('classroom-reports-workspace');
    await user.click(screen.getByTestId('reports-subtab-semesterPhoto'));
    await screen.findByTestId('classroom-semester-photo-reports-view');
    const reportSwitcher = await screen.findByTestId('semester-switcher');
    await user.selectOptions(reportSwitcher, semFall.id);
    const mayaReportRow = await screen.findByTestId(`semester-report-student-row-${mia.id}`);
    await user.click(mayaReportRow);

    const picker = await screen.findByTestId('semester-photo-report-picker');
    const unselTile = await within(picker).findByTestId(`picker-photo-tile-${pUnsel.id}`);
    expect(unselTile).toHaveTextContent(/archived externally/i);
    expect(unselTile).toHaveTextContent('unselected.jpg');
    expect(unselTile).toBeDisabled();

    // pSel is still ★ selected in the picker
    const selTile = within(picker).getByTestId(`picker-photo-tile-${pSel.id}`);
    expect(selTile).toHaveAttribute('aria-pressed', 'true');
    expect(within(selTile).getByTestId(`picker-photo-starred-${pSel.id}`)).toBeInTheDocument();

    // Switch Reports to Spring to verify pruned + ★ starred tile renders both "Archived externally" and ★
    await user.click(within(picker).getByTestId('semester-report-back-overview-button'));
    await user.selectOptions(await screen.findByTestId('semester-switcher'), semSpring.id);
    await user.click(await screen.findByTestId(`semester-report-student-row-${mia.id}`));
    const springPicker = await screen.findByTestId('semester-photo-report-picker');
    const springTile = await within(springPicker).findByTestId(`picker-photo-tile-${pSpring.id}`);
    expect(springTile).toHaveTextContent(/archived externally/i);
    expect(within(springTile).getByTestId(`picker-photo-starred-${pSpring.id}`)).toBeInTheDocument();
  });
});
