import { render } from 'svelte/server';
import Page from '../src/lib/website/Page.svelte';
import { parseSite, starter, unreachable } from '../src/lib/website/site';
import { feeds, forms, groups, webfonts } from '../src/lib/website/catalog';
import { modern } from '../src/lib/website/look';
import { upgrade } from '../src/lib/website/upgrade';
import { diagnose } from '../src/lib/website/checks';
import { binding, useSnapshot } from './snapshot.mjs';
export { starter, parseSite, upgrade, webfonts };
export { zipSync } from 'fflate';
const registry = new Map(
  Object.entries(groups).flatMap(([group, kinds]) =>
    kinds.map((kind) => [
      kind,
      {
        group,
        interactive: feeds.includes(kind) || ['Modal', 'Tabs', 'Carousel', 'Countdown'].includes(kind),
        dynamic: forms.includes(kind)
      }
    ])
  )
);
export function plan(input) {
  const site = parseSite(input);
  const paths = Object.fromEntries(site.pages.map((p) => [p.id, p.path]));
  const images = new Set();
  let articles = false;
  const pages = site.pages.map((page, index) => {
    const bindings = [];
    const media = new Set();
    let stories = false;
    let interactive = false;
    const nodes = page.blocks.map((block, i) => {
      const spec = registry.get(block.kind);
      if (!spec || spec.dynamic) throw Error(block.kind + ' needs dynamic hosting.');
      if (feeds.includes(block.kind)) bindings.push(binding(block.settings));
      interactive ||= spec.interactive;
      stories ||= block.kind === 'Articles';
      for (const id of [block.image, ...(block.settings?.entries ?? []).map((e) => e.image)])
        if (id) {
          images.add(id);
          media.add(id);
        }
      return { key: block.nodeId ?? page.id + ':' + i, kind: block.kind, group: spec.group };
    });
    for (const { band } of page.grids)
      if (band?.image) {
        images.add(band.image);
        media.add(band.image);
      }
    articles ||= stories;
    return { props: { page, index, theme: site.theme }, interactive, nodes, media, stories, bindings };
  });
  return {
    pages,
    paths,
    images: [...images],
    articles,
    warnings: [
      ...unreachable(site).map((p) => 'Unreachable: ' + p.name),
      ...diagnose(site).map((f) => f.detail)
    ]
  };
}
// Font rules for the families a page really uses, in the theme or in a formatted text field.
function typefaces({ page, theme }, faces) {
  const names = new Set([theme?.font, theme?.body]);
  for (const b of page.blocks) for (const face of Object.values(b.typography ?? {})) names.add(face?.font);
  return [...names].map((name) => (name && faces[name]) || '').join('');
}
export function compile(tree, data, runtime, faces = {}) {
  const { paths } = tree;
  const files = Object.create(null);
  let bytes = 0;
  useSnapshot(data);
  try {
    for (const { props, interactive, media, stories, bindings } of tree.pages) {
      const { head, body } = render(Page, { props: { ...props, href: (id) => paths[id] } });
      const title = props.page.name.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
      const intro = props.page.blocks.find((b) => ['Hero', 'Text', 'Heading'].includes(b.kind));
      const description = (intro?.text || intro?.heading || props.page.name)
        .trim()
        .slice(0, 160)
        .replaceAll('&', '&amp;')
        .replaceAll('<', '&lt;')
        .replaceAll('"', '&quot;');
      const state = interactive
        ? JSON.stringify({
            props,
            paths,
            data: {
              images: Object.fromEntries([...media].map((id) => [id, data.images[id]])),
              tables: Object.fromEntries(
                bindings.map((b) => {
                  const k = JSON.stringify(b);
                  return [k, data.tables[k]];
                })
              ),
              stories: stories ? data.stories : []
            }
          }).replaceAll('<', '\\u003c')
        : '';
      const html =
        '<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>' +
        title +
        '</title><meta name="description" content="' +
        description +
        '"><style>body{margin:0;font:16px system-ui}*{box-sizing:border-box}' +
        (modern(props.theme)
          ? 'html{background:' +
            props.theme.paper +
            ';scroll-behavior:smooth}@media(prefers-reduced-motion:reduce){html{scroll-behavior:auto}}'
          : '') +
        typefaces(props, faces) +
        '</style>' +
        head +
        '</head><body>' +
        // The redesigned page marks its own header, main and footer areas.
        (modern(props.theme)
          ? '<div id="site">' + body + '</div>'
          : '<main id="site">' + body + '</main>') +
        (interactive
          ? '<script type="application/json" id="contentera-data">' +
            state +
            '</script><script type="module" src="/' +
            runtime +
            '"></script>'
          : '') +
        '</body></html>';
      bytes += Buffer.byteLength(html);
      if (bytes > 24000000) throw Error('Release exceeds 24 MB.');
      files[props.page.path] = html;
    }
    return files;
  } finally {
    useSnapshot(null);
  }
}
