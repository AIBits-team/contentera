// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { drawing, drawingSources, sample } from './drawing';
import { generated, parseBlock, parseSite, section, starter } from './site';

const svg = (inside: string, attributes = '') => `<svg viewBox="0 0 10 10"${attributes}>${inside}</svg>`;
const parsed = (source: string) => new DOMParser().parseFromString(drawing(source), 'image/svg+xml');

describe('animated drawings', () => {
  it('become complete SVG images', () => {
    for (const source of [
      sample,
      svg('<style>.a > .b{fill:url(#g)}</style><linearGradient id="g"><stop offset="0"/></linearGradient>'),
      svg("<text x='1'>Q&amp;A &#8594; \u2713</text>", ' xmlns="http://www.w3.org/2000/svg"'),
      '<?xml version="1.0"?>\n<!-- Made by hand -->\n' + svg('<g><path d="M0 0h1"/></g>') + '\n'
    ]) {
      const page = parsed(source);
      expect(page.querySelector('parsererror'), source).toBeNull();
      expect(page.documentElement.namespaceURI).toBe('http://www.w3.org/2000/svg');
      expect(page.documentElement.lastElementChild?.textContent).toContain('prefers-reduced-motion');
    }
    expect(drawingSources(sample).moving).toMatch(/^data:image\/svg\+xml,%3Csvg[^"'<>#\s]*/);
  });
  it('come with a still image that follows the rules for less motion', () => {
    const source = svg(
      '<style>.a{opacity:0;animation:b 1s}@media (prefers-reduced-motion: reduce){.a{opacity:1}}@media (prefers-reduced-motion:no-preference){.a{fill:red}}</style><g class="a"/>'
    );
    const still = decodeURIComponent(drawingSources(source).still);
    expect(still).toContain('@media (min-width:0){.a{opacity:1}}@media (max-width:0){.a{fill:red}}');
    expect(still).toContain('@media(min-width:0){*{animation:none!important');
    expect(still).not.toContain('prefers-reduced-motion');
  });
  it.each([
    ['a script', svg('<script>bad()</script>')],
    ['an event', svg('<g onload="bad()"/>')],
    ['a link', svg('<a href="https://example.com"><text>x</text></a>')],
    ['a link setting', svg('<path xlink:href="#x"/>')],
    ['embedded HTML', svg('<foreignObject><p>x</p></foreignObject>')],
    ['a picture', svg('<image href="data:image/png,x"/>')],
    ['a remote style', svg('<style>@import "https://example.com/a.css";</style>')],
    ['a remote fill', svg('<path fill="url(https://example.com/a.svg#x)"/>')],
    ['a remote image set', svg('<style>g{mask:image-set("https://example.com/a" 1x)}</style>')],
    ['an escaped address', svg('<style>g{fill:u\\72l(https://example.com)}</style>')],
    ['an encoded address', svg('<path fill="&#117;rl(https://example.com)"/>')],
    ['an encoded style', svg('<style>&#64;import "https://example.com"</style>')],
    ['a document type', '<!DOCTYPE svg [<!ENTITY a "b">]>' + svg('<g/>')],
    ['an unknown entity', svg('<text>&nbsp;</text>')],
    ['a loose ampersand', svg('<text>Q & A</text>')],
    ['a repeated setting', svg('<g id="a" id="b"/>')],
    ['a tag left open', svg('<g>')],
    ['tags in the wrong order', svg('<g><text></g></text>')],
    ['text after the drawing', svg('<g/>') + 'x'],
    ['two drawings', svg('<g/>') + svg('<g/>')],
    ['a missing gradient', svg('<path fill="url(#gone)"/>')],
    ['no viewBox', '<svg><g/></svg>'],
    ['an empty viewBox', '<svg viewBox="0 0 0 10"><g/></svg>'],
    ['nothing', ''],
    ['other text', 'hello']
  ])('refuse %s', (_, source) => {
    expect(() => drawing(source)).toThrow();
    expect(() => parseBlock({ ...section('Animated drawing'), text: source })).toThrow();
  });
  it('raise the document version only for websites that use them', () => {
    const site = parseSite(starter());
    expect(site.version).toBeLessThan(15);
    site.pages[0].blocks[0] = section('Animated drawing', 'Sunrise');
    const saved = parseSite(site);
    expect(saved.version).toBe(15);
    expect(parseSite(saved)).toEqual(saved);
    const shared = parseSite({
      ...starter(),
      widgets: [{ name: 'Sun', block: section('Animated drawing') }]
    });
    expect(shared.version).toBe(15);
  });
  it('are never written by a model', () => {
    expect(() => generated({ kind: 'Animated drawing', heading: 'x', text: sample })).toThrow();
  });
});
