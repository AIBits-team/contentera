// @vitest-environment jsdom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, it } from 'vitest';
import VersionDiff from './VersionDiff.svelte';

let component: ReturnType<typeof mount>;
afterEach(async () => {
  await unmount(component);
  document.body.replaceChildren();
});

function compare(before: Record<string, unknown>, after: Record<string, unknown>, fields: string[]) {
  const item = { id: 'post', created_at: '', updated_at: '' };
  component = mount(VersionDiff, {
    target: document.body,
    props: { published: { ...item, ...before }, pending: { ...item, ...after }, fields }
  });
  flushSync();
  return [...document.querySelectorAll('dd')].map(cell => cell.textContent);
}

it('shows only fields reported by the server, in published and pending order', () => {
  expect(compare({ title: 'old', secret: 'hidden' }, { title: 'new', secret: 'private' }, ['title']))
    .toEqual(['"old"', '"new"']);
  expect(document.body.textContent).not.toMatch(/secret|hidden|private/);
  expect([...document.querySelectorAll('dt')].map(node => node.textContent)).toEqual(['Published', 'Pending']);
});

it('distinguishes empty, missing, null and falsy values', () => {
  expect(compare({ a: false, b: 0 }, { a: null, b: '', c: 'null' }, ['a', 'b', 'c']))
    .toEqual(['false', 'null', '0', '""', 'Unavailable', '"null"']);
});

it('renders structured values and markup as text', () => {
  const payload = { tags: ['<img src=x>'] };
  expect(compare({ meta: [] }, { meta: payload }, ['meta'])).toEqual(['[]', JSON.stringify(payload, null, 2)]);
  expect(document.querySelector('img')).toBeNull();
});

it('explains an empty comparison without exposing hidden values', () => {
  expect(compare({}, { body: 'hidden' }, [])).toEqual([]);
  expect(document.body.textContent).toContain('No changed fields are visible');
  expect(document.body.textContent).not.toContain('hidden');
});
