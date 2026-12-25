import { describe, expect, it } from 'vitest';
import { asks, signature, whereRuns, withoutOutside } from './connections';
import { editableSite, parseSite, starter, summary } from './site';
import { codeFault, compareCode, marked, parseSnippets, readyService, type Snippet } from './snippets';

const chat: Snippet = { id: 'chat', name: 'Live chat', code: '<script>\nstart();\n</script>', place: 'end', needs: 'marketing' };

describe('custom code', () => {
  it('names the line that would break the page', () => {
    const cases: [string, string][] = [
      ['', 'Paste the code first.'],
      ['start();', 'Put the code between <script> and </script>.'],
      ['<script>\nstart();', 'The script tag on line 1 has no end. Add </script> after the code.'],
      ['<script></script>\nstart();', 'Line 2 is outside the tags, so visitors would read it as text. Put JavaScript between <script> and </script>.'],
      ['<div>\n<p>Hi</div>', 'The p tag on line 2 has no end. Add </p> after its content.'],
      ['<p>Hi</p></div>', 'The </div> on line 1 has no start.'],
      ['<!-- chat', 'The comment on line 1 has no end. Add --> after it.'],
      ['<p>Hi</p><script src="a.js>\n</script>', 'The script tag on line 1 is not complete. Check its quotes and the > at its end.'],
      ['<title>x</title>', 'Remove the title tag on line 1. Every page already has its own.'],
      ['<script><!-- <script> </script>', 'Remove the <!-- in the script on line 1.'],
      ['<script>' + 'x'.repeat(20_000) + '</script>', 'This code is too long. Use up to 20,000 characters, or link to a file.']
    ];
    for (const [code, says] of cases) expect(codeFault(code, 'end')).toBe(says);
    expect(codeFault('<div></div>', 'head')).toContain('does not work in the head');
    for (const fine of ['<script async src="https://chat.example/a.js"></script>', '<!-- a --><p title="a > b">1 < 2<br><img src=x></p>', '<script>if (a < b && "</div>") go();</script>', '<noscript><img src="x"/></noscript>'])
      expect(codeFault(fine, 'end')).toBe('');
  });
  it('is saved as version 19, only when it is used', () => {
    const site = parseSite(starter());
    const next = editableSite({ ...site, code: [chat], connections: { ga: 'G-ABC1234567' } });
    expect(next.version).toBe(19);
    expect(parseSite(JSON.parse(JSON.stringify(next)))).toEqual(next);
    expect(summary(site, next)).toContain('Update custom code');
    expect(editableSite({ ...next, code: [] }).version).toBe(16);
    expect(() => parseSite({ ...next, code: [{ ...chat, code: '</main>' }] })).toThrow('Live chat: ');
    expect(() => parseSite({ ...next, code: [chat, chat] })).toThrow('Invalid custom code.');
  });
  it('never spreads to other pages when its page is removed', () => {
    const [kept] = parseSnippets([{ ...chat, pages: ['gone'] }], new Set(['home']))!;
    expect(kept.pages).toEqual([]);
    const site = { ...parseSite(starter()), code: [kept] };
    expect(signature(site)).toEqual([]);
    expect(asks(site)).toEqual([]);
  });
  it('needs a new review when the code, its place, its pages or its moment change', () => {
    const site = parseSite(starter());
    const sign = (s: Snippet) => signature({ ...site, code: [s] })[0];
    const id = site.pages[0].id;
    const all = [chat, { ...chat, code: '<p>a</p>' }, { ...chat, place: 'head' as const }, { ...chat, needs: 'necessary' as const }, { ...chat, pages: [id] }];
    expect(new Set(all.map(sign)).size).toBe(all.length);
    expect(sign({ ...chat, name: 'Chat' })).toBe(sign(chat));
    expect(signature({ ...site, code: [{ ...chat, off: true }] })).toEqual([]);
    expect(asks({ ...site, code: [chat] })).toEqual(['marketing']);
    expect(asks({ ...site, code: [{ ...chat, needs: 'necessary' }] })).toEqual([]);
    expect(withoutOutside({ ...site, code: [chat] })).not.toHaveProperty('code');
    expect(whereRuns({ ...chat, pages: [id] }, site)).toBe(site.pages[0].name + ', end of the page, after marketing is accepted');
  });
  it('knows code that has a ready connection', () => {
    const gtm = "<script>(function(w){j.src='https://www.googletagmanager.com/gtm.js?id='+i})(window,'GTM-ABC1234');</script>";
    expect(readyService(gtm)).toEqual({ id: 'gtm', code: 'GTM-ABC1234' });
    expect(readyService(gtm, { gtm: 'GTM-OTHER99' })).toBeNull();
    expect(readyService(chat.code)).toBeNull();
  });
  it('marks scripts with their lines for the test page', () => {
    expect(marked({ ...chat, code: '<p>a</p>\n<script\n src="a.js"></script><script>b</script>' })).toBe(
      '<p>a</p>\n<script\n src="a.js" data-code="chat:3"></script><script data-code="chat:3">b</script>'
    );
  });
  it('compares two versions line by line', () => {
    expect(compareCode('a\nb\nc', 'a\nd\nc').map((l) => l.change + l.text)).toEqual(['a', 'removedb', 'addedd', 'c']);
  });
});
