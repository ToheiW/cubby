import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { renderApp } from './test/testVaultHarness';
import App from './App.svelte';

afterEach(() => {
  vi.useRealTimers();
});

async function seedTwoRowTemplate(ctx: Awaited<ReturnType<typeof renderApp>>) {
  return ctx.bridge.mutate({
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
}

describe('Timetable — Keyboard workflows, focus management, ARIA structure & banner controls', () => {
  it('supports keyboard scheduling from Vault drawer, reordering/moving/removing via chip actions menu, and closing drawer on Escape (F2, F25)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableKeyboardMoveVault',
      seed: {
        themes: [{ key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' }],
        lessons: [
          { key: 'alpha', title: 'Alpha Circle', themeKeys: ['weather'] },
          { key: 'beta', title: 'Beta Story', themeKeys: ['weather'] },
        ],
      },
    });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Open Vault drawer and verify ARIA attributes (no conflicting aria-pressed, has aria-controls)
    const vaultToggle = screen.getByRole('button', { name: /^vault$/i });
    expect(vaultToggle).not.toHaveAttribute('aria-pressed');
    expect(vaultToggle).toHaveAttribute('aria-controls', 'timetable-vault-drawer');

    await user.click(vaultToggle);
    const drawer = await screen.findByTestId('timetable-library-drawer');
    expect(drawer).toHaveAttribute('id', 'timetable-vault-drawer');

    // Schedule Alpha Circle and Beta Story into Mon 08:30–09:00 Circle Time using Schedule… button
    const alphaScheduleBtn = await within(drawer).findByRole('button', {
      name: /schedule alpha circle into a slot/i,
    });
    await user.click(alphaScheduleBtn);
    const scheduleMenu = await screen.findByTestId('drawer-schedule-menu');
    await user.click(
      within(scheduleMenu).getByRole('menuitem', {
        name: /schedule into monday 08:30–09:00 circle time/i,
      })
    );

    const getSlot = (rowIdx: number, weekday: number) =>
      within(screen.getAllByTestId('timetable-row')[rowIdx])
        .getAllByTestId('timetable-slot')
        .find((el) => el.getAttribute('data-weekday') === String(weekday))!;

    await waitFor(() => {
      expect(within(getSlot(0, 1)).getAllByTestId('timetable-item-chip')).toHaveLength(1);
    });

    const betaScheduleBtn = within(drawer).getByRole('button', {
      name: /schedule beta story into a slot/i,
    });
    await user.click(betaScheduleBtn);
    const betaMenu = await screen.findByTestId('drawer-schedule-menu');
    await user.click(
      within(betaMenu).getByRole('menuitem', {
        name: /schedule into monday 08:30–09:00 circle time/i,
      })
    );

    await waitFor(() => {
      const chips = within(getSlot(0, 1)).getAllByTestId('timetable-item-chip');
      expect(chips).toHaveLength(2);
      expect(chips[0]).toHaveTextContent('Alpha Circle');
      expect(chips[1]).toHaveTextContent('Beta Story');
    });

    // Focus search input inside drawer and press Escape -> drawer closes
    const drawerSearch = within(drawer).getByLabelText(/search vault/i);
    drawerSearch.focus();
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('timetable-library-drawer')).not.toBeInTheDocument();
    });

    // Reorder Beta Story up via chip ⋯ menu
    await user.click(
      within(getSlot(0, 1)).getByRole('button', { name: /actions for beta story/i })
    );
    const betaChipMenu = await screen.findByTestId('chip-actions-menu');
    await user.click(within(betaChipMenu).getByRole('menuitem', { name: /^move up$/i }));

    await waitFor(() => {
      const chips = within(getSlot(0, 1)).getAllByTestId('timetable-item-chip');
      expect(chips[0]).toHaveTextContent('Beta Story');
      expect(chips[1]).toHaveTextContent('Alpha Circle');
    });

    // Move Alpha Circle to Tuesday 10:30–11:15 P.E. via Move to Slot…
    await user.click(
      within(getSlot(0, 1)).getByRole('button', { name: /actions for alpha circle/i })
    );
    const alphaChipMenu = await screen.findByTestId('chip-actions-menu');
    await user.click(within(alphaChipMenu).getByRole('menuitem', { name: /move to slot/i }));
    const slotList = await within(alphaChipMenu).findByTestId('chip-move-slot-list');
    await user.click(
      within(slotList).getByRole('menuitem', { name: /move to tuesday 10:30–11:15 p\.e\./i })
    );

    await waitFor(() => {
      expect(within(getSlot(0, 1)).getAllByTestId('timetable-item-chip')).toHaveLength(1);
      expect(within(getSlot(1, 2)).getByText('Alpha Circle')).toBeInTheDocument();
    });

    // Move Beta Story to Unscheduled Tray via chip menu
    await user.click(
      within(getSlot(0, 1)).getByRole('button', { name: /actions for beta story/i })
    );
    const moveTrayMenu = await screen.findByTestId('chip-actions-menu');
    await user.click(
      within(moveTrayMenu).getByRole('menuitem', { name: /move to unscheduled tray/i })
    );

    await waitFor(() => {
      expect(within(getSlot(0, 1)).queryAllByTestId('timetable-item-chip')).toHaveLength(0);
      const tray = screen.getByTestId('timetable-unscheduled-tray');
      expect(within(tray).getByText('Beta Story')).toBeInTheDocument();
    });

    // Verify polite live announcer updated
    await waitFor(() => {
      expect(screen.getByTestId('timetable-live-announcer')).toHaveTextContent(
        /moved item to unscheduled tray/i
      );
    });
  });

  it('guards unsaved Schedule Template edits with inline discard confirmation and supports ArrowDown/Enter selection in Slot Picker (F9)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableModalAndPickerVault',
      seed: {
        lessons: [
          { key: 'first', title: 'Aardvark Welcome' },
          { key: 'second', title: 'Balloon Song' },
        ],
      },
    });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Open Schedule Template modal, make an edit, press Escape -> discard confirm bar appears
    await user.click(screen.getByRole('button', { name: /edit schedule template/i }));
    const modal = await screen.findByRole('dialog', { name: /edit schedule template/i });
    const row1Label = within(modal).getByLabelText(/row 1 default label/i);
    await user.type(row1Label, ' Edited');

    await user.keyboard('{Escape}');
    const discardBar = await within(modal).findByTestId('template-discard-confirm');
    expect(discardBar).toHaveTextContent(/discard unsaved schedule template changes/i);

    // Click Keep editing -> stays open and preserves edit
    await user.click(within(discardBar).getByRole('button', { name: /keep editing/i }));
    expect(within(modal).queryByTestId('template-discard-confirm')).not.toBeInTheDocument();
    expect(within(modal).getByLabelText(/row 1 default label/i)).toHaveValue('Circle Time Edited');

    // Click Cancel -> discard confirm appears again -> click Discard changes -> modal closes
    await user.click(within(modal).getByRole('button', { name: /^cancel$/i }));
    const discardBarAgain = await within(modal).findByTestId('template-discard-confirm');
    await user.click(within(discardBarAgain).getByRole('button', { name: /discard changes/i }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /edit schedule template/i })).not.toBeInTheDocument();
    });

    // Slot Picker keyboard navigation: ArrowDown highlights rows, Enter selects active row
    const getMonSlot = () =>
      within(screen.getAllByTestId('timetable-row')[0]).getAllByTestId('timetable-slot')[0];
    await user.click(
      within(getMonSlot()).getByRole('button', { name: /add item to mon circle time/i })
    );
    const picker = await screen.findByTestId('slot-picker-popover');
    await within(picker).findByRole('button', { name: /balloon song/i });
    const searchInput = within(picker).getByLabelText(/search lessons, assets, and asset groups/i);
    expect(document.activeElement).toBe(searchInput);

    const itemButtons = Array.from(picker.querySelectorAll<HTMLButtonElement>('button[data-active]'));
    expect(itemButtons).toHaveLength(2);
    const secondTitle = itemButtons[1].textContent?.includes('Balloon Song')
      ? 'Balloon Song'
      : 'Aardvark Welcome';

    await user.keyboard('{ArrowDown}');
    expect(itemButtons[0]).toHaveAttribute('data-active', 'true');
    await user.keyboard('{ArrowDown}');
    expect(itemButtons[1]).toHaveAttribute('data-active', 'true');

    await user.keyboard('{Enter}');
    await waitFor(() => {
      expect(screen.queryByTestId('slot-picker-popover')).not.toBeInTheDocument();
      expect(within(getMonSlot()).getByText(secondTitle)).toBeInTheDocument();
    });
  });

  it('dismisses template-differs-banner via Keep as is for the current week only (F21)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableBannerDismissVault',
      seed: {
        lessons: [{ key: 'l1', title: 'Morning Song' }],
      },
    });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Materialize current week by setting a week note
    const noteInput = screen.getByLabelText(/week title or note/i);
    await user.type(noteInput, 'Materialized Week{Enter}');
    await waitFor(() => {
      expect(noteInput).toHaveValue('Materialized Week');
    });

    // Edit Schedule Template to trigger template-differs-banner
    await user.click(screen.getByRole('button', { name: /edit schedule template/i }));
    const modal = await screen.findByRole('dialog', { name: /edit schedule template/i });
    await user.click(within(modal).getByRole('button', { name: /add time row/i }));
    await user.click(within(modal).getByRole('button', { name: /save schedule template/i }));

    const banner = await screen.findByTestId('template-differs-banner');
    const keepAsIsBtn = within(banner).getByRole('button', {
      name: /dismiss schedule template notice for this week/i,
    });
    expect(keepAsIsBtn).toHaveTextContent('Keep as is');

    await user.click(keepAsIsBtn);
    await waitFor(() => {
      expect(screen.queryByTestId('template-differs-banner')).not.toBeInTheDocument();
    });
  });

  it('enforces direct list -> listitem hierarchy in Unscheduled Tray, group role and contextual labels on Slots, and Theme sr-only text on chips (F10, F25)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableAriaStructureVault',
      seed: {
        themes: [{ key: 'seasons', name: 'Weather & Seasons', icon: 'sun', color: 'sky' }],
        lessons: [{ key: 'l1', title: 'Cloud Song', themeKeys: ['seasons'] }],
      },
    });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Slot uses role="group" (not landmark region) and has contextual aria-labels on all 3 header buttons
    const monSlot = within(screen.getAllByTestId('timetable-row')[0]).getAllByTestId(
      'timetable-slot'
    )[0];
    expect(monSlot).toHaveAttribute('role', 'group');
    expect(monSlot).toHaveAttribute('aria-label', 'Mon Circle Time Slot');
    expect(
      within(monSlot).getByRole('button', { name: 'Override Mon Circle Time Slot' })
    ).toHaveAttribute('aria-haspopup', 'dialog');
    expect(
      within(monSlot).getByRole('button', { name: 'Add note to Mon Circle Time' })
    ).toBeInTheDocument();
    expect(
      within(monSlot).getByRole('button', { name: 'Add item to Mon Circle Time' })
    ).toHaveAttribute('aria-haspopup', 'dialog');

    // Add item to Unscheduled Tray and verify direct role="list" -> role="listitem" children & Theme sr-only text
    const tray = screen.getByTestId('timetable-unscheduled-tray');
    await user.click(within(tray).getByRole('button', { name: /add unscheduled item/i }));
    const picker = await screen.findByTestId('slot-picker-popover');
    await user.click(await within(picker).findByRole('button', { name: /cloud song/i }));

    await waitFor(() => {
      const list = within(tray).getByRole('list');
      const directChildren = Array.from(list.children);
      expect(directChildren).toHaveLength(1);
      expect(directChildren[0]).toHaveAttribute('role', 'listitem');
      const chip = within(list).getByTestId('timetable-item-chip');
      expect(chip).not.toHaveAttribute('role', 'listitem');
      expect(chip).toHaveTextContent('Theme: Weather & Seasons');
    });
  });
});
