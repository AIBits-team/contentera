import { begin, early } from '../src/lib/website/animate';
import { banners, calm, start } from '../src/lib/website/behaviors';
const { dataset } = document.documentElement;
// A page can load this at a flash banner, a condition or the first animation, before the page is complete.
banners(document);
early(document);
// Animated elements further down wait unseen instead of flashing first.
if (!calm()) dataset.starting = '';
// The Studio runtime expects the page exactly as it was rendered.
document.currentScript?.remove();
document.addEventListener(
  'DOMContentLoaded',
  () => {
    try {
      start(document);
      begin(document);
    } finally {
      delete dataset.starting;
    }
  },
  { once: true }
);
