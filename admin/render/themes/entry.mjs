/** The server entry of every compiled theme. closed.mjs calls `render` inside the closed engine. */
import { createApp } from 'astro/app/entrypoint';
const app = createApp({ streaming: false });
/** The HTML of one page. `mark` stands between its sections. */
export async function render(sections, mark) {
  const response = await app.render(new Request('http://website.invalid/'), { locals: { sections, mark } });
  if (response.status !== 200) throw Error('A component failed.');
  return response.text();
}
