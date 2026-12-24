import { createApp } from 'astro/app/entrypoint';
import { numbered, plan } from '../compiler.mjs';
export { plan };
const app = createApp({ streaming: false });
/** One finished page. `locals` is what src/pages/[...path].astro reads. */
export async function render(locals) {
  const response = await app.render(new Request('http://website.invalid/'), { locals });
  if (response.status !== 200) throw Error('Astro could not build ' + locals.page.props.page.path + '.');
  const html = await response.text();
  return locals.tree.test ? numbered(html) : html;
}
