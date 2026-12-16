import { setTheme } from '@tauri-apps/api/app';

const storageKey = 'prometheia.appearance';
const systemTheme = window.matchMedia('(prefers-color-scheme: dark)');
export const appearanceOptions = [
  ['system', 'System'],
  ['light', 'Light'],
  ['dark', 'Dark'],
  ['sepia', 'Sepia'],
];

export let appearance = 'system';
try {
  const saved = localStorage.getItem(storageKey);
  if (appearanceOptions.some(([value]) => value === saved)) appearance = saved;
} catch { /* Use the system theme if storage is unavailable. */ }

function applyAppearance() {
  document.documentElement.dataset.theme = appearance === 'system'
    ? (systemTheme.matches ? 'dark' : 'light')
    : appearance;
}

function applyNativeAppearance() {
  if (!window.__TAURI_INTERNALS__) return;
  const nativeTheme = { system: null, light: 'light', dark: 'dark', sepia: 'light' }[appearance];
  void setTheme(nativeTheme).catch(() => {
    // The interface theme also works without native decoration support.
  });
}

export function setAppearance(value) {
  if (!appearanceOptions.some(([option]) => option === value)) return;
  appearance = value;
  applyAppearance();
  applyNativeAppearance();
  try {
    localStorage.setItem(storageKey, appearance);
  } catch { /* Keep the active choice for this session. */ }
}

applyAppearance();
applyNativeAppearance();
systemTheme.addEventListener('change', applyAppearance);
