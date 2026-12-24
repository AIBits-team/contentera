/** Runs custom code that waited for the visitor. Published pages keep it in templates, where nothing runs. */
let ready = false,
  complete = false,
  patched = false;

export function watchLoading() {
  document.addEventListener('DOMContentLoaded', () => (ready = true));
  window.addEventListener('load', () => (complete = true));
}
/** Much code starts at the end of loading. That moment has passed when the visitor answers, so it gets its turn at once.
 * A file can also arrive after that moment, so this looks each time. */
function catchUp() {
  if (patched) return;
  patched = true;
  for (const target of [document, window]) {
    const listen = target.addEventListener;
    target.addEventListener = function (this: EventTarget, type: string, run: EventListenerOrEventListenerObject | null, options?: boolean | AddEventListenerOptions) {
      if (!((type === 'DOMContentLoaded' && ready) || (type === 'load' && complete && target === window))) return listen.call(target, type, run as EventListener, options);
      const event = new Event(type);
      setTimeout(() => (typeof run === 'function' ? run.call(target, event) : run?.handleEvent(event)));
    } as typeof target.addEventListener;
  }
}
async function insert(template: HTMLTemplateElement) {
  // A browser never runs scripts that it parsed inside a template in their order, so each one is made again.
  const scripts = [...template.content.querySelectorAll('script')]
    .filter((s) => /^$|javascript|^module$/i.test(s.type))
    .map((old) => {
      const script = document.createElement('script');
      for (const { name, value } of old.attributes) script.setAttribute(name, value);
      script.text = old.text;
      // On the test page: its lines count from here now, not from the start of the page.
      if (script.dataset.code) script.dataset.code = script.dataset.code.split(':', 2).join(':');
      const place = document.createComment('');
      old.replaceWith(place);
      return { script, place };
    });
  catchUp();
  template.replaceWith(template.content);
  for (const { script, place } of scripts) {
    script.async = script.hasAttribute('async');
    const wait = script.src && !script.async;
    const done = new Promise((next) => {
      for (const name of ['load', 'error']) script.addEventListener(name, next);
    });
    place.replaceWith(script);
    if (wait) await done;
  }
}
export function runCode(allowed: (need: string) => boolean) {
  for (const t of document.querySelectorAll<HTMLTemplateElement>('template[data-wait]')) if (allowed(t.dataset.wait!)) void insert(t);
}
