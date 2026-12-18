import fs from 'node:fs';
import path from 'node:path';
import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { renderApp } from './test/testVaultHarness';

async function openSemesterPhotoReports(user: ReturnType<typeof userEvent.setup>) {
  const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
  await user.click(within(nav).getByRole('button', { name: /classroom/i }));
  const header = await screen.findByTestId('classroom-header');
  const reportsTab = await within(header).findByRole('tab', { name: /^reports$/i });
  await user.click(reportsTab);
  await screen.findByTestId('classroom-reports-workspace');
  await user.click(screen.getByTestId('reports-subtab-semesterPhoto'));
  return screen.findByTestId('classroom-semester-photo-reports-view');
}

describe('Classroom → Reports → Semester Photo Studio & Export (real Rust stdio bridge)', () => {
  it('supports zero-Semester setup, overview stats, Used activities, primary and extra status filters, Cmd+F/Esc search, dismissible notices, and vault-changed refresh', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'SemesterReportsOverviewVault' });

    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const amy = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Amy Chen', shortName: 'Amy' },
    });
    const ben = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Ben Park', shortName: 'Ben' },
    });
    const cara = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Cara Lin', shortName: 'Cara' },
    });

    // Navigate to Classroom -> Reports -> Semester Photo (starts with 0 Semesters)
    await openSemesterPhotoReports(user);
    const firstRunCard = await screen.findByTestId('semester-first-run-card');
    const semInput = within(firstRunCard).getByLabelText(/semester name/i);
    await user.clear(semInput);
    await user.type(semInput, '2026–27 Fall');
    await user.click(within(firstRunCard).getByRole('button', { name: /create semester/i }));

    await screen.findByTestId('semester-photo-reports-stats');
    expect(screen.queryByTestId('semester-switcher')).not.toBeInTheDocument();

    // Seed activities, photos, tags, selections, and Done state via real bridge
    const semesters = await ctx.bridge.query({ op: 'listSemesters', includeArchived: false });
    const sem = semesters[0];
    const eng = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Story Circle',
        activityDate: '2026-10-01',
        category: 'english',
      },
    });
    const ib = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Leaf Walk',
        activityDate: '2026-10-04',
        category: 'ib',
      },
    });
    const art = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Clay Pots',
        activityDate: '2026-10-08',
        category: 'art',
      },
    });

    const pE1 = await ctx.createFixtureFile('e1.jpg', { content: 'e1' });
    const pE2 = await ctx.createFixtureFile('e2.jpg', { content: 'e2' });
    const pI1 = await ctx.createFixtureFile('i1.jpg', { content: 'i1' });
    const pI2 = await ctx.createFixtureFile('i2.jpg', { content: 'i2' });
    const pA1 = await ctx.createFixtureFile('a1.jpg', { content: 'a1' });
    const pA2 = await ctx.createFixtureFile('a2.jpg', { content: 'a2' });

    const engPhotos = (
      await ctx.bridge.mutate({
        op: 'importClassroomPhotos',
        sourcePaths: [pE1, pE2],
        activityId: eng.id,
      })
    ).imported;
    const ibPhotos = (
      await ctx.bridge.mutate({
        op: 'importClassroomPhotos',
        sourcePaths: [pI1, pI2],
        activityId: ib.id,
      })
    ).imported;
    const artPhotos = (
      await ctx.bridge.mutate({
        op: 'importClassroomPhotos',
        sourcePaths: [pA1, pA2],
        activityId: art.id,
      })
    ).imported;

    // Tag Amy in English + IB, Ben in IB + Art, Cara in English
    for (const photo of [...engPhotos, ...ibPhotos]) {
      await ctx.bridge.mutate({
        op: 'upsertPhotoTag',
        input: { photoId: photo.id, studentId: amy.id, source: 'manual' },
      });
    }
    for (const photo of [...ibPhotos, ...artPhotos]) {
      await ctx.bridge.mutate({
        op: 'upsertPhotoTag',
        input: { photoId: photo.id, studentId: ben.id, source: 'manual' },
      });
    }
    await ctx.bridge.mutate({
      op: 'upsertPhotoTag',
      input: { photoId: engPhotos[0].id, studentId: cara.id, source: 'manual' },
    });

    // Amy: Done (2 English + 2 IB)
    for (const photo of [...engPhotos, ...ibPhotos]) {
      await ctx.bridge.mutate({
        op: 'selectPhotoForReport',
        input: { studentId: amy.id, photoId: photo.id },
      });
    }
    await ctx.bridge.mutate({
      op: 'setPhotoReportDone',
      studentId: amy.id,
      semesterId: sem.id,
      done: true,
    });

    // Ben: Ready, not Done (2 IB + 2 Art)
    for (const photo of [...ibPhotos, ...artPhotos]) {
      await ctx.bridge.mutate({
        op: 'selectPhotoForReport',
        input: { studentId: ben.id, photoId: photo.id },
      });
    }

    // Cara: Not Ready + With one photo (1 English)
    await ctx.bridge.mutate({
      op: 'selectPhotoForReport',
      input: { studentId: cara.id, photoId: engPhotos[0].id },
    });

    // Simulate external vault-changed refresh
    ctx.shell.emitVaultChanged();

    await waitFor(() => {
      const stats = screen.getByTestId('semester-photo-reports-stats');
      expect(stats).toHaveTextContent('All 3');
      expect(stats).toHaveTextContent('Done 1');
      expect(stats).toHaveTextContent('Ready for sign-off 1');
      expect(stats).toHaveTextContent('Needs changes 1');
    });

    // Verify available tagged counts & selected picks per student
    const amyRow = screen.getByTestId(`semester-report-student-row-${amy.id}`);
    expect(amyRow).toHaveTextContent('2 selected');
    expect(amyRow).toHaveTextContent('2 tagged · Story Circle');
    expect(amyRow).toHaveTextContent('2 tagged · Leaf Walk');
    expect(amyRow).toHaveTextContent('Done ✓');

    // Collapsible Used activities card (`Used · 3 activities`)
    const usedToggle = screen.getByTestId('used-activities-toggle');
    expect(usedToggle).toHaveTextContent('Used · 3 activities');
    expect(screen.queryByTestId('used-activities-list')).not.toBeInTheDocument();
    await user.click(usedToggle);
    const usedList = await screen.findByTestId('used-activities-list');
    expect(usedList).toHaveTextContent('Leaf Walk');
    expect(usedList).toHaveTextContent('2 students');
    expect(usedList).toHaveTextContent('Story Circle');
    expect(usedList).toHaveTextContent('Clay Pots');

    // Verify primary and extra status filters
    const expectVisibleStudents = (names: string[]) => {
      for (const candidate of [
        { id: amy.id, name: 'Amy Chen' },
        { id: ben.id, name: 'Ben Park' },
        { id: cara.id, name: 'Cara Lin' },
      ]) {
        const el = screen.queryByTestId(`semester-report-student-row-${candidate.id}`);
        if (names.includes(candidate.name)) {
          expect(el).toBeInTheDocument();
        } else {
          expect(el).not.toBeInTheDocument();
        }
      }
    };

    await user.click(screen.getByTestId('semester-report-filter-notReady'));
    expectVisibleStudents(['Cara Lin']);

    await user.selectOptions(await screen.findByLabelText('More report filters'), 'ready');
    expectVisibleStudents(['Amy Chen', 'Ben Park']);

    await user.selectOptions(await screen.findByLabelText('More report filters'), 'notDone');
    expectVisibleStudents(['Ben Park', 'Cara Lin']);

    await user.click(screen.getByTestId('semester-report-filter-readyNotDone'));
    expectVisibleStudents(['Ben Park']);

    await user.selectOptions(await screen.findByLabelText('More report filters'), 'withOnePhoto');
    expectVisibleStudents(['Cara Lin']);

    await user.click(screen.getByTestId('semester-report-filter-done'));
    expectVisibleStudents(['Amy Chen']);

    await user.click(screen.getByTestId('semester-report-filter-all'));
    expectVisibleStudents(['Amy Chen', 'Ben Park', 'Cara Lin']);

    // Cmd+F focuses search input, typing filters, Esc clears search
    await user.keyboard('{Meta>}f{/Meta}');
    const searchInput = screen.getByTestId('semester-report-search-input');
    expect(searchInput).toHaveFocus();
    await user.type(searchInput, 'Ben');
    expectVisibleStudents(['Ben Park']);
    await user.keyboard('{Escape}');
    expect(searchInput).toHaveValue('');
    expectVisibleStudents(['Amy Chen', 'Ben Park', 'Cara Lin']);

    // Moving a selected photo creates a photo_report_notice -> displayed & dismissible
    await ctx.bridge.mutate({
      op: 'moveClassroomPhotos',
      photoIds: [engPhotos[0].id],
      destinationActivityId: null,
    });
    ctx.shell.emitVaultChanged();

    const noticesBanner = await screen.findByTestId('photo-report-notices');
    expect(noticesBanner).toHaveTextContent('Story Circle');
    const dismissButtons = within(noticesBanner).getAllByRole('button', { name: /dismiss notice/i });
    await user.click(dismissButtons[0]);
    await waitFor(() => {
      expect(screen.queryByTestId('photo-report-notices')).not.toBeInTheDocument();
    });
  }, 20_000);

  it('supports Class-Stepper 2-category picker, 4th-photo confirmation modal, Mark Done + quick Undo, category-change guard, Lightbox star, and exact copy_reports export', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'SemesterReportsWorkflowVault' });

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
      input: { classId: cls.id, fullName: 'Maya: Chen/Wu', shortName: 'Maya' },
    });
    const leo = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Leo Park', shortName: 'Leo' },
    });

    const eng1 = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Story Circle',
        activityDate: '2026-10-01',
        category: 'english',
      },
    });
    const eng2 = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Phonics Fun',
        activityDate: '2026-10-02',
        category: 'english',
      },
    });
    const ib = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Leaf Walk',
        activityDate: '2026-10-04',
        category: 'ib',
      },
    });
    const art = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: cls.id,
        semesterId: sem.id,
        name: 'Clay Pots',
        activityDate: '2026-10-08',
        category: 'art',
      },
    });

    const makeFile = (name: string, content: string) =>
      ctx.createFixtureFile(name, { content });

    const e1 = await makeFile('e1.jpg', 'eng-photo-1');
    const e2 = await makeFile('e2.png', 'eng-photo-2');
    const e2b = await makeFile('e2b.jpg', 'eng2-photo');
    const i1 = await makeFile('i1.jpg', 'ib-photo-1');
    const i2 = await makeFile('i2.jpg', 'ib-photo-2');
    const i3 = await makeFile('i3.jpg', 'ib-photo-3');
    const i4 = await makeFile('i4.jpg', 'ib-photo-4');
    const i5 = await makeFile('i5.jpg', 'ib-photo-5');
    const a1 = await makeFile('a1.jpg', 'art-photo-1');

    const eng1Photos = (
      await ctx.bridge.mutate({
        op: 'importClassroomPhotos',
        sourcePaths: [e1, e2],
        activityId: eng1.id,
      })
    ).imported;
    const eng2Photos = (
      await ctx.bridge.mutate({
        op: 'importClassroomPhotos',
        sourcePaths: [e2b],
        activityId: eng2.id,
      })
    ).imported;
    const ibPhotos = (
      await ctx.bridge.mutate({
        op: 'importClassroomPhotos',
        sourcePaths: [i1, i2, i3, i4, i5],
        activityId: ib.id,
      })
    ).imported;
    const artPhotos = (
      await ctx.bridge.mutate({
        op: 'importClassroomPhotos',
        sourcePaths: [a1],
        activityId: art.id,
      })
    ).imported;

    // With no tags, selecting the first candidate must leave the other choices visible.
    await openSemesterPhotoReports(user);
    await user.click(await screen.findByTestId(`semester-report-student-open-${maya.id}`));
    const first = await screen.findByTestId(`picker-photo-tile-${eng1Photos[0].id}`);
    await user.click(first);
    await waitFor(() => expect(first).toHaveAttribute('aria-pressed', 'true'));
    expect(screen.getByTestId(`picker-photo-tile-${eng1Photos[1].id}`)).toBeVisible();
    expect(screen.getByTestId(`picker-photo-tile-${ibPhotos[1].id}`)).toBeVisible();
    expect(screen.getByText(/Add 1 more photo in Story Circle/)).toBeVisible();
    await user.click(first);
    await waitFor(() => expect(first).toHaveAttribute('aria-pressed', 'false'));
    await user.click(screen.getByTestId('semester-report-back-overview-button'));

    expect(screen.getByTestId(`semester-report-student-open-${maya.id}`)).toHaveFocus();

    // Tag Maya in eng1, eng2, ib[0..3], art; tag Leo in eng1, ib[0], ib[4]
    for (const p of [...eng1Photos, ...eng2Photos, ibPhotos[0], ibPhotos[1], ibPhotos[2], ibPhotos[3], ...artPhotos]) {
      await ctx.bridge.mutate({
        op: 'upsertPhotoTag',
        input: { photoId: p.id, studentId: maya.id, source: 'manual' },
      });
    }
    for (const p of [...eng1Photos, ibPhotos[0], ibPhotos[4]]) {
      await ctx.bridge.mutate({
        op: 'upsertPhotoTag',
        input: { photoId: p.id, studentId: leo.id, source: 'manual' },
      });
    }

    ctx.shell.emitVaultChanged();

    // Filter by Not Done, then click Leo to open Class Stepper
    await user.selectOptions(await screen.findByLabelText('More report filters'), 'notDone');
    await user.click(await screen.findByTestId(`semester-report-student-open-${leo.id}`));

    await screen.findByTestId('semester-photo-report-picker');
    const trigger = await screen.findByTestId('semester-report-student-stepper-trigger');
    expect(trigger).toHaveTextContent('Leo Park');
    expect(trigger).toHaveTextContent('(1 of 2)');

    // Open Class Stepper menu and switch to Maya via keyboard/click
    await user.click(trigger);
    const menu = await screen.findByTestId('semester-report-student-stepper-menu');
    const failure = vi.spyOn(ctx.vault, 'query').mockRejectedValueOnce(new Error('Load failed'));
    await user.click(within(menu).getByRole('option', { name: /maya: chen\/wu/i }));
    const retry = await screen.findByRole('button', { name: 'Retry' });
    failure.mockRestore();
    expect(screen.queryByTestId('semester-report-mark-done-button')).toBeNull();
    expect(screen.queryByTestId(`picker-photo-tile-${eng1Photos[0].id}`)).toBeNull();
    await user.click(retry);

    await waitFor(() => {
      expect(screen.getByTestId('semester-report-student-stepper-trigger')).toHaveTextContent(
        'Maya: Chen/Wu'
      );
    });

    const englishCard = () => screen.getByTestId(`picker-activity-card-${eng1.id}`);
    expect(englishCard()).toHaveTextContent('Used by 0 students');
    await waitFor(() => expect(screen.getByTestId('semester-report-student-stepper-trigger')).toHaveFocus());

    // Pick 2 English (eng1) + 2 IB photos -> becomes Ready; same-category eng2 & 3rd-category art disabled
    await user.click(screen.getByTestId(`picker-photo-tile-${eng1Photos[0].id}`));
    await waitFor(() => {
      expect(screen.getByTestId(`picker-photo-tile-${eng1Photos[0].id}`)).toHaveAttribute(
        'aria-pressed',
        'true'
      );
    });
    await user.click(screen.getByTestId(`picker-photo-tile-${eng1Photos[1].id}`));
    await waitFor(() => {
      expect(screen.getByTestId(`picker-photo-tile-${eng2Photos[0].id}`)).toBeDisabled();
    });

    expect(englishCard()).toHaveTextContent('Used by 1 student');

    await user.click(screen.getByTestId(`picker-photo-tile-${ibPhotos[0].id}`));
    await waitFor(() => {
      expect(screen.getByTestId(`picker-photo-tile-${ibPhotos[0].id}`)).toHaveAttribute(
        'aria-pressed',
        'true'
      );
      expect(screen.getByTestId(`picker-photo-tile-${artPhotos[0].id}`)).toBeDisabled();
    });
    expect(screen.getByTestId('semester-report-mark-done-button')).toBeDisabled();

    await user.click(screen.getByTestId(`picker-photo-tile-${ibPhotos[1].id}`));
    await waitFor(() => {
      expect(screen.getByTestId('picker-report-status-badge')).toHaveTextContent('Ready');
      expect(screen.getByTestId('semester-report-mark-done-button')).toBeEnabled();
    });

    const chosen = screen.getByRole('group', { name: 'Chosen activities' });
    expect(chosen).toHaveClass('sticky', 'top-0');
    expect(chosen).toHaveTextContent(eng1.name);
    expect(chosen).toHaveTextContent(ib.name);

    await user.click(within(chosen).getByRole('button', { name: 'Edit selections for Story Circle' }));
    expect(screen.getByTestId(`picker-photo-tile-${eng1Photos[0].id}`)).toHaveFocus();

    const toggle = within(chosen).getByRole('button', { name: 'Show selected photos' });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(chosen.querySelector('img')).toBeNull();
    expect(within(chosen).getAllByText('2 selected')).toHaveLength(2);
    expect(within(chosen).getByText('English')).toBeVisible();
    expect(within(chosen).getByText('IB')).toBeVisible();
    toggle.focus();
    await user.keyboard('{Enter}');
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    const previews = within(chosen).getAllByRole('button', { name: /Preview selected photo/ });
    expect(previews).toHaveLength(4);
    previews[0].focus();
    await user.keyboard('{Enter}');
    expect(screen.getByRole('dialog', { name: 'Photo preview' })).toBeVisible();
    await user.keyboard('{Escape}');
    expect(previews[0]).toHaveFocus();
    await user.click(within(chosen).getByRole('button', { name: 'Hide selected photos' }));
    expect(previews[0]).not.toBeInTheDocument();
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    await user.click(toggle);
    expect(screen.getByTestId('picker-report-status-badge')).toHaveTextContent('Ready');

    const markDone = async () => {
      const button = screen.getByRole('button', { name: 'Mark Done' });
      await waitFor(() => expect(button).toBeEnabled());
      await user.click(button);
      await screen.findByRole('button', { name: 'Reopen report' });
    };

    // Mark Done ✓ -> shows quick Undo banner -> test Undo then Mark Done again
    await markDone();
    const undoBanner = await screen.findByTestId('semester-report-quick-undo-banner');
    expect(undoBanner).toHaveTextContent('Marked Maya Done');
    expect(screen.getByTestId('picker-report-status-badge')).toHaveTextContent('Done ✓');

    await user.click(screen.getByTestId('semester-report-quick-undo-button'));
    await waitFor(() => {
      expect(screen.getByTestId('picker-report-status-badge')).toHaveTextContent('Ready');
    });

    await markDone();
    await waitFor(() => {
      expect(screen.getByTestId('picker-report-status-badge')).toHaveTextContent('Done ✓');
    });

    // Adding a 3rd IB photo stays Ready AND automatically clears Done ✓
    await user.click(screen.getByTestId(`picker-photo-tile-${ibPhotos[2].id}`));
    await waitFor(() => {
      expect(screen.getByTestId('picker-report-status-badge')).toHaveTextContent('Ready');
    });

    // Mark Done again, then click 4th IB photo -> opens 4th-photo confirmation modal
    await markDone();
    await waitFor(() => {
      expect(screen.getByTestId('picker-report-status-badge')).toHaveTextContent('Done ✓');
    });

    await user.click(screen.getByTestId(`picker-photo-tile-${ibPhotos[3].id}`));
    const fourthModal = await screen.findByTestId('fourth-photo-confirm-modal');
    expect(fourthModal).toHaveTextContent('Add 4th photo to “Leaf Walk”?');

    // Cancel preserves 3 photos AND Done ✓
    await user.click(screen.getByTestId('cancel-fourth-photo-button'));
    await waitFor(() => {
      expect(screen.queryByTestId('fourth-photo-confirm-modal')).not.toBeInTheDocument();
      expect(screen.getByTestId('picker-report-status-badge')).toHaveTextContent('Done ✓');
    });

    // Confirm 4th photo -> clears Done and drops Ready until trimmed back to 3
    await user.click(screen.getByTestId(`picker-photo-tile-${ibPhotos[3].id}`));
    await screen.findByTestId('fourth-photo-confirm-modal');
    await user.click(screen.getByTestId('confirm-fourth-photo-button'));
    await waitFor(() => {
      expect(screen.queryByTestId('fourth-photo-confirm-modal')).not.toBeInTheDocument();
      expect(screen.getByTestId('picker-report-status-badge')).toHaveTextContent('Needs changes');
    });

    // Deselect 4th IB photo -> back to Ready -> Mark Done ✓
    await user.click(screen.getByTestId(`picker-photo-tile-${ibPhotos[3].id}`));
    await waitFor(() => {
      expect(screen.getByTestId('picker-report-status-badge')).toHaveTextContent('Ready');
    });
    await markDone();
    await waitFor(() => {
      expect(screen.getByTestId('picker-report-status-badge')).toHaveTextContent('Done ✓');
    });

    // Step to Leo via Next button and set Leo Ready (not Done) using 2 eng1 + 2 ib photos
    await user.click(screen.getByRole('button', { name: /next student/i }));
    await waitFor(() => {
      expect(screen.getByTestId('semester-report-student-stepper-trigger')).toHaveTextContent(
        'Leo Park'
      );
    });
    expect(chosen).not.toBeInTheDocument();
    expect(englishCard()).toHaveTextContent('Used by 1 student');
    await user.click(screen.getByTestId(`picker-photo-tile-${eng1Photos[0].id}`));
    await waitFor(() => {
      expect(screen.getByTestId(`picker-photo-tile-${eng1Photos[0].id}`)).toHaveAttribute(
        'aria-pressed',
        'true'
      );
    });
    await user.click(screen.getByTestId(`picker-photo-tile-${eng1Photos[1].id}`));
    await waitFor(() => {
      expect(screen.getByTestId(`picker-photo-tile-${eng1Photos[1].id}`)).toHaveAttribute(
        'aria-pressed',
        'true'
      );
    });
    expect(englishCard()).toHaveTextContent('Used by 2 students');
    expect(screen.getByRole('button', { name: 'Show selected photos' })).toHaveAttribute(
      'aria-expanded', 'false'
    );
    await user.click(screen.getByTestId(`picker-photo-tile-${ibPhotos[0].id}`));
    await waitFor(() => {
      expect(screen.getByTestId(`picker-photo-tile-${ibPhotos[0].id}`)).toHaveAttribute(
        'aria-pressed',
        'true'
      );
    });
    await user.click(screen.getByTestId(`picker-photo-tile-${ibPhotos[4].id}`));
    await waitFor(() => {
      expect(screen.getByTestId('picker-report-status-badge')).toHaveTextContent('Ready');
    });

    // Test Lightbox ★ Semester Report toggle + category-change guard in Photo Activities!
    const header = screen.getByTestId('classroom-header');
    await user.click(within(header).getByRole('tab', { name: /photo activities/i }));
    await user.click(await screen.findByText('Leaf Walk'));
    await screen.findByTestId('photo-activity-workspace');

    // Attempt to change Leaf Walk category to English (collides with Maya & Leo's Story Circle) -> refused!
    await user.click(screen.getByTestId('edit-activity-button'));
    const editModal = await screen.findByTestId('photo-activity-form-modal');
    await user.selectOptions(within(editModal).getByLabelText(/category/i), 'english');
    await user.click(within(editModal).getByRole('button', { name: /save changes/i }));
    expect(await within(editModal).findByRole('alert')).toHaveTextContent(/already uses/i);
    await user.click(within(editModal).getByRole('button', { name: /cancel/i }));

    // Open Lightbox for ibPhotos[2], tag Leo right inside Lightbox, and star it for Leo's Semester Report
    const ib3Card = screen.getByTestId(`activity-photo-card-${ibPhotos[2].id}`);
    await user.click(within(ib3Card).getAllByRole('button')[0]);
    const lightbox = await screen.findByTestId('classroom-photo-lightbox');
    await user.click(within(lightbox).getByTestId(`lightbox-tag-toggle-${leo.id}`));
    const leoStarBtn = await within(lightbox).findByTestId(`lightbox-report-star-${leo.id}`);
    expect(leoStarBtn).toHaveAttribute('aria-pressed', 'false');
    await user.click(leoStarBtn);
    await waitFor(() => {
      expect(within(lightbox).getByTestId(`lightbox-report-star-${leo.id}`)).toHaveAttribute(
        'aria-pressed',
        'true'
      );
    });
    await user.click(within(lightbox).getByRole('button', { name: /close lightbox/i }));

    // Filter Activity grid by Leo -> verify 1-click card star toggle works directly too
    await user.click(screen.getByTestId(`roster-filter-student-${leo.id}`));
    const cardStar = await screen.findByTestId(`card-report-star-${ibPhotos[2].id}`);
    expect(cardStar).toHaveAttribute('aria-pressed', 'true');
    await user.click(cardStar);
    await waitFor(() => {
      expect(screen.getByTestId(`card-report-star-${ibPhotos[2].id}`)).toHaveAttribute(
        'aria-pressed',
        'false'
      );
    });
    await user.click(screen.getByTestId(`roster-filter-student-${leo.id}`));

    // Delete physical file for Leo-only selected photo (ibPhotos[4]) to test missing-source warning during export!
    fs.unlinkSync(path.join(ctx.vaultInfo!.path, ibPhotos[4].relativePath));

    // Return to Reports -> Semester Photo -> Export Reports modal
    await user.click(within(header).getByRole('tab', { name: /^reports$/i }));
    await user.click(screen.getByTestId('reports-subtab-semesterPhoto'));
    await user.click(screen.getByTestId('semester-report-back-overview-button'));

    await user.click(await screen.findByTestId('open-export-semester-reports-button'));
    const exportModal = await screen.findByTestId('export-semester-reports-modal');

    // Smart default scope: Done exists (Maya) -> 'done' is pre-selected!
    expect(
      within(exportModal).getByRole('radio', { name: /^done/i })
    ).toBeChecked();

    // Switch scope to 'ready' to export both Maya (clean) and Leo (1 missing source -> warnings-first!)
    await user.click(within(exportModal).getByTestId('export-scope-option-ready'));

    const exportDestDir = path.join(ctx.paths.exportsDir, 'SemesterReportsOut');
    fs.mkdirSync(path.join(exportDestDir, 'Maya_ Chen_Wu'), { recursive: true });
    fs.writeFileSync(path.join(exportDestDir, 'Maya_ Chen_Wu', 'keep.txt'), 'existing-keep');
    fs.writeFileSync(
      path.join(exportDestDir, 'Maya_ Chen_Wu', 'Maya_ Chen_Wu Story Circle 1.jpg'),
      'stale-data'
    );

    const pickFolderSpy = vi.spyOn(ctx.shell, 'pickFolder').mockResolvedValueOnce(exportDestDir);
    const revealSpy = vi.spyOn(ctx.shell, 'revealPathInFinder').mockResolvedValue();

    await user.click(within(exportModal).getByTestId('export-reports-choose-folder-button'));

    const replace = await within(exportModal).findByRole('button', {
      name: 'Replace matching files',
    });
    expect(exportModal).toHaveTextContent('Replace 1 existing file?');
    expect(fs.readFileSync(path.join(exportDestDir, 'Maya_ Chen_Wu', 'Maya_ Chen_Wu Story Circle 1.jpg'), 'utf8')).toBe('stale-data');
    expect(fs.existsSync(path.join(exportDestDir, 'Leo Park'))).toBe(false);
    // Recheck the folder when confirming. New conflicts require new approval.
    fs.writeFileSync(path.join(exportDestDir, 'Maya_ Chen_Wu', 'Maya_ Chen_Wu Story Circle 2.png'), 'late');
    await user.click(replace);
    await within(exportModal).findByText('Replace 2 existing files?');
    await user.click(replace);

    await waitFor(() => {
      expect(pickFolderSpy).toHaveBeenCalledTimes(1);
      expect(within(exportModal).getByTestId('export-reports-summary')).toBeInTheDocument();
    });

    expect(within(exportModal).getByTestId('export-reports-summary')).toHaveFocus();

    // Verify warnings-first ordering: Leo (missing file warning) appears BEFORE Maya (clean)
    const summaryRows = within(exportModal)
      .getByTestId('export-reports-student-list')
      .querySelectorAll('li[data-has-warnings]');
    expect(summaryRows[0]).toHaveAttribute('data-testid', `export-student-summary-${leo.id}`);
    expect(summaryRows[0]).toHaveAttribute('data-has-warnings', 'true');
    expect(summaryRows[0]).toHaveTextContent('i5.jpg');
    expect(summaryRows[1]).toHaveAttribute('data-testid', `export-student-summary-${maya.id}`);
    expect(summaryRows[1]).toHaveAttribute('data-has-warnings', 'false');

    // Verify exact folder & file layout + merge + overwrite on disk
    expect(
      fs.readFileSync(path.join(exportDestDir, 'Maya_ Chen_Wu', 'keep.txt'), 'utf8')
    ).toBe('existing-keep');
    expect(
      fs.readFileSync(
        path.join(exportDestDir, 'Maya_ Chen_Wu', 'Maya_ Chen_Wu Story Circle 1.jpg'),
        'utf8'
      )
    ).toBe('eng-photo-1');
    expect(
      fs.readFileSync(
        path.join(exportDestDir, 'Maya_ Chen_Wu', 'Maya_ Chen_Wu Story Circle 2.png'),
        'utf8'
      )
    ).toBe('eng-photo-2');
    expect(
      fs.readFileSync(
        path.join(exportDestDir, 'Maya_ Chen_Wu', 'Maya_ Chen_Wu Leaf Walk 1.jpg'),
        'utf8'
      )
    ).toBe('ib-photo-1');
    expect(
      fs.readFileSync(path.join(exportDestDir, 'Leo Park', 'Leo Park Story Circle 1.jpg'), 'utf8')
    ).toBe('eng-photo-1');

    // Reveal in Finder button invokes shell.revealPathInFinder
    await user.click(within(exportModal).getByTestId('reveal-semester-reports-export-button'));
    expect(revealSpy).toHaveBeenCalledTimes(1);
  }, 20_000);
});
