/**
 * Colour theme: follow the system, or pin light or dark. The choice is stored in localStorage
 * (it is not sensitive) and applied as `data-theme` on <html>, which tokens.css reads.
 */

export type ThemeChoice = 'system' | 'light' | 'dark';

export const THEME_KEY = 'contentera.theme';
export const THEME_CHOICES: readonly ThemeChoice[] = ['system', 'light', 'dark'];

export function parseTheme(value: string | null | undefined): ThemeChoice {
  return value === 'light' || value === 'dark' ? value : 'system';
}

function storage(): Storage | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage;
  } catch {
    return null;
  }
}

function apply(choice: ThemeChoice) {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  if (choice === 'system') root.removeAttribute('data-theme');
  else root.setAttribute('data-theme', choice);
}

class ThemeStore {
  choice = $state<ThemeChoice>(parseTheme(storage()?.getItem(THEME_KEY)));

  constructor() {
    apply(this.choice);
  }

  set(choice: ThemeChoice) {
    this.choice = choice;
    const s = storage();
    if (choice === 'system') s?.removeItem(THEME_KEY);
    else s?.setItem(THEME_KEY, choice);
    apply(choice);
  }
}

export const theme = new ThemeStore();
