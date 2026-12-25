/** Runs the code of elements, sends their events and opens Code widgets, on published pages of both engines. */
import type { Moment, Signal } from './element';
import type { Choice } from './consent';
import type { Purpose } from './connections';

type Tell = (message: Record<string, unknown>) => void;
type Entry = [node: string, on: Moment, run: (element: HTMLElement, event?: Event) => Promise<unknown>];
type Page = Window & {
  /** Each script adds its function here, before or after this file has loaded. */
  elementCode?: { push: (entry: Entry) => unknown } & Partial<Iterable<Entry>>;
  /** Names the element while its error is reported, for the test page. */
  elementFailed?: string;
};

/** The button or the picture inside a section, or the section itself. */
const partOf = (section: HTMLElement) => section.querySelector<HTMLElement>('[data-part]') ?? section;
function when(on: Moment, element: HTMLElement, go: (event?: Event) => void) {
  if (on === 'click') element.addEventListener('click', go);
  else if (on === 'load') go();
  else {
    const seen = new IntersectionObserver(
      (entries) => {
        if (!entries.some((e) => e.isIntersecting)) return;
        seen.disconnect();
        go();
      },
      { rootMargin: '0px 0px -10%' }
    );
    seen.observe(element);
  }
}
export function runElements(tell: Tell) {
  const page = window as Page;
  const start = ([node, on, run]: Entry) => {
    const section = document.querySelector<HTMLElement>('[data-node="' + node + '"]');
    if (!section) return;
    const element = partOf(section);
    when(on, element, (event) => {
      tell({ kind: 'ran', id: node });
      run(element, event).catch((e) => {
        page.elementFailed = node;
        reportError(e);
        delete page.elementFailed;
      });
    });
  };
  const waiting = [...((page.elementCode as Iterable<Entry> | undefined) ?? [])];
  page.elementCode = { push: start };
  waiting.forEach(start);
}
export function watchEvents(send: (name: string) => void) {
  for (const section of document.querySelectorAll<HTMLElement>('[data-events]'))
    for (const { on, name } of JSON.parse(section.dataset.events!) as Signal[]) when(on, partOf(section), () => send(name));
}
/** Opens the boxes that the visitor allows now. */
export function openBoxes(choice: Choice) {
  for (const wait of document.querySelectorAll<HTMLElement>('[data-box-wait]')) {
    if (!choice[wait.dataset.boxWait as Purpose]) continue;
    const later = wait.nextElementSibling as HTMLTemplateElement;
    const focused = wait.contains(document.activeElement);
    wait.remove();
    const frame = later.content.querySelector('iframe')!;
    later.replaceWith(later.content);
    if (focused) frame.focus();
  }
}
/** A box tells its height, and on the test page its errors. It can say nothing else. */
export function watchBoxes(accept: (purpose: Purpose) => void, tell: Tell) {
  addEventListener('message', ({ data, source }) => {
    if (!data || typeof data !== 'object' || !('box' in data || 'boxError' in data)) return;
    const frame = [...document.querySelectorAll<HTMLIFrameElement>('iframe[data-box]')].find((f) => f.contentWindow === source);
    if (!frame) return;
    const id = frame.closest<HTMLElement>('[data-node]')?.dataset.node;
    if ('boxError' in data)
      return tell({ kind: 'error', id, line: typeof data.line === 'number' && data.line > 0 ? data.line : undefined, text: String(data.boxError) });
    if (data.ready) tell({ kind: 'ran', id });
    if (frame.dataset.box === 'fits' && Number.isFinite(data.box)) frame.style.height = Math.min(Math.max(Math.ceil(data.box), 1), 6000) + 'px';
  });
  document.addEventListener('click', (e) => {
    const wait = e.target instanceof Element && e.target.closest('button') && e.target.closest<HTMLElement>('[data-box-wait]');
    if (wait) accept(wait.dataset.boxWait as Purpose);
  });
}
