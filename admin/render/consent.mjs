import { ask, forget, load, loadAll, save, saved, sendEvents } from '../src/lib/website/consent';
import { openBoxes, runElements, watchBoxes, watchEvents } from '../src/lib/website/acting';
import { runCode, watchLoading } from '../src/lib/website/run';
watchLoading();
// The IDs of the services stand on the script tag. Without a banner the owner's own one asks.
const services = JSON.parse(document.currentScript.dataset.services ?? '{}');
const node = document.querySelector('[data-cookies-banner]');
// On the test page of Studio the choice lasts until the person starts again, and Studio hears of it.
const { test } = document.documentElement.dataset;
const memory = test ? [() => sessionStorage, 'cookie-choice-' + test] : [];
const tell = (message) => test && parent.postMessage({ test, ...message }, '*');
const sent = (name, to) => tell({ kind: 'sent', name, to });
let asking;
function start(choice) {
  load(services, choice);
  runCode((need) => choice[need]);
  openBoxes(choice);
  sendEvents(undefined, sent);
  tell({ kind: 'choice', choice });
}
// Widgets that run in the browser start first, so that they find the page as it was rendered.
document.addEventListener(
  'DOMContentLoaded',
  () => {
    runElements(tell);
    watchEvents((name) => sendEvents(name, sent));
  },
  { once: true }
);
watchBoxes((purpose) => asking?.accept?.(purpose), tell);
if (!node) loadAll(services);
else {
  const asked = [...node.querySelectorAll('input[name]')].map((b) => b.name);
  let value = saved(asked, ...memory);
  if (value) start(value);
  asking = ask(document.body, {
    value,
    decide(choice) {
      const less = value && asked.some((p) => value[p] && !choice[p]);
      value = choice;
      save(choice, ...memory);
      start(choice);
      if (!less) return;
      // Code that already runs cannot be stopped, so the page starts again without it.
      forget(choice);
      location.reload();
    }
  });
}
