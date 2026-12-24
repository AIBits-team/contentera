import { ask, forget, load, loadAll, save, saved } from '../src/lib/website/consent';
// The IDs of the services stand on the script tag. Without a banner the owner's own one asks.
const services = JSON.parse(document.currentScript.dataset.services);
const node = document.querySelector('[data-cookies-banner]');
if (!node) loadAll(services);
else {
  const asked = [...node.querySelectorAll('input[name]')].map((b) => b.name);
  let value = saved(asked);
  if (value) load(services, value);
  ask(document.body, {
    value,
    decide(choice) {
      const less = value && asked.some((p) => value[p] && !choice[p]);
      value = choice;
      save(choice);
      load(services, choice);
      if (!less) return;
      // Code that already runs cannot be stopped, so the page starts again without it.
      forget(choice);
      location.reload();
    }
  });
}
