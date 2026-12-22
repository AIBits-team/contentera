// @vitest-environment jsdom
import { flushSync, mount, unmount, type Component } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import ButtonControls from './ButtonControls.svelte';
import SectionControls from './SectionControls.svelte';
import ThemePanel from './ThemePanel.svelte';
import UpgradeDesign from './UpgradeDesign.svelte';
import { defaults } from './catalog';
import { row } from './grid';
import { section, starter } from './site';
import { upgrade } from './upgrade';

let mounted: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (mounted) void unmount(mounted);
  mounted = null;
  document.body.replaceChildren();
});
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function render(component: Component<any>, props: Record<string, unknown>) {
  mounted = mount(component, { target: document.body, props });
  flushSync();
}
function press(name: string) {
  const all = [...document.querySelectorAll('button')];
  all.find((b) => b.textContent?.trim().endsWith(name))!.click();
  flushSync();
}
function set(selector: string, value: string) {
  const field = document.querySelector<HTMLInputElement | HTMLSelectElement>(selector)!;
  field.value = value;
  field.dispatchEvent(new Event('change', { bubbles: true }));
  flushSync();
}

it('keeps an unfinished button in the form and saves it once it works', () => {
  const site = upgrade(starter(), 'Kyoto');
  const page = site.pages[4];
  const save = vi.fn();
  render(ButtonControls, { block: page.blocks[1], page, pages: site.pages, save });
  press('Add button');
  expect(save).toHaveBeenLastCalledWith([{ label: 'Home', kind: 'page', to: site.pages[0].id }]);
  save.mockClear();
  set('select', 'web');
  expect(save).not.toHaveBeenCalled();
  expect(document.querySelector('[role=alert]')?.textContent).toContain('HTTPS');
  set('input[type=url]', 'https://example.org/');
  expect(save).toHaveBeenLastCalledWith([{ label: 'Home', kind: 'web', to: 'https://example.org/' }]);
  expect(document.querySelector('[role=alert]')).toBeNull();
});
it('replaces a picture when a section color is chosen', () => {
  const save = vi.fn();
  render(SectionControls, {
    grid: { ...row([12], 1), band: { image: 'pic', shade: 60, space: 'large' } },
    blocks: [section('Hero')],
    theme: defaults,
    save,
    image: vi.fn()
  });
  press('Dark');
  expect(save).toHaveBeenLastCalledWith({ tone: 'ink', space: 'large' });
  press('Reset section style');
  expect(save).toHaveBeenLastCalledWith();
});
it('keeps the new design when the theme changes or resets', () => {
  const save = vi.fn();
  render(ThemePanel, { value: { ...defaults, look: 2 }, save });
  press('Indigo');
  expect(save.mock.lastCall![0].look).toBe(2);
  press('Reset site theme');
  expect(save).toHaveBeenLastCalledWith({ ...defaults, look: 2 });
});
it('shows both designs and changes nothing until the new one is accepted', () => {
  const site = starter();
  const before = JSON.stringify(site);
  const apply = vi.fn();
  render(UpgradeDesign, { site, name: 'Kyoto', index: 0, apply });
  expect(document.querySelectorAll('.site')).toHaveLength(2);
  expect(document.querySelectorAll('.site.fresh')).toHaveLength(1);
  expect(apply).not.toHaveBeenCalled();
  press('Use the new design');
  expect(apply.mock.lastCall![0]).toEqual(upgrade(site, 'Kyoto'));
  expect(JSON.stringify(site)).toBe(before);
});
