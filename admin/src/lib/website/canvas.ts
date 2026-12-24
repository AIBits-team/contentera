/** Shows the own styles of elements in Studio. Tailwind loads with the first element that needs it. */
import { canvas } from './element';

const sheets = new Map<string, CSSStyleSheet>();
/** Typing makes many versions. Only recent ones are kept. */
const most = 200;
canvas.show = (name, { tailwind, css }) => {
  if (typeof document === 'undefined' || !('adoptedStyleSheets' in document) || sheets.has(name)) return;
  const sheet = new CSSStyleSheet();
  sheets.set(name, sheet);
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  if (sheets.size > most) {
    const [first, old] = sheets.entries().next().value!;
    sheets.delete(first);
    document.adoptedStyleSheets = document.adoptedStyleSheets.filter((s) => s !== old);
  }
  import('./styling')
    .then(({ elementCss }) => elementCss([[name, { tailwind, css }]]))
    .then((made) => sheet.replaceSync(made.css))
    // The Code tab says what is wrong with the styles.
    .catch(() => {});
};
