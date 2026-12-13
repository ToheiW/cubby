type TimetablePopover =
  | { kind: 'picker' | 'override'; slotKey: string }
  | { kind: 'day-off'; weekday: number }
  | { kind: 'row-menu' | 'edit-row'; rowId: string }
  | { kind: 'extra-day' | 'add-row' | 'copy' | 'week-jump' | 'props' };

export class TimetablePopovers {
  active = $state<TimetablePopover | null>(null);

  toggle(kind: 'week-jump' | 'copy' | 'extra-day' | 'add-row') {
    this.active = this.active?.kind === kind ? null : { kind };
  }

  close(kind?: TimetablePopover['kind']) {
    if (!kind || this.active?.kind === kind) this.active = null;
  }
}
