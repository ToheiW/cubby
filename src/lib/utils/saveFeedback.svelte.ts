export interface SaveFeedbackOptions {
  getEntityId: () => string;
  getIsSaving: () => boolean;
  getError: () => string | null;
  durationMs?: number;
}

export interface SaveFeedbackController {
  readonly showSaved: boolean;
}

export function createSaveFeedback(options: SaveFeedbackOptions): SaveFeedbackController {
  const durationMs = options.durationMs ?? 2500;
  let showSaved = $state(false);
  let wasSaving = false;
  let lastEntityId: string | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;

  function clearTimer() {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  }

  $effect(() => {
    const entityId = options.getEntityId();
    const isSaving = options.getIsSaving();
    const error = options.getError();

    if (entityId !== lastEntityId) {
      lastEntityId = entityId;
      wasSaving = false;
      showSaved = false;
      clearTimer();
      return;
    }

    if (isSaving) {
      wasSaving = true;
      showSaved = false;
      clearTimer();
      return;
    }

    if (wasSaving) {
      wasSaving = false;
      if (!error) {
        showSaved = true;
        clearTimer();
        timer = setTimeout(() => {
          showSaved = false;
          timer = null;
        }, durationMs);
      }
    }
  });

  $effect(() => {
    return () => {
      clearTimer();
    };
  });

  return {
    get showSaved() {
      return showSaved;
    },
  };
}
