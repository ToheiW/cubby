import path from 'node:path';
import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { StdioVaultClient } from './test/stdioVaultClient';
import { openLibraryAll, renderApp } from './test/testVaultHarness';

afterEach(() => {
  vi.useRealTimers();
});

describe('Calendar — Vault foundation, sidebar badge, per-Vault isolation & live sync', () => {
  it('places Calendar next to Timetable, hides library tabs and Bundle drawer, renders persisted month events and Todos, and supports month navigation', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'CalendarShellVault',
    });

    // Seed real Calendar Events (across Nov->Dec overlap, Dec, and Jan) and Todos via Rust bridge
    const performance = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Christmas Performance',
        startDate: '2026-12-18',
        startTime: '17:30',
        endTime: '19:00',
        color: 'amber',
        notes: 'Main auditorium',
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Winter Food Drive',
        startDate: '2026-11-28',
        endDate: '2026-12-04',
        color: 'emerald',
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'New Term Welcome',
        startDate: '2027-01-05',
        color: 'sky',
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: {
        title: 'Buy stage tinsel',
        eventId: performance.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: {
        title: 'Send costume note',
        dueDate: '2026-12-10',
        eventId: performance.id,
      },
    });

    // Open manual Bundle drawer on library view first to prove Calendar hides it cleanly
    await openLibraryAll();
    await user.click(await screen.findByRole('button', { name: /toggle bundle drawer/i }));
    expect(screen.getByRole('heading', { name: /^weekly bundle$/i })).toBeInTheDocument();

    // Verify sidebar ordering: Inbox -> Timetable -> Calendar -> All -> No Theme
    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    const navButtons = within(nav).getAllByRole('button');
    const inboxIdx = navButtons.findIndex((b) => /inbox/i.test(b.textContent ?? ''));
    const timetableIdx = navButtons.findIndex((b) => /timetable/i.test(b.textContent ?? ''));
    const calendarIdx = navButtons.findIndex((b) => /calendar/i.test(b.textContent ?? ''));
    const allIdx = navButtons.findIndex((b) => /^all$/i.test((b.textContent ?? '').trim()));
    const unassignedIdx = navButtons.findIndex((b) => /no theme/i.test(b.textContent ?? ''));

    expect(inboxIdx).toBeGreaterThanOrEqual(0);
    expect(timetableIdx).toBeGreaterThan(inboxIdx);
    expect(calendarIdx).toBeGreaterThan(timetableIdx);
    expect(calendarIdx).toBeLessThan(allIdx);
    expect(allIdx).toBeLessThan(unassignedIdx);

    // Click Calendar in sidebar
    await user.click(within(nav).getByRole('button', { name: /^calendar$/i }));

    // Library tabs and manual Bundle drawer/toggle are hidden; Calendar workspace mounts
    const workspace = await screen.findByTestId('calendar-workspace');
    expect(within(workspace).getByRole('heading', { name: /^calendar$/i })).toBeInTheDocument();
    expect(screen.queryByRole('tablist', { name: /vault view/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /toggle bundle drawer/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: /^weekly bundle$/i })).not.toBeInTheDocument();

    // Displays December 2026 with both overlapping December events, and excludes January event
    expect(screen.getByTestId('calendar-month-label')).toHaveTextContent('December 2026');
    const eventsList = screen.getByTestId('calendar-events-list');
    await waitFor(() => {
      expect(within(eventsList).getByText('Christmas Performance')).toBeInTheDocument();
      expect(within(eventsList).getByText('Winter Food Drive')).toBeInTheDocument();
    });
    expect(within(eventsList).getByText('17:30–19:00')).toBeInTheDocument();
    expect(within(eventsList).queryByText('New Term Welcome')).not.toBeInTheDocument();

    // Todos panel renders both open Todos (including undated linked todo)
    const todosList = screen.getByTestId('calendar-todos-list');
    expect(within(todosList).getByText('Buy stage tinsel')).toBeInTheDocument();
    expect(within(todosList).getByText('Send costume note')).toBeInTheDocument();

    // Navigate to Next month (January 2027) -> January event appears, December events disappear
    await user.click(screen.getByRole('button', { name: /next month/i }));
    expect(screen.getByTestId('calendar-month-label')).toHaveTextContent('January 2027');
    expect(within(eventsList).getByText('New Term Welcome')).toBeInTheDocument();
    expect(within(eventsList).queryByText('Christmas Performance')).not.toBeInTheDocument();

    // Navigate back with Today button -> December 2026 restored
    await user.click(screen.getByRole('button', { name: /^today$/i }));
    expect(screen.getByTestId('calendar-month-label')).toHaveTextContent('December 2026');
    expect(within(eventsList).getByText('Christmas Performance')).toBeInTheDocument();

    // Navigate to Previous month (November 2026) -> cross-month event still overlaps November
    await user.click(screen.getByRole('button', { name: /previous month/i }));
    expect(screen.getByTestId('calendar-month-label')).toHaveTextContent('November 2026');
    expect(within(eventsList).getAllByText('Winter Food Drive').length).toBeGreaterThanOrEqual(1);
    expect(within(eventsList).queryByText('Christmas Performance')).not.toBeInTheDocument();

    // Returning to All restores library tabs and manual Bundle drawer
    await user.click(within(nav).getByRole('button', { name: /^all$/i }));
    await waitFor(() => {
      expect(screen.getByRole('tablist', { name: /vault view/i })).toBeInTheDocument();
      expect(screen.getByRole('heading', { name: /^weekly bundle$/i })).toBeInTheDocument();
    });
  });

  it('shows the Calendar sidebar badge only when overdue + due-today open Todos > 0', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const ctx = await renderApp(App, {
      vaultName: 'CalendarBadgeVault',
    });

    // Future-dated, undated, and already-completed overdue Todos must NOT show a badge
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Future task', dueDate: '2026-12-15' },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Undated task' },
    });
    const completedOverdue = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Done yesterday', dueDate: '2026-12-08' },
    });
    await ctx.bridge.mutate({
      op: 'setCalendarTodoCompleted',
      input: { id: completedOverdue.id, completed: true },
    });

    ctx.shell.emitVaultChanged();
    await waitFor(() => {
      expect(screen.queryByTestId('calendar-urgent-badge')).not.toBeInTheDocument();
    });

    // Add 1 overdue + 1 due-today open Todo -> badge shows 2
    const overdue = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Submit report card comments', dueDate: '2026-12-07' },
    });
    const dueToday = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Send permission slips', dueDate: '2026-12-09' },
    });

    ctx.shell.emitVaultChanged();
    await waitFor(() => {
      expect(screen.getByTestId('calendar-urgent-badge')).toHaveTextContent('2');
    });

    // Complete one -> badge drops to 1
    await ctx.bridge.mutate({
      op: 'setCalendarTodoCompleted',
      input: { id: overdue.id, completed: true },
    });
    ctx.shell.emitVaultChanged();
    await waitFor(() => {
      expect(screen.getByTestId('calendar-urgent-badge')).toHaveTextContent('1');
    });

    // Complete the remaining one -> badge disappears completely (no zero badge)
    await ctx.bridge.mutate({
      op: 'setCalendarTodoCompleted',
      input: { id: dueToday.id, completed: true },
    });
    ctx.shell.emitVaultChanged();
    await waitFor(() => {
      expect(screen.queryByTestId('calendar-urgent-badge')).not.toBeInTheDocument();
    });
  });

  it('isolates Calendar Events and Todos strictly per Vault when switching Vaults', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'ClassAVault',
    });
    const vaultAPath = ctx.vaultInfo!.path;

    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Class A Holiday Concert',
        startDate: '2026-12-18',
        color: 'rose',
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: {
        title: 'Class A urgent slip',
        dueDate: '2026-12-09',
      },
    });
    ctx.shell.emitVaultChanged();

    await waitFor(() => {
      expect(screen.getByTestId('calendar-urgent-badge')).toHaveTextContent('1');
    });

    // Open Calendar in Vault A and confirm data is visible
    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /calendar/i }));
    await waitFor(() => {
      expect(
        within(screen.getByTestId('calendar-events-list')).getByText('Class A Holiday Concert')
      ).toBeInTheDocument();
      expect(
        within(screen.getByTestId('calendar-todos-list')).getByText('Class A urgent slip')
      ).toBeInTheDocument();
    });

    // Create and switch to Vault B -> Calendar state & badge must reset cleanly
    const vaultBPath = path.join(ctx.paths.vaultsDir, 'ClassBVault');
    ctx.shell.queueFolderResponse(vaultBPath);
    await user.click(screen.getByRole('button', { name: /switch vault/i }));
    await user.click(screen.getByRole('menuitem', { name: /create new vault/i }));

    await waitFor(() => {
      expect(screen.queryByTestId('calendar-urgent-badge')).not.toBeInTheDocument();
    });

    const navB = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(navB).getByRole('button', { name: /^calendar$/i }));
    await waitFor(() => {
      expect(screen.getByTestId('calendar-month-grid')).toBeInTheDocument();
      expect(screen.queryAllByTestId('calendar-event-ribbon')).toHaveLength(0);
      expect(screen.getByText(/no todos yet/i)).toBeInTheDocument();
    });
    expect(screen.queryByText('Class A Holiday Concert')).not.toBeInTheDocument();

    // Switch back to Vault A -> persisted Calendar data & badge return intact
    ctx.shell.queueFolderResponse(vaultAPath);
    await user.click(screen.getByRole('button', { name: /switch vault/i }));
    await user.click(screen.getByRole('menuitem', { name: /open existing vault/i }));

    await waitFor(() => {
      expect(screen.getByTestId('calendar-urgent-badge')).toHaveTextContent('1');
    });
    await user.click(
      within(screen.getByRole('navigation', { name: /vault navigation/i })).getByRole('button', {
        name: /calendar/i,
      })
    );
    await waitFor(() => {
      expect(
        within(screen.getByTestId('calendar-events-list')).getByText('Class A Holiday Concert')
      ).toBeInTheDocument();
      expect(
        within(screen.getByTestId('calendar-todos-list')).getByText('Class A urgent slip')
      ).toBeInTheDocument();
    });
  });

  it('refreshes Calendar Events, Todos, and sidebar badge live from external vault.db writes via onVaultChanged', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'LiveCalendarSyncVault',
    });
    const vaultRoot = ctx.vaultInfo!.path;

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^calendar$/i }));
    await screen.findByTestId('calendar-workspace');
    expect(screen.queryByTestId('calendar-urgent-badge')).not.toBeInTheDocument();

    // Second independent Rust Vault process writes directly to vault.db (simulating MCP server)
    const externalClient = new StdioVaultClient();
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: vaultRoot });

      const spiritWeek = await externalClient.mutate({
        op: 'createCalendarEvent',
        input: {
          title: 'Spirit Week',
          startDate: '2026-12-14',
          endDate: '2026-12-18',
          color: 'violet',
          notes: 'Crazy hat day on Tuesday',
        },
      });
      await externalClient.mutate({
        op: 'createCalendarTodo',
        input: {
          title: 'Email parents Spirit Week flyer',
          dueDate: '2026-12-09',
          eventId: spiritWeek.id,
        },
      });
    } finally {
      await externalClient.close();
    }

    // Emit vault-changed without focusing window -> Calendar & badge refresh automatically
    ctx.shell.emitVaultChanged();

    await waitFor(() => {
      expect(screen.getByTestId('calendar-urgent-badge')).toHaveTextContent('1');
      expect(
        within(screen.getByTestId('calendar-events-list')).getByText('Spirit Week')
      ).toBeInTheDocument();
      expect(
        within(screen.getByTestId('calendar-todos-list')).getByText(
          'Email parents Spirit Week flyer'
        )
      ).toBeInTheDocument();
    });
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});
