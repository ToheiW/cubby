import fs from 'node:fs';
import path from 'node:path';
import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { isSafeClassroomPhotoMediaPath } from './lib/types/classroomCatalog';
import { StdioVaultClient } from './test/stdioVaultClient';
import { renderApp } from './test/testVaultHarness';

describe('Classroom Photo Activities, Semesters, Unassigned Filing & Pick for Parents', () => {
  it('supports zero-Semester setup, quiet single-Semester chrome, Manage Class -> Semesters CRUD with non-empty delete guard, and Vim g p navigation', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'PhotoSemestersUiVault' });

    const createdClass = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: createdClass.id,
        fullName: 'Maya Chen',
        shortName: 'Maya',
      },
    });

    // Navigate via Vim `g p` chord straight to Classroom → Photo Activities
    await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.keyboard('g');
    await user.keyboard('p');

    const firstRunCard = await screen.findByTestId('semester-first-run-card');
    expect(firstRunCard).toBeInTheDocument();

    // Header stays calm: zero Class name clutter
    const header = screen.getByTestId('classroom-header');
    expect(within(header).queryByText(/K2 Bears/i)).not.toBeInTheDocument();
    expect(
      within(header).getByRole('tab', { name: /photo activities/i })
    ).toHaveAttribute('aria-selected', 'true');

    // First-run card pre-fills a smart date-derived Semester name and creates in one click
    const semNameInput = within(firstRunCard).getByLabelText(/semester name/i) as HTMLInputElement;
    expect(semNameInput.value.length).toBeGreaterThan(4);
    await user.clear(semNameInput);
    await user.type(semNameInput, '2026–27 Fall');
    await user.click(within(firstRunCard).getByRole('button', { name: /create semester/i }));

    // With 1 active Semester: no Semester switcher chrome, no Unassigned banner when 0 unassigned
    await waitFor(() => {
      expect(screen.queryByTestId('semester-first-run-card')).not.toBeInTheDocument();
      expect(screen.getByTestId('new-photo-activity-button')).toBeInTheDocument();
    });
    expect(screen.queryByTestId('semester-switcher')).not.toBeInTheDocument();
    expect(screen.queryByTestId('unassigned-bucket-banner')).not.toBeInTheDocument();

    // Create one Photo Activity inside 2026–27 Fall
    await user.click(screen.getByTestId('new-photo-activity-button'));
    const actModal = await screen.findByTestId('photo-activity-form-modal');
    await user.type(within(actModal).getByLabelText(/activity name/i), 'Autumn Walk');
    await user.selectOptions(within(actModal).getByLabelText(/category/i), 'ib');
    await user.click(within(actModal).getByRole('button', { name: /^create activity$/i }));

    // Lands in two-pane workspace; go back to list
    await screen.findByTestId('photo-activity-workspace');
    await user.click(screen.getByTestId('back-to-activities-button'));
    await screen.findByTestId('photo-activities-grid');

    // Open Students -> Manage Class -> Semesters
    await user.click(within(header).getByRole('tab', { name: /students/i }));
    await user.click(await screen.findByTestId('manage-class-button'));
    const modal = await screen.findByTestId('manage-class-modal');
    await user.click(within(modal).getByRole('tab', { name: /^semesters$/i }));

    const semestersPanel = await within(modal).findByTestId('manage-semesters-panel');
    expect(semestersPanel).toHaveTextContent('2026–27 Fall');

    // Attempt to delete Fall while Autumn Walk exists -> refused by Rust validation!
    await user.click(
      within(semestersPanel).getByRole('button', { name: /delete semester 2026–27 fall/i })
    );
    expect(await within(modal).findByRole('alert')).toHaveTextContent(/photo activity/i);

    // Add a second active Semester: 2026–27 Spring
    const newSemInput = within(semestersPanel).getByLabelText(/semester name/i);
    await user.clear(newSemInput);
    await user.type(newSemInput, '2026–27 Spring');
    await user.click(within(semestersPanel).getByRole('button', { name: /add semester/i }));

    await waitFor(() => {
      expect(within(semestersPanel).getByText('2026–27 Spring')).toBeInTheDocument();
    });

    // Close modal -> switch back to Photo Activities -> subtle Semester switcher now appears (>1 active)
    await user.click(within(modal).getByRole('button', { name: /close manage class/i }));
    await user.click(within(header).getByRole('tab', { name: /photo activities/i }));

    const switcher = await screen.findByTestId('semester-switcher');
    expect(switcher).toBeInTheDocument();
    expect(within(switcher).getByRole('option', { name: /manage semesters/i })).toBeInTheDocument();

    // Re-open Manage Semesters from the bottom of the subtle Semester switcher and delete empty Spring
    await user.selectOptions(switcher, '__manage_semesters__');
    const modal2 = await screen.findByTestId('manage-class-modal');
    const panel2 = await within(modal2).findByTestId('manage-semesters-panel');
    await user.click(
      within(panel2).getByRole('button', { name: /delete semester 2026–27 spring/i })
    );
    await waitFor(() => {
      expect(within(panel2).queryByText('2026–27 Spring')).not.toBeInTheDocument();
    });
  });

  it('runs the full two-pane Activity workflow, Lightbox tagging/cover, upward-only Sync count, Unassigned filing, Pick for Parents export + clipboard, and vault-changed refresh', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'PhotoWorkflowUiVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    // Seed Class, Semester, 3 Students, and 1 Activity via real Rust bridge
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
      input: { classId: cls.id, fullName: 'Maya Chen', shortName: 'Maya' },
    });
    const leo = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Leo Park', shortName: 'Leo' },
    });
    const zoe = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Zoe Lin', shortName: 'Zoe' },
    });
    const act = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Leaf Rubbings',
        activityDate: '2026-10-12',
        category: 'art',
      },
    });

    // Create 3 local fixture images (including two with identical filenames in different folders to test copy_into -2 collision!)
    const groupPhotoPath = await ctx.createFixtureFile('batch-a/IMG_001.jpg', {
      content: 'group-photo-maya-leo',
    });
    const zoePhotoPath = await ctx.createFixtureFile('batch-b/IMG_001.jpg', {
      content: 'solo-photo-zoe',
    });
    const extraPhotoPath = await ctx.createFixtureFile('batch-b/classroom_art.png', {
      content: 'extra-art-photo',
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    const header = await screen.findByTestId('classroom-header');
    await user.click(await within(header).findByRole('tab', { name: /photo activities/i }));

    // Open Leaf Rubbings activity
    await user.click(await screen.findByTestId(`photo-activity-card-${act.id}`));
    await screen.findByTestId('photo-activity-workspace');

    // Import 2 photos via file picker and 1 via drag-and-drop FileDropOverlay
    ctx.shell.queueImageFilesResponse([groupPhotoPath, zoePhotoPath]);
    await user.click(screen.getByTestId('import-activity-photos-button'));

    await waitFor(async () => {
      const grid = screen.getByTestId('activity-photo-grid');
      expect(within(grid).getAllByRole('img')).toHaveLength(2);
    });

    ctx.shell.emitFileDrop({ type: 'drop', paths: [extraPhotoPath] });
    await waitFor(() => {
      const grid = screen.getByTestId('activity-photo-grid');
      expect(within(grid).getAllByRole('img')).toHaveLength(3);
    });

    const detailAfterImport = await ctx.bridge.query({
      op: 'getPhotoActivityDetail',
      activityId: act.id,
    });
    expect(detailAfterImport.photos).toHaveLength(3);
    const groupPhoto = detailAfterImport.photos.find((p) => p.sizeBytes === 'group-photo-maya-leo'.length)!;
    const zoePhoto = detailAfterImport.photos.find((p) => p.sizeBytes === 'solo-photo-zoe'.length)!;
    const extraPhoto = detailAfterImport.photos.find((p) => p.originalFilename === 'classroom_art.png')!;

    // Verify safe media URLs (never enrolments)
    expect(isSafeClassroomPhotoMediaPath(groupPhoto.relativePath)).toBe(true);
    expect(isSafeClassroomPhotoMediaPath('classroom_photos/enrolments/f1/face.jpg')).toBe(false);
    expect(isSafeClassroomPhotoMediaPath('classroom_photos/photos/../enrolments/f1/face.jpg')).toBe(false);

    // Open Lightbox on groupPhoto: tag Maya + Leo manually, Set as Cover
    await user.click(
      within(screen.getByTestId(`activity-photo-card-${groupPhoto.id}`)).getByRole('button')
    );
    const lightbox = await screen.findByTestId('classroom-photo-lightbox');
    await user.click(within(lightbox).getByTestId(`lightbox-tag-toggle-${maya.id}`));
    await waitFor(() => {
      expect(within(lightbox).getByTestId(`lightbox-tag-toggle-${maya.id}`)).toHaveAttribute(
        'aria-pressed',
        'true'
      );
    });
    await user.click(within(lightbox).getByTestId(`lightbox-tag-toggle-${leo.id}`));
    await waitFor(() => {
      expect(within(lightbox).getByTestId(`lightbox-tag-toggle-${leo.id}`)).toHaveAttribute(
        'aria-pressed',
        'true'
      );
    });
    await user.click(within(lightbox).getByTestId('lightbox-set-cover-button'));

    // Close lightbox via Escape
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('classroom-photo-lightbox')).not.toBeInTheDocument();
    });

    // Open Lightbox on zoePhoto: tag Zoe
    await user.click(
      within(screen.getByTestId(`activity-photo-card-${zoePhoto.id}`)).getByRole('button')
    );
    const lightbox2 = await screen.findByTestId('classroom-photo-lightbox');
    await user.click(within(lightbox2).getByTestId(`lightbox-tag-toggle-${zoe.id}`));
    await waitFor(() => {
      expect(within(lightbox2).getByTestId(`lightbox-tag-toggle-${zoe.id}`)).toHaveAttribute(
        'aria-pressed',
        'true'
      );
    });
    await user.keyboard('{Escape}');

    // Verify tagging NEVER auto-bumped manual photo_count (all still 0!)
    expect(screen.getByTestId(`roster-photo-count-${maya.id}`)).toHaveTextContent('0');
    expect(screen.getByTestId(`roster-photo-count-${leo.id}`)).toHaveTextContent('0');
    expect(screen.getByTestId(`roster-photo-count-${zoe.id}`)).toHaveTextContent('0');

    // Manual stepper raises Leo to 3; Missing only hides Leo; Sync count ↑ raises Maya & Zoe 0->1 while keeping Leo at 3
    const incLeo = screen.getByRole('button', { name: /increase photo count for leo/i });
    await user.click(incLeo);
    await waitFor(() => expect(screen.getByTestId(`roster-photo-count-${leo.id}`)).toHaveTextContent('1'));
    await user.click(incLeo);
    await waitFor(() => expect(screen.getByTestId(`roster-photo-count-${leo.id}`)).toHaveTextContent('2'));
    await user.click(incLeo);
    await waitFor(() => expect(screen.getByTestId(`roster-photo-count-${leo.id}`)).toHaveTextContent('3'));

    await user.click(screen.getByTestId('roster-missing-only-toggle'));
    expect(screen.queryByTestId(`roster-row-${leo.id}`)).not.toBeInTheDocument();
    expect(screen.getByTestId(`roster-row-${maya.id}`)).toBeInTheDocument();
    await user.click(screen.getByTestId('roster-missing-only-toggle'));

    await user.click(screen.getByTestId('sync-tag-counts-button'));
    await waitFor(() => {
      expect(screen.getByTestId(`roster-photo-count-${maya.id}`)).toHaveTextContent('1');
      expect(screen.getByTestId(`roster-photo-count-${zoe.id}`)).toHaveTextContent('1');
      expect(screen.getByTestId(`roster-photo-count-${leo.id}`)).toHaveTextContent('3');
    });

    // ── Ephemeral "Pick for Parents" single-album selection (student-grouped rows) ──
    await user.click(screen.getByTestId('pick-for-parents-toggle'));
    expect(await screen.findByTestId('parent-picks-coverage-banner')).toHaveTextContent(
      'Album picks: 0 / 3 kids covered'
    );
    expect(await screen.findByTestId('parent-pick-rows-view')).toBeInTheDocument();

    // Each tagged student gets their own horizontal row; group photo shows companion badge
    const mayaRow = screen.getByTestId(`parent-student-row-${maya.id}`);
    const leoRow = screen.getByTestId(`parent-student-row-${leo.id}`);
    const zoeRow = screen.getByTestId(`parent-student-row-${zoe.id}`);
    expect(
      within(mayaRow).getByTestId(`parent-row-companion-badge-${maya.id}-${groupPhoto.id}`)
    ).toHaveTextContent('with Leo');
    expect(
      within(leoRow).getByTestId(`parent-row-companion-badge-${leo.id}-${groupPhoto.id}`)
    ).toHaveTextContent('with Maya');

    // Checking the group photo (Maya + Leo) in Maya's row marks BOTH rows & roster covered immediately
    await user.click(
      within(
        within(mayaRow).getByTestId(`parent-row-photo-tile-${maya.id}-${groupPhoto.id}`)
      ).getByRole('button', {
        name: /Maya: IMG_001\.jpg/i,
      })
    );
    expect(screen.getByTestId('parent-picks-coverage-banner')).toHaveTextContent(
      'Album picks: 2 / 3 kids covered'
    );
    expect(screen.getByTestId(`parent-row-covered-badge-${maya.id}`)).toHaveTextContent('1 picked');
    expect(screen.getByTestId(`parent-row-covered-badge-${leo.id}`)).toHaveTextContent('1 picked');
    expect(screen.getByTestId(`parent-row-need-badge-${zoe.id}`)).toHaveTextContent('Need');
    expect(screen.getByTestId(`roster-covered-badge-${maya.id}`)).toBeInTheDocument();
    expect(screen.getByTestId(`roster-covered-badge-${leo.id}`)).toBeInTheDocument();
    expect(screen.getByTestId(`roster-uncovered-badge-${zoe.id}`)).toBeInTheDocument();

    // Toggling "Need only" hides covered rows (Maya, Leo) and leaves only Zoe's row
    await user.click(screen.getByTestId('parent-need-only-toggle'));
    expect(screen.queryByTestId(`parent-student-row-${maya.id}`)).toBeNull();
    expect(screen.queryByTestId(`parent-student-row-${leo.id}`)).toBeNull();
    expect(screen.getByTestId(`parent-student-row-${zoe.id}`)).toBeInTheDocument();

    // Check Zoe's photo -> 3 / 3 kids covered and "All Tagged Students Covered" card appears!
    await user.click(
      within(
        within(zoeRow).getByTestId(`parent-row-photo-tile-${zoe.id}-${zoePhoto.id}`)
      ).getByRole('button', {
        name: /Zoe: IMG_001\.jpg/i,
      })
    );
    expect(screen.getByTestId('parent-picks-coverage-banner')).toHaveTextContent(
      'Album picks: 3 / 3 kids covered'
    );
    expect(await screen.findByTestId('parent-all-covered-card')).toBeInTheDocument();

    // Clicking "Show All Student Rows" restores all rows
    await user.click(screen.getByTestId('parent-show-all-rows-button'));
    expect(screen.getByTestId(`parent-student-row-${maya.id}`)).toBeInTheDocument();
    expect(screen.getByTestId(`parent-student-row-${zoe.id}`)).toBeInTheDocument();

    // Export Selected to Folder (copy_into with -2 collision suffix) + Reveal in Finder
    const exportDir = path.join(ctx.paths.exportsDir, 'ParentAlbumOut');
    ctx.shell.queueFolderResponse(exportDir);
    await user.click(screen.getByTestId('export-parent-picks-folder-button'));

    const revealBtn = await screen.findByTestId('reveal-parent-export-button');
    expect(fs.existsSync(path.join(exportDir, 'IMG_001.jpg'))).toBe(true);
    expect(fs.existsSync(path.join(exportDir, 'IMG_001-2.jpg'))).toBe(true);

    await user.click(revealBtn);
    expect(ctx.shell.getRevealedPaths()).toHaveLength(1);
    expect(ctx.shell.getRevealedPaths()[0]).toContain('ParentAlbumOut');

    // Copy Files to Clipboard (NSPasteboard command seam)
    await user.click(screen.getByTestId('copy-parent-picks-clipboard-button'));
    await waitFor(() => {
      const batches = ctx.shell.getCopiedClassroomPhotoBatches();
      expect(batches).toHaveLength(1);
      expect(batches[0]).toEqual([groupPhoto.id, zoePhoto.id]);
    });

    // Exit Pick for Parents -> returns to normal grid
    await user.click(screen.getByTestId('pick-for-parents-toggle'));
    expect(await screen.findByTestId('activity-photo-grid')).toBeInTheDocument();

    // Non-destructive Activity Delete -> moves all 3 photos to Unassigned without trashing photo files!
    await user.click(screen.getByTestId('delete-activity-button'));
    const delDialog = await screen.findByRole('alertdialog');
    expect(delDialog).toHaveTextContent(/Unassigned/i);
    await user.click(within(delDialog).getByTestId('confirm-delete-activity-button'));

    // Unassigned (3) banner appears at the top of Photo Activities!
    const unassignedBanner = await screen.findByTestId('unassigned-bucket-banner');
    expect(unassignedBanner).toHaveTextContent('Unassigned (3)');
    // Only the activity cover was trashed, never the 3 photo files
    expect((await ctx.trashedPaths()).length).toBe(1);

    // Open Unassigned bucket: multi-select extraPhoto and Trash it; select remaining 2 and move to a New Activity!
    await user.click(unassignedBanner);
    await screen.findByTestId('unassigned-photos-view');

    await user.click(screen.getByTestId(`unassigned-photo-card-${extraPhoto.id}`));
    await user.click(screen.getByTestId('unassigned-delete-selected-button'));
    const confirmTrash = await screen.findByRole('alertdialog');
    await user.click(within(confirmTrash).getByTestId('confirm-delete-unassigned-button'));

    await waitFor(() => {
      expect(screen.queryByTestId(`unassigned-photo-card-${extraPhoto.id}`)).not.toBeInTheDocument();
    });
    expect((await ctx.trashedPaths()).length).toBe(2);

    // Select remaining 2 and create a New Activity to file them into
    await user.click(screen.getByRole('button', { name: /^select all$/i }));
    await user.click(screen.getByTestId('unassigned-move-to-new-activity-button'));
    const newActModal = await screen.findByTestId('photo-activity-form-modal');
    await user.type(within(newActModal).getByLabelText(/activity name/i), 'Watercolour Collage');
    await user.click(within(newActModal).getByRole('button', { name: /^create activity$/i }));

    // All unassigned filed -> automatically returns to Activities list with zero Unassigned banner
    await waitFor(() => {
      expect(screen.queryByTestId('unassigned-photos-view')).not.toBeInTheDocument();
      expect(screen.queryByTestId('unassigned-bucket-banner')).not.toBeInTheDocument();
      expect(screen.getByText('Watercolour Collage')).toBeInTheDocument();
    });

    // External sync / vault_db_watcher live refresh brings in a newly synced Activity automatically!
    const externalClient = new StdioVaultClient();
    try {
      await externalClient.session({ op: 'openVault', path: vaultRoot });
      await externalClient.mutate({
        op: 'createPhotoActivity',
        input: {
          classId: cls.id,
          semesterId: sem.id,
          name: 'Synced From iPhone',
          activityDate: '2026-10-14',
          category: 'english',
        },
      });
    } finally {
      await externalClient.close();
    }

    ctx.shell.emitVaultChanged();
    expect(await screen.findByText('Synced From iPhone')).toBeInTheDocument();
  });

  it('uses the first available activity photo as cover photo when no explicit cover is chosen, and falls back again when cleared', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'PhotoCoverFallbackUiVault' });

    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const sem = await ctx.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026–27 Fall', startDate: '2026-09-01', endDate: '2027-01-31' },
    });
    const act = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Fruit Tasting',
        activityDate: '2026-12-08',
        category: 'ib',
      },
    });

    const firstPhotoPath = await ctx.createFixtureFile('fruit/first.jpg', {
      content: 'first-fruit-photo',
    });
    const secondPhotoPath = await ctx.createFixtureFile('fruit/second.jpg', {
      content: 'second-fruit-photo',
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    const header = await screen.findByTestId('classroom-header');
    await user.click(await within(header).findByRole('tab', { name: /photo activities/i }));

    // Before any photos exist, the card shows no cover image.
    const emptyCard = await screen.findByTestId(`photo-activity-card-${act.id}`);
    expect(within(emptyCard).queryByRole('img')).not.toBeInTheDocument();

    // Open activity and import two photos (first imported sorts first).
    await user.click(emptyCard);
    await screen.findByTestId('photo-activity-workspace');

    ctx.shell.queueImageFilesResponse([firstPhotoPath]);
    await user.click(screen.getByTestId('import-activity-photos-button'));
    await waitFor(() => {
      expect(within(screen.getByTestId('activity-photo-grid')).getAllByRole('img')).toHaveLength(1);
    });

    ctx.shell.queueImageFilesResponse([secondPhotoPath]);
    await user.click(screen.getByTestId('import-activity-photos-button'));
    await waitFor(() => {
      expect(within(screen.getByTestId('activity-photo-grid')).getAllByRole('img')).toHaveLength(2);
    });

    const detail = await ctx.bridge.query({
      op: 'getPhotoActivityDetail',
      activityId: act.id,
    });
    expect(detail.photos).toHaveLength(2);
    const firstPhoto = detail.photos[0];
    const secondPhoto = detail.photos[1];

    // Edit Activity modal previews the first photo as fallback without showing Clear.
    await user.click(screen.getByTestId('edit-activity-button'));
    const editModal = await screen.findByTestId('photo-activity-form-modal');
    const modalPreview = within(editModal).getByRole('img', { name: /fruit tasting cover/i });
    expect(decodeURIComponent(modalPreview.getAttribute('src') ?? '')).toContain(
      firstPhoto.relativePath
    );
    expect(within(editModal).getByRole('button', { name: /choose cover/i })).toBeInTheDocument();
    expect(within(editModal).queryByRole('button', { name: /^clear$/i })).not.toBeInTheDocument();
    await user.click(within(editModal).getByRole('button', { name: /cancel/i }));

    // Returning to Photo Activities grid shows the first photo as the card cover.
    await user.click(screen.getByTestId('back-to-activities-button'));
    const cardWithFallback = await screen.findByTestId(`photo-activity-card-${act.id}`);
    const fallbackImg = within(cardWithFallback).getByRole('img', { name: /fruit tasting cover/i });
    expect(decodeURIComponent(fallbackImg.getAttribute('src') ?? '')).toContain(
      firstPhoto.relativePath
    );

    // Explicitly setting the second photo as cover overrides the fallback on the card.
    await user.click(cardWithFallback);
    await screen.findByTestId('photo-activity-workspace');
    await user.click(
      within(screen.getByTestId(`activity-photo-card-${secondPhoto.id}`)).getByRole('button')
    );
    const lightbox = await screen.findByTestId('classroom-photo-lightbox');
    await user.click(within(lightbox).getByTestId('lightbox-set-cover-button'));
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('classroom-photo-lightbox')).not.toBeInTheDocument();
    });

    await user.click(screen.getByTestId('back-to-activities-button'));
    const cardWithExplicit = await screen.findByTestId(`photo-activity-card-${act.id}`);
    const explicitImg = within(cardWithExplicit).getByRole('img', { name: /fruit tasting cover/i });
    expect(decodeURIComponent(explicitImg.getAttribute('src') ?? '')).toContain(
      'classroom_photos/covers/'
    );

    // Clearing the explicit cover in Edit Activity returns to the first photo fallback.
    await user.click(cardWithExplicit);
    await screen.findByTestId('photo-activity-workspace');
    await user.click(screen.getByTestId('edit-activity-button'));
    const editModalWithCover = await screen.findByTestId('photo-activity-form-modal');
    expect(
      within(editModalWithCover).getByRole('button', { name: /replace cover/i })
    ).toBeInTheDocument();
    await user.click(within(editModalWithCover).getByRole('button', { name: /^clear$/i }));

    await waitFor(() => {
      expect(
        within(editModalWithCover).queryByRole('button', { name: /^clear$/i })
      ).not.toBeInTheDocument();
      const revertedPreview = within(editModalWithCover).getByRole('img', {
        name: /fruit tasting cover/i,
      });
      expect(decodeURIComponent(revertedPreview.getAttribute('src') ?? '')).toContain(
        firstPhoto.relativePath
      );
    });
    await user.click(within(editModalWithCover).getByRole('button', { name: /cancel/i }));

    await user.click(screen.getByTestId('back-to-activities-button'));
    const cardAfterClear = await screen.findByTestId(`photo-activity-card-${act.id}`);
    const revertedImg = within(cardAfterClear).getByRole('img', { name: /fruit tasting cover/i });
    expect(decodeURIComponent(revertedImg.getAttribute('src') ?? '')).toContain(
      firstPhoto.relativePath
    );
  });

  it('prevents duplicate photos when importing or moving into the same activity while allowing other activities', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'PhotoDuplicatePreventionUiVault' });

    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const sem = await ctx.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026–27 Fall', startDate: '2026-09-01', endDate: '2027-01-31' },
    });
    const actA = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Leaf Prints',
        activityDate: '2026-10-08',
        category: 'art',
      },
    });
    const actB = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Story Circle',
        activityDate: '2026-10-09',
        category: 'english',
      },
    });

    const p1 = await ctx.createFixtureFile('dups/leaf_a.jpg', { content: 'identical-leaf-bytes' });
    const p1Copy = await ctx.createFixtureFile('dups/leaf_a_copy.jpg', {
      content: 'identical-leaf-bytes',
    });
    const p2 = await ctx.createFixtureFile('dups/leaf_b.jpg', { content: 'unique-leaf-bytes' });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    const header = await screen.findByTestId('classroom-header');
    await user.click(await within(header).findByRole('tab', { name: /photo activities/i }));

    // Open Leaf Prints and import p1 + p1Copy + p2 in one batch: only 2 unique photos imported.
    await user.click(await screen.findByTestId(`photo-activity-card-${actA.id}`));
    await screen.findByTestId('photo-activity-workspace');
    ctx.shell.queueImageFilesResponse([p1, p1Copy, p2]);
    await user.click(screen.getByTestId('import-activity-photos-button'));

    await waitFor(() => {
      expect(within(screen.getByTestId('activity-photo-grid')).getAllByRole('img')).toHaveLength(2);
    });
    expect(await screen.findByText(/Imported 2 photos \(1 duplicate skipped\)\./i)).toBeInTheDocument();

    // Re-importing p1 into Leaf Prints skips it cleanly without adding a 3rd photo.
    ctx.shell.queueImageFilesResponse([p1]);
    await user.click(screen.getByTestId('import-activity-photos-button'));
    expect(
      await screen.findByText(/Skipped 1 duplicate photo already in this activity\./i)
    ).toBeInTheDocument();
    expect(within(screen.getByTestId('activity-photo-grid')).getAllByRole('img')).toHaveLength(2);

    // Same photo IS allowed in a different activity (Story Circle) and in Unassigned,
    // and moving an identical Unassigned photo into Leaf Prints is skipped.
    const actBImport = await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [p1],
      activityId: actB.id,
    });
    expect(actBImport.imported).toHaveLength(1);

    const unassignedImport = await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [p1],
      activityId: null,
    });
    expect(unassignedImport.imported).toHaveLength(1);

    const moveRes = await ctx.bridge.mutate({
      op: 'moveClassroomPhotos',
      photoIds: [unassignedImport.imported[0].id],
      destinationActivityId: actA.id,
    });
    expect(moveRes).toHaveLength(1);
    expect(moveRes[0].skippedAsDuplicate).toBe(true);
    expect(moveRes[0].photo.activityId).toBeNull();
  });

  it('surfaces untagged photos at the top of the Activity grid and Pick for Parents view with banner, filter, and review launcher', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'PhotoUntaggedTopVault' });

    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const maya = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Maya Lin', shortName: 'Maya', avatarColor: 'emerald' },
    });
    const sem = await ctx.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026–27 Fall', startDate: '2026-09-01', endDate: '2027-01-31' },
    });
    const act = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Garden Walk',
        activityDate: '2026-10-12',
        category: 'ib',
      },
    });

    const taggedFile = await ctx.createFixtureFile('untagged-top/tagged.jpg', {
      content: 'tagged-photo-bytes',
    });
    const untaggedFile = await ctx.createFixtureFile('untagged-top/missed.jpg', {
      content: 'missed-photo-bytes',
    });
    const imported = await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [taggedFile, untaggedFile],
      activityId: act.id,
    });
    const taggedPhoto = imported.imported.find((p) => p.originalFilename === 'tagged.jpg')!;
    const untaggedPhoto = imported.imported.find((p) => p.originalFilename === 'missed.jpg')!;

    await ctx.bridge.mutate({
      op: 'upsertPhotoTag',
      input: {
        photoId: taggedPhoto.id,
        studentId: maya.id,
        source: 'manual',
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    const header = await screen.findByTestId('classroom-header');
    await user.click(await within(header).findByRole('tab', { name: /photo activities/i }));
    await user.click(await screen.findByTestId(`photo-activity-card-${act.id}`));
    await screen.findByTestId('photo-activity-workspace');

    // Untagged banner is shown at the top and untagged photo is sorted first in the grid
    const banner = await screen.findByTestId('untagged-photos-banner');
    expect(banner).toHaveTextContent(/Tag 1 untagged photo/i);
    expect(screen.getByTestId(`photo-untagged-badge-${untaggedPhoto.id}`)).toHaveTextContent(
      'Untagged'
    );
    expect(screen.queryByTestId(`photo-untagged-badge-${taggedPhoto.id}`)).toBeNull();

    const grid = screen.getByTestId('activity-photo-grid');
    const cardTestIds = Array.from(grid.children).map((el) => el.getAttribute('data-testid'));
    expect(cardTestIds).toEqual([
      `activity-photo-card-${untaggedPhoto.id}`,
      `activity-photo-card-${taggedPhoto.id}`,
    ]);

    // "Untagged only" filters down to just the untagged photo
    await user.click(screen.getByTestId('untagged-only-filter-toggle'));
    expect(within(screen.getByTestId('activity-photo-grid')).getAllByRole('img')).toHaveLength(1);
    expect(screen.getByTestId(`activity-photo-card-${untaggedPhoto.id}`)).toBeInTheDocument();
    expect(screen.queryByTestId(`activity-photo-card-${taggedPhoto.id}`)).toBeNull();

    // "Review" opens the lightbox directly on the untagged photo
    await user.click(screen.getByTestId('review-untagged-photos-button'));
    const lightbox = await screen.findByTestId('classroom-photo-lightbox');
    expect(lightbox).toHaveTextContent('missed.jpg');
    await user.keyboard('{Escape}');

    // In Pick for Parents mode, the Untagged Photos row appears at the top above student rows
    await user.click(screen.getByTestId('pick-for-parents-toggle'));
    const rowsView = await screen.findByTestId('parent-pick-rows-view');
    const rowTestIds = Array.from(rowsView.children).map((el) => el.getAttribute('data-testid'));
    expect(rowTestIds[0]).toBe('parent-untagged-photos-row');
    expect(rowTestIds[1]).toBe(`parent-student-row-${maya.id}`);
  });
});
