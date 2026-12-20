import { describe, expect, it } from 'vitest';
import { ClassroomStore } from './lib/store/classroom.svelte';
import { StdioVaultClient } from './test/stdioVaultClient';
import { createTestVault } from './test/testVaultHarness';

function createClassroomStoreForHarness(
  harness: Awaited<ReturnType<typeof createTestVault>>,
  getVaultGeneration: () => number = () => 1
): ClassroomStore {
  return new ClassroomStore({
    vault: harness.vault,
    shell: harness.shell,
    getVaultPath: () => harness.vaultInfo!.path,
    getVaultGeneration,
    isClassroomNavActive: () => true,
    syncSnapshot: async () => {},
  });
}

describe('ClassroomReportsController headless draft owner (real Rust stdio bridge)', () => {
  it('round-trips sections <-> markdown and auto-flushes dirty drafts on selectReport, stepReport, and selectReportCycle', async () => {
    const harness = await createTestVault({ vaultName: 'ReportsHeadlessNavFlushVault' });
    const created = await harness.bridge.mutate({
      op: 'createClassWithStudents',
      input: {
        name: 'K2 Bears',
        academicYear: '2026-27',
        coverageRadarTarget: 3,
        initialStudents: [
          { fullName: 'Amy Lee', shortName: 'Amy' },
          { fullName: 'Ben Kim', shortName: 'Ben' },
        ],
      },
    });
    const overviewSection = created.reportSections.find((s) => s.name === 'Overview')!;
    const motorSection = created.reportSections.find((s) => s.name === 'Motor Skills')!;

    // Seed an earlier cycle (September 2026) and a current cycle (October 2026)
    await harness.bridge.mutate({
      op: 'createMonthlyReport',
      input: {
        classId: created.class.id,
        studentId: created.students[0].id,
        periodStart: '2026-09-01',
        periodEnd: '2026-09-30',
        periodLabel: 'September 2026',
        status: 'done',
        draftText: '### Overview\n\nWarm start to September.',
        teacherEdited: true,
      },
    });
    const octCycle = await harness.bridge.mutate({
      op: 'startReportCycle',
      input: {
        classId: created.class.id,
        periodEnd: '2026-10-31',
        periodLabel: 'October 2026',
        defaultFirstPeriodStart: '2026-10-01',
        studentOverrides: [],
      },
    });
    const amyOctReport = octCycle.reports.find((r) => r.studentId === created.students[0].id)!;
    const benOctReport = octCycle.reports.find((r) => r.studentId === created.students[1].id)!;

    const classroom = createClassroomStoreForHarness(harness);
    const reports = classroom.reports;
    await classroom.loadWorkspace();
    await reports.loadReportCycles({
      preferredCycleKey: 'label:october 2026',
      preferredReportId: amyOctReport.id,
    });

    expect(reports.activeReport?.id).toBe(amyOctReport.id);
    expect(reports.viewMode).toBe('sections');
    expect(reports.hasUnsavedEdits).toBe(false);

    // Edit in sections mode -> switch to markdown mode -> edit markdown -> switch back
    reports.setSectionBody(overviewSection.id, 'Amy led circle time.');
    expect(reports.hasUnsavedEdits).toBe(true);
    expect(classroom.isReportEditorDirty).toBe(true);

    reports.switchViewMode('markdown');
    expect(reports.viewMode).toBe('markdown');
    expect(reports.fullMarkdown).toBe('### Overview\n\nAmy led circle time.');

    reports.setFullMarkdown(
      '### Overview\n\nAmy led circle time.\n\n### Motor Skills\n\nStrong scissor grip.'
    );
    reports.switchViewMode('sections');
    expect(reports.sectionBodies[overviewSection.id]).toBe('Amy led circle time.');
    expect(reports.sectionBodies[motorSection.id]).toBe('Strong scissor grip.');

    // Direct selectReport auto-flushes Amy's dirty edits before switching to Ben
    const switchedToBen = await reports.selectReport(benOctReport.id);
    expect(switchedToBen).toBe(true);
    expect(reports.activeReport?.id).toBe(benOctReport.id);
    expect(reports.hasUnsavedEdits).toBe(false);

    const amyPersisted = await harness.bridge.query({
      op: 'getMonthlyReportDetail',
      reportId: amyOctReport.id,
    });
    expect(amyPersisted.report.draftText).toBe(
      '### Overview\n\nAmy led circle time.\n\n### Motor Skills\n\nStrong scissor grip.'
    );
    expect(amyPersisted.report.status).toBe('draft');
    expect(amyPersisted.report.teacherEdited).toBe(true);

    // Direct stepReport auto-flushes Ben's dirty edits before wrapping back to Amy
    reports.setSectionBody(overviewSection.id, 'Ben loved story time.');
    expect(reports.hasUnsavedEdits).toBe(true);
    const stepped = await reports.stepReport(1);
    expect(stepped).toBe(true);
    expect(reports.activeReport?.id).toBe(amyOctReport.id);

    const benPersisted = await harness.bridge.query({
      op: 'getMonthlyReportDetail',
      reportId: benOctReport.id,
    });
    expect(benPersisted.report.draftText).toBe('### Overview\n\nBen loved story time.');

    // Direct selectReportCycle auto-flushes Amy's new dirty edit before switching cycles
    reports.setSectionBody(overviewSection.id, 'Amy led circle time with confidence.');
    const switchedCycle = await reports.selectReportCycle('label:september 2026');
    expect(switchedCycle).toBe(true);
    expect(reports.selectedCycleKey).toBe('label:september 2026');
    expect(reports.sectionBodies[overviewSection.id]).toBe('Warm start to September.');

    const amyPersistedAgain = await harness.bridge.query({
      op: 'getMonthlyReportDetail',
      reportId: amyOctReport.id,
    });
    expect(amyPersistedAgain.report.draftText).toContain('with confidence.');

    // Failed flush blocks direct navigation and preserves unsaved edits + sets saveFailed
    reports.setSectionBody(overviewSection.id, 'Unsaved September revision.');
    harness.vault.setFault('updateMonthlyReport', 'Disk full');
    const blocked = await reports.selectReportCycle('label:october 2026');
    expect(blocked).toBe(false);
    expect(reports.selectedCycleKey).toBe('label:september 2026');
    expect(reports.saveFailed).toBe(true);
    expect(reports.hasUnsavedEdits).toBe(true);
    expect(reports.sectionBodies[overviewSection.id]).toBe('Unsaved September revision.');
    harness.vault.clearFaults();
  });

  it('detects external updates, preserves dirty drafts, and supports reloadExternal + restoreDraft with displaced copy', async () => {
    const harness = await createTestVault({ vaultName: 'ReportsHeadlessExternalSyncVault' });
    const vaultRoot = harness.vaultInfo!.path;
    const created = await harness.bridge.mutate({
      op: 'createClassWithStudents',
      input: {
        name: 'K2 Owls',
        academicYear: '2026-27',
        coverageRadarTarget: 3,
        initialStudents: [{ fullName: 'Maya Chen', shortName: 'Maya' }],
      },
    });
    const overviewSection = created.reportSections.find((s) => s.name === 'Overview')!;
    const report = await harness.bridge.mutate({
      op: 'createMonthlyReport',
      input: {
        classId: created.class.id,
        studentId: created.students[0].id,
        periodStart: '2026-10-01',
        periodEnd: '2026-10-31',
        periodLabel: 'October 2026',
        status: 'draft',
        draftText: '### Overview\n\nInitial clean draft.',
      },
    });

    const classroom = createClassroomStoreForHarness(harness);
    const reports = classroom.reports;
    await classroom.loadWorkspace();
    await reports.loadReportCycles();

    expect(reports.sectionBodies[overviewSection.id]).toBe('Initial clean draft.');

    // Clean external refresh applies immediately
    const ext1 = new StdioVaultClient();
    try {
      await ext1.resetSession();
      await ext1.session({ op: 'openVault', path: vaultRoot });
      await ext1.mutate({
        op: 'updateMonthlyReport',
        input: { id: report.id, draftText: '### Overview\n\nUpdated from MCP.' },
      });
    } finally {
      await ext1.close();
    }
    await reports.loadReportCycles({ external: true });
    expect(reports.sectionBodies[overviewSection.id]).toBe('Updated from MCP.');
    expect(reports.hasExternalReportUpdate).toBe(false);

    // Dirty editor preserves keystrokes and surfaces conflict banner state
    reports.setSectionBody(overviewSection.id, 'Updated from MCP. Local teacher edit.');
    const ext2 = new StdioVaultClient();
    try {
      await ext2.resetSession();
      await ext2.session({ op: 'openVault', path: vaultRoot });
      await ext2.mutate({
        op: 'updateMonthlyReport',
        input: { id: report.id, draftText: '### Overview\n\nRevision from iPhone.' },
      });
    } finally {
      await ext2.close();
    }
    await reports.loadReportCycles({ external: true });
    expect(reports.hasExternalReportUpdate).toBe(true);
    expect(reports.externalReportText).toBe('### Overview\n\nRevision from iPhone.');
    expect(reports.sectionBodies[overviewSection.id]).toBe('Updated from MCP. Local teacher edit.');

    // reloadExternal swaps buffer and keeps previous draft in recovered
    await reports.reloadExternal();
    expect(reports.hasExternalReportUpdate).toBe(false);
    expect(reports.hasUnsavedEdits).toBe(false);
    expect(reports.sectionBodies[overviewSection.id]).toBe('Revision from iPhone.');
    expect(reports.recovered?.text).toBe('### Overview\n\nUpdated from MCP. Local teacher edit.');

    // Edit reloaded buffer, then restoreDraft swaps them so displaced edits stay recoverable
    reports.setSectionBody(overviewSection.id, 'Revision from iPhone + tweak.');
    reports.restoreDraft();
    expect(reports.hasUnsavedEdits).toBe(true);
    expect(reports.sectionBodies[overviewSection.id]).toBe('Updated from MCP. Local teacher edit.');
    expect(reports.recovered?.text).toBe('### Overview\n\nRevision from iPhone + tweak.');
  });

  it('coalesces concurrent saveDraft calls, guards newer edits during delayed saves, and handles todo -> draft -> done transitions', async () => {
    const harness = await createTestVault({ vaultName: 'ReportsHeadlessLifecycleVault' });
    const created = await harness.bridge.mutate({
      op: 'createClassWithStudents',
      input: {
        name: 'K2 Foxes',
        academicYear: '2026-27',
        coverageRadarTarget: 3,
        initialStudents: [{ fullName: 'Leo Park', shortName: 'Leo' }],
      },
    });
    const overviewSection = created.reportSections.find((s) => s.name === 'Overview')!;
    const cycle = await harness.bridge.mutate({
      op: 'startReportCycle',
      input: {
        classId: created.class.id,
        periodEnd: '2026-10-31',
        periodLabel: 'October 2026',
        defaultFirstPeriodStart: '2026-10-01',
        studentOverrides: [],
      },
    });
    const reportId = cycle.reports[0].id;

    const classroom = createClassroomStoreForHarness(harness);
    const reports = classroom.reports;
    await classroom.loadWorkspace();
    await reports.loadReportCycles();

    // Empty todo report requires confirmation before marking done
    expect(reports.activeReport?.status).toBe('todo');
    expect(await reports.toggleDoneStatus()).toBe('needsEmptyConfirm');
    expect(reports.activeReport?.status).toBe('todo');

    // Confirm empty done -> reopen returns to todo
    expect(await reports.toggleDoneStatus({ confirmEmpty: true })).toBe('updated');
    expect(reports.activeReport?.status).toBe('done');
    expect(await reports.toggleDoneStatus()).toBe('updated');
    expect(reports.activeReport?.status).toBe('todo');

    // Coalesce concurrent saves + keep newer edits typed mid-flight
    let release!: () => void;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const origMutate = harness.vault.mutate.bind(harness.vault);
    let writes = 0;
    harness.vault.mutate = async (request) => {
      if (request.op === 'updateMonthlyReport') {
        writes += 1;
        await gate;
      }
      return origMutate(request);
    };

    try {
      reports.setSectionBody(overviewSection.id, 'First draft line');
      const save1 = reports.saveDraft();
      const save2 = reports.saveDraft();
      expect(save1).toBe(save2);

      // Type newer edits while the coalesced save is still in flight
      reports.setSectionBody(overviewSection.id, 'First draft line and second');
      release();

      const [res1, res2] = await Promise.all([save1, save2]);
      expect(res1).toBe(false);
      expect(res2).toBe(false);
      expect(writes).toBe(1);
      expect(reports.hasUnsavedEdits).toBe(true);
      expect(reports.saveFailed).toBe(false);
      expect(reports.sectionBodies[overviewSection.id]).toBe('First draft line and second');
      // Status transitioned from todo -> draft during first save
      expect(reports.activeReport?.status).toBe('draft');
    } finally {
      harness.vault.mutate = origMutate;
    }

    // Saving newer edits clears dirty flag; Mark Done persists and updates status to done
    expect(await reports.saveDraft()).toBe(true);
    expect(reports.hasUnsavedEdits).toBe(false);

    reports.setSectionBody(overviewSection.id, 'Final polished paragraph.');
    expect(await reports.toggleDoneStatus()).toBe('updated');
    expect(reports.activeReport?.status).toBe('done');
    expect(reports.hasUnsavedEdits).toBe(false);

    const persisted = await harness.bridge.query({ op: 'getMonthlyReportDetail', reportId });
    expect(persisted.report.status).toBe('done');
    expect(persisted.report.draftText).toBe('### Overview\n\nFinal polished paragraph.');

    // Reopening a non-empty done report transitions back to draft
    expect(await reports.toggleDoneStatus()).toBe('updated');
    expect(reports.activeReport?.status).toBe('draft');
  });

  it('persists explicit done status when toggleDoneStatus runs while a draft save is in flight', async () => {
    const harness = await createTestVault({ vaultName: 'ReportsMarkDoneRaceVault' });
    const created = await harness.bridge.mutate({
      op: 'createClassWithStudents',
      input: {
        name: 'K2 Owls',
        academicYear: '2026-27',
        coverageRadarTarget: 3,
        initialStudents: [{ fullName: 'Mia Chen', shortName: 'Mia' }],
      },
    });
    const overviewSection = created.reportSections.find((s) => s.name === 'Overview')!;
    const cycle = await harness.bridge.mutate({
      op: 'startReportCycle',
      input: {
        classId: created.class.id,
        periodEnd: '2026-10-31',
        periodLabel: 'October 2026',
        defaultFirstPeriodStart: '2026-10-01',
        studentOverrides: [],
      },
    });
    const reportId = cycle.reports[0].id;

    const classroom = createClassroomStoreForHarness(harness);
    const reports = classroom.reports;
    await classroom.loadWorkspace();
    await reports.loadReportCycles();

    let releaseFirst!: () => void;
    const firstGate = new Promise<void>((resolve) => {
      releaseFirst = resolve;
    });
    const origMutate = harness.vault.mutate.bind(harness.vault);
    const statuses: Array<string | null | undefined> = [];
    harness.vault.mutate = async (request) => {
      if (request.op === 'updateMonthlyReport') {
        statuses.push(request.input.status);
        if (statuses.length === 1) {
          await firstGate;
        }
      }
      return origMutate(request);
    };

    try {
      reports.setSectionBody(overviewSection.id, 'Ready to finalize.');
      const draftSave = reports.saveDraft();
      const markDone = reports.toggleDoneStatus();

      releaseFirst();
      const [draftSaved, doneResult] = await Promise.all([draftSave, markDone]);

      expect(draftSaved).toBe(true);
      expect(doneResult).toBe('updated');
      expect(statuses).toEqual(['draft', 'done']);
      expect(reports.activeReport?.status).toBe('done');
      expect(reports.hasUnsavedEdits).toBe(false);
    } finally {
      harness.vault.mutate = origMutate;
    }

    const persisted = await harness.bridge.query({ op: 'getMonthlyReportDetail', reportId });
    expect(persisted.report.status).toBe('done');
    expect(persisted.report.draftText).toBe('### Overview\n\nReady to finalize.');
  });
});
