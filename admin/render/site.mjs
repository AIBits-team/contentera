import { start } from '../src/lib/website/behaviors';
// A page with a flash banner loads this right after the banner, before the page is complete.
start(document);
// The Studio runtime expects the page exactly as it was rendered.
document.currentScript?.remove();
document.addEventListener('DOMContentLoaded', () => start(document));
