import { describe, expect, it } from 'vitest';
import { own, ownRules } from './own';

describe('the owner\'s own values', () => {
  it('gives the same class for the same values', () => {
    const name = own('color:red', { '--gap': '4px', margin: undefined });
    expect(name).toMatch(/^e-[0-9a-z]+$/);
    expect(own({ color: 'red', '--gap': '4px' })).toBe(name);
    expect(own({ color: 'red', '--gap': '5px' })).not.toBe(name);
    expect(ownRules([name!, 'e-unknown'])).toBe('.' + name + '{color:red;--gap:4px}');
    expect(own({ color: undefined })).toBeUndefined();
    expect(own('')).toBeUndefined();
  });
  it('leaves out a value that could end its rule or load something else', () => {
    for (const bad of ['red}a{color:blue', "'open", '"', 'a/*', '</style>', '\\72', 'red;top:0', '@x'])
      expect(own({ color: bad }), bad).toBeUndefined();
    expect(ownRules([own({ '--display': "'Plus Jakarta Sans', sans-serif" })!])).toContain("'Plus Jakarta Sans'");
  });
});
