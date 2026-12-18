/**
 * A prompt typed on Home, handed to the Assistant screen in the same tab.
 *
 * It is a one-shot draft, not a secret: `sessionStorage` only, read and removed by the Assistant
 * screen on its first render. Nothing is written when storage is unavailable; the person then
 * types the prompt again.
 */
import type { KeyValueStore } from './connection';

const KEY = 'contentera.agent-handoff';

function defaultStore(): KeyValueStore | null {
  try {
    return typeof sessionStorage === 'undefined' ? null : sessionStorage;
  } catch {
    return null;
  }
}

/** Keep `text` for the next render of the Assistant screen. Blank prompts are dropped. */
export function saveHandoff(text: string, store: KeyValueStore | null = defaultStore()): void {
  const prompt = text.trim();
  try {
    if (!prompt) store?.removeItem(KEY);
    else store?.setItem(KEY, prompt);
  } catch {
    /* storage unavailable: the prompt is simply lost */
  }
}

/** The prompt Home left, or '' when there is none. Reading it removes it, so it is sent once. */
export function takeHandoff(store: KeyValueStore | null = defaultStore()): string {
  try {
    const prompt = store?.getItem(KEY) ?? '';
    store?.removeItem(KEY);
    return prompt;
  } catch {
    return '';
  }
}
