// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mount, unmount, flushSync, tick } from 'svelte';
import Workspace from './Workspace.svelte';
import { guard, type Focus } from './workspace';

let mounted: ReturnType<typeof mount>;
afterEach(async () => {
  await unmount(mounted);
  document.body.replaceChildren();
  vi.useRealTimers();
});
function setup(generate: Focus['generate'] = async () => 'New title') {
  const element = document.createElement('input');
  element.value = 'Original';
  document.body.append(element);
  const target: Focus = {
    element,
    key: 'title',
    label: 'Title',
    before: element.value,
    hints: ['Rewrite'],
    generate,
    apply(next) {
      guard(element.value === 'Original');
      element.value = next;
      return () => {
        guard(element.value === next);
        element.value = 'Original';
      };
    }
  };
  mounted = mount(Workspace, { target: document.body, props: { targets: () => [target] } });
  flushSync();
  return element;
}
async function click(name: string) {
  const button = [...document.querySelectorAll('button')].find(
    (b) => b.textContent.trim() === name || b.getAttribute('aria-label') === name
  );
  expect(button, name).toBeDefined();
  button!.click();
  await tick();
  await tick();
}
it('keeps suggestions separate until approved and supports undo', async () => {
  const el = setup();
  await click('Ask AI');
  await click('Rewrite');
  expect(el.value).toBe('Original');
  await click('Apply');
  expect(el.value).toBe('New title');
  await click('↶ Undo last change');
  expect(el.value).toBe('Original');
});
it('rejects a stale suggestion and preserves the manual edit', async () => {
  const el = setup();
  await click('Ask AI');
  await click('Rewrite');
  el.value = 'Manual';
  await click('Apply');
  expect(el.value).toBe('Manual');
  expect(document.body.textContent).toContain('Content changed');
  await click('Decline');
  expect(el.value).toBe('Manual');
});
it('listening opens only the inline surface after a pause', async () => {
  vi.useFakeTimers();
  const el = setup();
  await click('Listen');
  el.dispatchEvent(new Event('pointerover', { bubbles: true }));
  vi.advanceTimersByTime(460);
  await tick();
  expect(document.querySelector('.aw section.inline')).toBeTruthy();
  expect(document.body.textContent).not.toContain('Activity');
});
it('discards late results after Stop', async () => {
  let finish!: (value: string) => void;
  const el = setup(() => new Promise((resolve) => (finish = resolve)));
  await click('Ask AI');
  await click('Rewrite');
  await click('Stop');
  finish('Late');
  await tick();
  await tick();
  expect(document.querySelector('.aw article')).toBeNull();
  expect(el.value).toBe('Original');
});
