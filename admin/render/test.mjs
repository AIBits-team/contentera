/** Runs first on the test page of Studio, and tells Studio which code failed and where. */
const { test } = document.documentElement.dataset;
// A sealed page stands in a frame of its own inside the one that Studio has.
const tell = (message) => parent.parent.postMessage({ test, ...message }, '*');
const read = (script) => {
  const [id, line, start] = script.dataset.code.split(':');
  // Code that waited for the visitor counts its lines from its own start.
  return { id, script, line: Number(line), start: start ? Number(start) : 1 };
};
/** The custom code that an error belongs to, and the line in it. */
function find(file, line) {
  if (window.elementFailed) {
    const id = window.elementFailed;
    const s = [...document.querySelectorAll('script[data-code]')].map(read).find((s) => s.id === id);
    const at = s && s.line + line - s.start;
    return { id, line: at > 0 && at < s.script.text.split('\n').length ? at : undefined };
  }
  const scripts = [...document.querySelectorAll('script[data-code]')].map(read);
  if (file && file !== location.href) return { id: scripts.find((s) => s.script.src === file)?.id, file };
  const current = document.currentScript?.dataset.code ? read(document.currentScript) : null;
  const inline = scripts.filter((s) => !s.script.src);
  const from =
    current ??
    inline.find((s) => s.script.dataset.code.split(':')[2] && line >= s.start && line < s.start + s.script.text.split('\n').length);
  return from ? { id: from.id, line: from.line + line - from.start } : {};
}
window.addEventListener(
  'error',
  (e) => {
    const { target } = e;
    if (target instanceof HTMLScriptElement)
      tell({ kind: 'error', id: target.dataset.code?.split(':')[0], file: target.src, text: 'The file could not be loaded: ' + target.src });
    else if (target === window) tell({ kind: 'error', text: e.message.replace(/^Uncaught /, ''), ...find(e.filename, e.lineno) });
  },
  true
);
window.addEventListener('unhandledrejection', (e) => tell({ kind: 'error', text: String(e.reason?.message ?? e.reason) }));
// The website itself is at another address, so Studio opens the page of a link.
document.addEventListener('click', (e) => {
  const link = e.target instanceof Element && e.target.closest('a[href]');
  if (!link || link.origin !== location.origin || link.getAttribute('href').startsWith('#')) return;
  e.preventDefault();
  tell({ kind: 'go', path: link.pathname });
});
tell({ kind: 'ready' });
