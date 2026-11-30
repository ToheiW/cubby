import type {
  CreateLessonInput,
  CreateThemeInput,
  LessonDetail,
  LessonSummary,
  NavSelection,
  PropItem,
  StartupVaultState,
  Tag,
  Theme,
  UpdateLessonInput,
  UpdateThemeInput,
  VaultInfo,
} from '$lib/types';

export interface PickFolderOptions {
  title?: string;
}

export interface VaultAdapter {
  getStartupVaultState(): Promise<StartupVaultState>;
  createVault(path: string): Promise<VaultInfo>;
  openVault(path: string): Promise<VaultInfo>;
  pickFolder(options?: PickFolderOptions): Promise<string | null>;
  convertFileSrc(filePath: string): string;
  listThemes(): Promise<Theme[]>;
  createTheme(input: CreateThemeInput): Promise<Theme>;
  updateTheme(input: UpdateThemeInput): Promise<Theme>;
  reorderThemes(orderedIds: string[]): Promise<Theme[]>;
  deleteTheme(id: string): Promise<void>;
  listLessons(filter: NavSelection, tagId?: string | null): Promise<LessonSummary[]>;
  getLesson(id: string): Promise<LessonDetail>;
  createLesson(input: CreateLessonInput): Promise<LessonDetail>;
  updateLesson(input: UpdateLessonInput): Promise<LessonDetail>;
  setLessonThemes(lessonId: string, themeIds: string[]): Promise<LessonDetail>;
  deleteLesson(id: string): Promise<void>;
  listTags(): Promise<Tag[]>;
  attachTagToLesson(lessonId: string, name: string): Promise<LessonDetail>;
  detachTagFromLesson(lessonId: string, tagId: string): Promise<LessonDetail>;
  addProp(lessonId: string, label: string): Promise<PropItem>;
  updateProp(id: string, label: string): Promise<PropItem>;
  reorderProps(lessonId: string, orderedIds: string[]): Promise<PropItem[]>;
  deleteProp(id: string): Promise<void>;
}
