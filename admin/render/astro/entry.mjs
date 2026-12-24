import { createApp } from 'astro/app/entrypoint';
import { plan } from '../compiler.mjs';
export { plan };
const app = createApp({ streaming: false });
/** One finished page. `locals` is what src/pages/[...path].astro reads. */
export async function render(locals) {
  const response = await app.render(new Request('http://website.invalid/'), { locals });
  if (response.status !== 200) throw Error('Astro could not build ' + locals.page.props.page.path + '.');
  return response.text();
}
