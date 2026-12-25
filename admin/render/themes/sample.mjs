/** A small theme for the tests: logic, a shared part, styles, a script and a component that runs in the browser. */
export const theme = {
  'sections/Header.astro': `---
interface Props { title: string; links: { label: string; to: string }[] }
const { title, links } = Astro.props;
---
<header class="head"><strong>{title}</strong><nav aria-label="Main">{links.map((l) => <a href={l.to}>{l.label}</a>)}</nav></header>
<style>.head { display: flex; border-bottom: 3px double #8a3b12 }</style>`,
  'sections/List.astro': `---
import Row from '../parts/Row.astro';
import { byName } from '../parts/sort';
const { heading, items } = Astro.props;
const groups = Object.entries(Object.groupBy([...items].sort(byName), (i) => i.kind));
---
<section class="list"><h2>{heading}</h2>{groups.map(([kind, rows]) => <h3>{kind}: {rows.length}</h3><ul>{rows.map((r, n) => <Row {...r} n={n + 1} />)}</ul>)}<button type="button" data-less>Show less</button></section>
<script>
  for (const b of document.querySelectorAll('[data-less]'))
    b.addEventListener('click', () => b.closest('section')!.toggleAttribute('data-short'));
</script>`,
  'parts/Row.astro': `---
const { label, detail, n } = Astro.props;
---
<li class:list={['row', n % 2 && 'odd']}><b>{String(n).padStart(2, '0')}</b> {label} <small>{detail}</small></li>
<style>.row { padding: 20px 0 } .odd { background: #fdf6ee }</style>`,
  'parts/sort.ts': `export const byName = (a: { label: string }, b: { label: string }): number => (a.label < b.label ? -1 : 1);`,
  'sections/Like.astro': `---
import Count from '../parts/Count.svelte';
---
<div><Count client:visible start={Astro.props.start} /></div>`,
  'parts/Count.svelte': `<script>
  let { start = 0 } = $props();
  let n = $state(start);
</script>
<button type="button" class="like" onclick={() => n++}>Liked {n} times</button>
<style>.like { color: #8a3b12 }</style>`
};
/** A page with all of them. */
export const page = (n, rows = 6) => [
  { name: 'Header', props: { title: 'Kyoto <Walks> ' + n, links: [{ label: 'Guides', to: '/guides' }] } },
  {
    name: 'List',
    props: {
      heading: 'Page ' + n,
      items: Array.from({ length: rows }, (_, i) => ({ label: 'Walk ' + (rows - i), detail: '<b>quiet</b>', kind: i % 2 ? 'Day' : 'Evening' }))
    }
  },
  { name: 'Like', props: { start: 3 } }
];
