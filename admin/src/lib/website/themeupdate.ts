/** Compares two versions of a theme on the pages of a website, before anybody uses the newer one. */
import { withSwitch } from './lookswitch';
import type { Site, WebPage } from './site';
import { drawWith, type Drawn } from './themed.svelte';
import { drawnBy, type ThemePack } from './themes';

const links = { href: (id: string) => '#page-' + id, picture: (id: string) => ({ src: '/media/' + id, alt: '' }) };
/** Astro marks the elements of a component, and a mark can change without a change that people see. */
const plain = (text: string) => text.replace(/astro-cid-[\w-]+|astro-[a-z0-9]{8}\b/g, 'astro');
/** Without the states that come and go, such as :hover, so that their styles count too. */
const lasting = (selector: string) => selector.replace(/::?(?!is\b|where\b|not\b|has\b)[\w-]+(\([^()]*\))?/g, '');
/** The styles that reach something in this section. Whatever cannot be judged here counts as well. */
export function reaching(rules: CSSRuleList, root: HTMLElement): string {
  let found = '';
  for (const rule of rules) {
    if (rule instanceof CSSStyleRule) {
      let hit = true;
      try {
        const selector = lasting(rule.selectorText);
        hit = root.matches(selector) || !!root.querySelector(selector);
      } catch {
        // Keeps `hit`.
      }
      if (hit) found += rule.cssText;
    } else if (rule instanceof CSSGroupingRule) {
      const inner = reaching(rule.cssRules, root);
      if (inner) found += rule.cssText.slice(0, rule.cssText.indexOf('{')) + '{' + inner + '}';
    } else found += rule.cssText;
  }
  return found;
}
/** What visitors would see of a section: its HTML and the styles that reach it. */
class Side {
  private known = new Map<string, string>();
  private sheet = new CSSStyleSheet();
  constructor(
    private pack: ThemePack,
    private site: Pick<Site, 'package' | 'theme'>
  ) {
    this.sheet.replaceSync(pack.css);
  }
  async look(page: WebPage) {
    const jobs = drawnBy(this.pack.manifest, page, { ...links, site: this.site }).map((job) => ({ ...job, key: JSON.stringify([job.name, job.props]) }));
    const open = jobs.filter((j, i) => !this.known.has(j.key) && jobs.findIndex((k) => k.key === j.key) === i);
    const html = await drawWith(this.pack.manifest, open);
    open.forEach(({ key, label }, i) => this.known.set(key, this.print(html[i], label)));
    return jobs.map(({ i, key }) => i + ' ' + this.known.get(key)).join('\n');
  }
  private print(drawn: Drawn, label: string) {
    if (typeof drawn !== 'string') throw Error('The section ' + label + ': ' + drawn.error);
    const root = document.implementation.createHTMLDocument('').createElement('div');
    root.className = 'theme';
    // A place for the button of the dark version is no change that anybody sees.
    const html = withSwitch(drawn, false, false);
    root.innerHTML = html;
    return plain(html + reaching(this.sheet.cssRules, root));
  }
}
export type Change = 'same' | 'different' | { error: string };
/** Tells for one page after the other whether the next version changes it. */
export async function* changes(old: ThemePack, next: ThemePack, site: Pick<Site, 'package' | 'theme' | 'pages'>): AsyncGenerator<[string, Change]> {
  const [a, b] = [new Side(old, site), new Side(next, site)];
  for (const page of site.pages) {
    // The version of today may fail as well. Then the page is worth a look.
    const before = await a.look(page).catch(() => '');
    yield [page.id, await b.look(page).then((after) => (after === before ? 'same' : 'different'), (e) => ({ error: e instanceof Error ? e.message : String(e) }))];
  }
}
