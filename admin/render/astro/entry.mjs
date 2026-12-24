import { createApp } from 'astro/app/entrypoint';
import { dress, foundation, limit, numbered, own } from '../compiler.mjs';
export { limit, own };
const app = createApp({ streaming: false });
/** One finished page and its CSS file. `locals` is what src/pages/[...path].astro reads. */
export async function render(locals) {
  const response = await app.render(new Request('http://website.invalid/'), { locals });
  if (response.status !== 200) throw Error('Astro could not build ' + locals.page.props.page.path + '.');
  const { props, interactive } = locals.page;
  // Astro writes a style for its widgets into the page. It belongs in the file too.
  let start = foundation(props, locals.faces);
  const written = (await response.text()).replace(/<style>(astro-island,[^<]*)<\/style>/g, (_, css) => {
    start += css;
    return '';
  });
  const { html, name, css } = dress(written, start, interactive, locals.tree.styles?.[props.page.of ?? props.page.id]);
  return { html: locals.tree.test ? numbered(html) : html, name, css };
}
