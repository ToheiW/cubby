export interface ThemeIconOption {
  id: string;
  label: string;
}

export interface ThemeColorOption {
  id: string;
  label: string;
  swatchClass: string;
  iconClass: string;
  badgeBgClass: string;
  badgeTextClass: string;
}

export const THEME_ICONS: readonly ThemeIconOption[] = [
  { id: 'ear', label: 'Senses' },
  { id: 'sun', label: 'Weather' },
  { id: 'music', label: 'Music' },
  { id: 'palette', label: 'Art & Craft' },
  { id: 'leaf', label: 'Nature' },
  { id: 'paw-print', label: 'Animals' },
  { id: 'book-open', label: 'Stories' },
  { id: 'globe', label: 'World' },
  { id: 'sparkles', label: 'Celebration' },
  { id: 'apple', label: 'Food' },
  { id: 'heart', label: 'Feelings' },
  { id: 'puzzle', label: 'Games' },
  { id: 'rocket', label: 'Science' },
  { id: 'shapes', label: 'Shapes' },
  { id: 'cloud-rain', label: 'Water & Sky' },
  { id: 'folder', label: 'General' },
] as const;

export const THEME_COLORS: readonly ThemeColorOption[] = [
  {
    id: 'amber',
    label: 'Amber',
    swatchClass: 'bg-amber-400',
    iconClass: 'text-amber-400',
    badgeBgClass: 'bg-amber-500/15',
    badgeTextClass: 'text-amber-600',
  },
  {
    id: 'emerald',
    label: 'Emerald',
    swatchClass: 'bg-emerald-400',
    iconClass: 'text-emerald-400',
    badgeBgClass: 'bg-emerald-500/15',
    badgeTextClass: 'text-emerald-600',
  },
  {
    id: 'sky',
    label: 'Sky',
    swatchClass: 'bg-sky-400',
    iconClass: 'text-sky-400',
    badgeBgClass: 'bg-sky-500/15',
    badgeTextClass: 'text-sky-600',
  },
  {
    id: 'rose',
    label: 'Rose',
    swatchClass: 'bg-rose-400',
    iconClass: 'text-rose-400',
    badgeBgClass: 'bg-rose-500/15',
    badgeTextClass: 'text-rose-600',
  },
  {
    id: 'violet',
    label: 'Violet',
    swatchClass: 'bg-violet-400',
    iconClass: 'text-violet-400',
    badgeBgClass: 'bg-violet-500/15',
    badgeTextClass: 'text-violet-600',
  },
  {
    id: 'orange',
    label: 'Orange',
    swatchClass: 'bg-orange-400',
    iconClass: 'text-orange-400',
    badgeBgClass: 'bg-orange-500/15',
    badgeTextClass: 'text-orange-600',
  },
  {
    id: 'teal',
    label: 'Teal',
    swatchClass: 'bg-teal-400',
    iconClass: 'text-teal-400',
    badgeBgClass: 'bg-teal-500/15',
    badgeTextClass: 'text-teal-600',
  },
  {
    id: 'pink',
    label: 'Pink',
    swatchClass: 'bg-pink-400',
    iconClass: 'text-pink-400',
    badgeBgClass: 'bg-pink-500/15',
    badgeTextClass: 'text-pink-600',
  },
  {
    id: 'blue',
    label: 'Blue',
    swatchClass: 'bg-blue-400',
    iconClass: 'text-blue-400',
    badgeBgClass: 'bg-blue-500/15',
    badgeTextClass: 'text-blue-600',
  },
  {
    id: 'lime',
    label: 'Lime',
    swatchClass: 'bg-lime-400',
    iconClass: 'text-lime-400',
    badgeBgClass: 'bg-lime-500/15',
    badgeTextClass: 'text-lime-600',
  },
] as const;

export const DEFAULT_THEME_ICON = 'ear';
export const DEFAULT_THEME_COLOR = 'amber';

export function getThemeColorOption(colorId: string): ThemeColorOption {
  return THEME_COLORS.find((c) => c.id === colorId) ?? THEME_COLORS[0];
}
