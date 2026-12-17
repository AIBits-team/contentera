// @vitest-environment jsdom
import { createRawSnippet, flushSync, mount, unmount, type Component, type Snippet } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { THEME_KEY, parseTheme, theme } from '#lib/stores/theme.svelte.ts';
import { MAX_TOASTS, toasts } from '#lib/stores/toasts.svelte.ts';
import Alert from './Alert.svelte';
import Button from './Button.svelte';
import DataTable from './DataTable.svelte';
import Dialog from './Dialog.svelte';
import EmptyState from './EmptyState.svelte';
import Field from './Field.svelte';
import Toaster from './Toaster.svelte';

let mounted: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (mounted) void unmount(mounted);
  mounted = null;
  document.body.replaceChildren();
  toasts.clear();
});

// eslint-disable-next-line @typescript-eslint/no-explicit-any
function render(component: Component<any>, props: Record<string, unknown>) {
  mounted = mount(component, { target: document.body, props });
  flushSync();
}

const $ = <T extends Element>(sel: string) => document.querySelector(sel) as T;
const $$ = <T extends Element>(sel: string) => [...document.querySelectorAll(sel)] as T[];
const text = (html: string): Snippet => createRawSnippet(() => ({ render: () => `<span>${html}</span>` }));

describe('Button', () => {
  it('renders a button of type button with the variant class', () => {
    const onclick = vi.fn();
    render(Button, { variant: 'primary', onclick, children: text('Save') });
    const b = $<HTMLButtonElement>('button');
    expect(b.type).toBe('button');
    expect(b.className).toContain('primary');
    b.click();
    expect(onclick).toHaveBeenCalledOnce();
  });

  it('is disabled, busy and announces it while busy', () => {
    const onclick = vi.fn();
    render(Button, { busy: true, busyLabel: 'Saving', onclick, children: text('Save') });
    const b = $<HTMLButtonElement>('button');
    expect(b.disabled).toBe(true);
    expect(b.getAttribute('aria-busy')).toBe('true');
    expect(b.querySelector('[role=status]')?.textContent).toBe('Saving');
    b.click();
    expect(onclick).not.toHaveBeenCalled();
  });

  it('renders a link when href is set', () => {
    render(Button, { href: '/content', size: 'sm', children: text('Go') });
    const a = $<HTMLAnchorElement>('a');
    expect(a.getAttribute('href')).toBe('/content');
    expect(a.className).toContain('button');
    expect(a.className).toContain('small');
    expect($('button')).toBeNull();
  });
});

describe('Field', () => {
  const control = createRawSnippet((attrs: () => Record<string, unknown>) => ({
    render: () => '<input />',
    setup: (el) => {
      for (const [k, v] of Object.entries(attrs())) {
        if (v !== undefined && v !== false) (el as HTMLElement).setAttribute(k, v === true ? '' : String(v));
      }
    }
  }));

  it('ties the label, hint and error to the control', () => {
    render(Field, { label: 'Slug', hint: 'Lower case', error: 'Taken', required: true, id: 'slug', control });
    const input = $<HTMLInputElement>('input');
    expect($('label').getAttribute('for')).toBe('slug');
    expect(input.id).toBe('slug');
    expect(input.getAttribute('aria-invalid')).toBe('true');
    expect(input.hasAttribute('required')).toBe(true);
    const described = input.getAttribute('aria-describedby')!.split(' ');
    expect(described.map((id) => document.getElementById(id)?.textContent)).toEqual(['Lower case', 'Taken']);
  });

  it('has no invalid state or description without hint and error', () => {
    render(Field, { label: 'Name', control });
    const input = $<HTMLInputElement>('input');
    expect(input.id).not.toBe('');
    expect($('label').getAttribute('for')).toBe(input.id);
    expect(input.hasAttribute('aria-invalid')).toBe(false);
    expect(input.hasAttribute('aria-describedby')).toBe(false);
  });
});

describe('Alert', () => {
  it('uses role alert for danger and warn, status otherwise', () => {
    render(Alert, { tone: 'danger', title: 'Could not save', children: text('Slug taken') });
    expect($('[role=alert]').textContent).toContain('Could not save');
    void unmount(mounted!);
    render(Alert, { tone: 'ok', children: text('Saved') });
    expect($('[role=status]').textContent).toContain('Saved');
    expect($('[role=alert]')).toBeNull();
  });

  it('shows a dismiss button only with ondismiss', () => {
    const ondismiss = vi.fn();
    render(Alert, { ondismiss, children: text('x') });
    $<HTMLButtonElement>('button[aria-label=Dismiss]').click();
    expect(ondismiss).toHaveBeenCalledOnce();
  });
});

describe('Dialog', () => {
  it('opens, is named by its title, and closes through the close button', () => {
    const onclose = vi.fn();
    render(Dialog, { open: true, title: 'Rename', onclose, children: text('body') });
    const d = $<HTMLDialogElement>('dialog');
    expect(d.hasAttribute('open')).toBe(true);
    expect(document.getElementById(d.getAttribute('aria-labelledby')!)?.textContent).toBe('Rename');
    $<HTMLButtonElement>('button[aria-label=Close]').click();
    expect(onclose).toHaveBeenCalledOnce();
  });

  it('stays closed when open is false and can hide the close button', () => {
    render(Dialog, { open: false, title: 'x', onclose: () => {}, hideClose: true });
    expect($('dialog').hasAttribute('open')).toBe(false);
    expect($('button[aria-label=Close]')).toBeNull();
  });
});

describe('DataTable', () => {
  const columns = [
    { key: 'name', label: 'Name' },
    { key: 'views', label: 'Views', align: 'end' }
  ];

  it('renders a captioned table with scoped headers and plain cells', () => {
    const rows = [
      { id: 1, name: 'Hello', views: 3 },
      { id: 2, name: 'World', views: null }
    ];
    render(DataTable, { caption: 'Articles', columns, rows, rowKey: (r: { id: number }) => r.id });
    expect($('caption').textContent).toBe('Articles');
    expect($('caption').className).toContain('visually-hidden');
    expect($$('th').map((th) => th.getAttribute('scope'))).toEqual(['col', 'col']);
    expect($$('tbody tr').map((tr) => [...tr.querySelectorAll('td')].map((td) => td.textContent?.trim()))).toEqual([
      ['Hello', '3'],
      ['World', '']
    ]);
  });

  it('shows the empty text, or a loading spinner, in one full-width row', () => {
    render(DataTable, { caption: 'Users', columns, rows: [], rowKey: () => 0, emptyText: 'No users.' });
    const td = $<HTMLTableCellElement>('tbody td');
    expect(td.colSpan).toBe(2);
    expect(td.textContent).toBe('No users.');
    void unmount(mounted!);
    render(DataTable, { caption: 'Users', columns, rows: [], rowKey: () => 0, loading: true });
    expect($('table').getAttribute('aria-busy')).toBe('true');
    expect($('tbody [role=status]').textContent).toBe('Loading Users');
  });

  it('renders the empty snippet instead of the table', () => {
    render(DataTable, { caption: 'Users', columns, rows: [], rowKey: () => 0, empty: text('Invite someone') });
    expect($('table')).toBeNull();
    expect(document.body.textContent).toContain('Invite someone');
  });
});

describe('EmptyState', () => {
  it('shows the title, description and action', () => {
    render(EmptyState, { title: 'No tokens', description: 'Create one', action: text('<button>Create</button>') });
    expect(document.body.textContent).toContain('No tokens');
    expect(document.body.textContent).toContain('Create one');
    expect($('button')).not.toBeNull();
  });
});

describe('toasts', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('renders toasts in a live region and removes them after the timeout', () => {
    render(Toaster, {});
    expect($('[data-testid=toaster]').getAttribute('aria-live')).toBe('polite');
    toasts.ok('Saved.');
    flushSync();
    expect($$<HTMLElement>('[data-testid=toast]').map((t) => t.dataset.tone)).toEqual(['ok']);
    vi.advanceTimersByTime(5000);
    flushSync();
    expect($$('[data-testid=toast]')).toHaveLength(0);
  });

  it('keeps errors until dismissed, as alerts', () => {
    render(Toaster, {});
    toasts.error('Offline.');
    flushSync();
    vi.advanceTimersByTime(60_000);
    flushSync();
    const t = $<HTMLElement>('[data-testid=toast]');
    expect(t.getAttribute('role')).toBe('alert');
    t.querySelector('button')!.click();
    flushSync();
    expect($$('[data-testid=toast]')).toHaveLength(0);
  });

  it('keeps at most MAX_TOASTS, dropping the oldest', () => {
    for (let i = 0; i < MAX_TOASTS + 2; i++) toasts.push(`t${i}`);
    expect(toasts.items.map((t) => t.message)).toEqual(
      Array.from({ length: MAX_TOASTS }, (_, i) => `t${i + 2}`)
    );
  });
});

describe('theme', () => {
  afterEach(() => theme.set('system'));

  it('parses stored values, defaulting to system', () => {
    expect(parseTheme('dark')).toBe('dark');
    expect(parseTheme('light')).toBe('light');
    expect(parseTheme('purple')).toBe('system');
    expect(parseTheme(null)).toBe('system');
  });

  it('pins a theme on <html> and in storage, and system clears both', () => {
    theme.set('dark');
    expect(document.documentElement.dataset.theme).toBe('dark');
    expect(localStorage.getItem(THEME_KEY)).toBe('dark');
    theme.set('system');
    expect(document.documentElement.hasAttribute('data-theme')).toBe(false);
    expect(localStorage.getItem(THEME_KEY)).toBeNull();
  });
});
