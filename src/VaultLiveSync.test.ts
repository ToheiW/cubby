import path from 'node:path';
import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { StdioVaultClient } from './test/stdioVaultClient';
import { renderApp } from './test/testVaultHarness';

afterEach(() => {
  vi.useRealTimers();
});

describe('Live background Vault refresh via onVaultChanged', () => {
  it('refreshes themes, lessons, and assets live from external SQLite writes without window focus', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'LiveVaultSync' });
    const vaultRoot = ctx.vaultInfo!.path;

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    expect(within(nav).queryByRole('button', { name: /^weather & seasons$/i })).not.toBeInTheDocument();

    // Open a second independent Rust Vault process against the same vault.db
    // (simulating an external process such as lesson-vault-mcp).
    const externalClient = new StdioVaultClient();
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: vaultRoot });

      const theme = await externalClient.mutate({
        op: 'createTheme',
        input: { name: 'Weather & Seasons', icon: 'sun', color: 'amber' },
      });
      await externalClient.mutate({
        op: 'createLesson',
        input: { title: 'Raindrop Rhythm Circle', themeIds: [theme.id] },
      });
      await externalClient.mutate({
        op: 'createTextAsset',
        input: {
          title: 'Thunder Clap Warmup',
          notesMarkdown: 'Clap softly then louder as the storm builds.',
          themeIds: [theme.id],
          tagNames: ['music'],
          lessonId: null,
          groupId: null,
        },
      });
    } finally {
      await externalClient.close();
    }

    // Emit vault-changed without focusing the window -> Cubby refreshes snapshot live
    ctx.shell.emitVaultChanged();

    await waitFor(() => {
      expect(within(nav).getByRole('button', { name: /^weather & seasons$/i })).toBeInTheDocument();
      expect(screen.getByText('Thunder Clap Warmup')).toBeInTheDocument();
    });

    // Switch to Lessons tab and verify the externally created Lesson is also live in the refreshed snapshot
    await user.click(screen.getByRole('tab', { name: /lessons/i }));
    await waitFor(() => {
      expect(screen.getByText('Raindrop Rhythm Circle')).toBeInTheDocument();
    });
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('ignores vault-changed events safely while on Vault Picker and refreshes once a Vault is active', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { createVault: false });

    // Vault Picker is visible; firing vault-changed is a safe no-op
    expect(await screen.findByRole('button', { name: /create new vault/i })).toBeInTheDocument();
    ctx.shell.emitVaultChanged();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();

    // Create a Vault, commit an external theme write, and emit vault-changed
    const newVaultPath = path.join(ctx.paths.vaultsDir, 'FreshDbSyncVault');
    ctx.shell.queueFolderResponse(newVaultPath);
    await user.click(screen.getByRole('button', { name: /create new vault/i }));

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });

    const externalClient = new StdioVaultClient();
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: newVaultPath });
      await externalClient.mutate({
        op: 'createTheme',
        input: { name: 'Autumn Harvest', icon: 'leaf', color: 'emerald' },
      });
    } finally {
      await externalClient.close();
    }

    ctx.shell.emitVaultChanged();

    await waitFor(() => {
      expect(within(nav).getByRole('button', { name: /^autumn harvest$/i })).toBeInTheDocument();
    });
  });

  it('refreshes the open Timetable Week grid live when external writes schedule a Lesson, add a Slot note, and mark a Day Off without window focus', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'LiveTimetableSync',
      seed: {
        lessons: [{ key: 'raindrop', title: 'Raindrop Rhythm Circle' }],
      },
    });
    const vaultRoot = ctx.vaultInfo!.path;

    const template = await ctx.bridge.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [
          {
            startTime: '08:30',
            endTime: '09:00',
            defaultLabel: 'Circle Time',
            slots: [],
          },
          {
            startTime: '10:30',
            endTime: '11:15',
            defaultLabel: 'IB',
            slots: [
              {
                weekday: 2,
                labelOverride: 'P.E.',
                noPlanNeeded: true,
              },
            ],
          },
        ],
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Verify initial untouched Timetable Week state
    const initialRow0 = screen.getAllByTestId('timetable-row')[0];
    const initialMonSlot = within(initialRow0)
      .getAllByTestId('timetable-slot')
      .find((el) => el.getAttribute('data-weekday') === '1')!;
    expect(within(initialMonSlot).queryByText('Raindrop Rhythm Circle')).not.toBeInTheDocument();
    expect(within(initialMonSlot).queryByTestId('slot-freeform-note')).not.toBeInTheDocument();

    const initialWedHeader = screen
      .getAllByTestId('timetable-day-header')
      .find((el) => el.getAttribute('data-weekday') === '3')!;
    expect(initialWedHeader).toHaveAttribute('data-day-off', 'false');
    expect(within(initialWedHeader).queryByTestId('day-off-banner')).not.toBeInTheDocument();

    // Commit external Timetable writes through a second independent Rust Vault connection
    // (simulating lesson-vault-mcp writing while Cubby is open on the Timetable view).
    const externalClient = new StdioVaultClient();
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: vaultRoot });

      await externalClient.mutate({
        op: 'addTimetableSlotItem',
        input: {
          weekStartDate: '2026-03-09',
          weekRowId: template.rows[0].id,
          weekday: 1,
          itemKind: 'lesson',
          itemId: ctx.lessons.raindrop.id,
        },
      });
      await externalClient.mutate({
        op: 'updateTimetableSlot',
        input: {
          weekStartDate: '2026-03-09',
          weekRowId: template.rows[0].id,
          weekday: 1,
          freeformNote: 'Bring tambourine & scarves',
        },
      });
      await externalClient.mutate({
        op: 'setTimetableDayOff',
        input: {
          weekStartDate: '2026-03-09',
          weekday: 3,
          isDayOff: true,
          reason: 'School Holiday',
        },
      });
    } finally {
      await externalClient.close();
    }

    // Emit vault-changed without focusing the window -> active Timetable Week refreshes live
    ctx.shell.emitVaultChanged();

    await waitFor(() => {
      const updatedRow0 = screen.getAllByTestId('timetable-row')[0];
      const updatedMonSlot = within(updatedRow0)
        .getAllByTestId('timetable-slot')
        .find((el) => el.getAttribute('data-weekday') === '1')!;
      expect(within(updatedMonSlot).getByText('Raindrop Rhythm Circle')).toBeInTheDocument();
      expect(within(updatedMonSlot).getByTestId('slot-freeform-note')).toHaveTextContent(
        'Bring tambourine & scarves'
      );

      const updatedWedHeader = screen
        .getAllByTestId('timetable-day-header')
        .find((el) => el.getAttribute('data-weekday') === '3')!;
      expect(updatedWedHeader).toHaveAttribute('data-day-off', 'true');
      expect(within(updatedWedHeader).getByTestId('day-off-banner')).toHaveTextContent(
        'School Holiday'
      );
    });
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});
