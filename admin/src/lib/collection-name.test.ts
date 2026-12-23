import { describe, expect, it } from 'vitest';
import { displayName, displayNameOf, generatedName, inMenu } from './collection-name.ts';

describe('collection names', () => {
  it('generates a name from the system name', () => {
    expect(generatedName('customer_orders')).toBe('Customer orders');
    expect(generatedName('articles')).toBe('Articles');
  });

  it('prefers the display name, also when only the system name is known', () => {
    const faq = { name: 'faq', display_name: 'FAQ' };
    expect(displayName(faq)).toBe('FAQ');
    expect(displayName({ name: 'faq', display_name: ' ' })).toBe('Faq');
    expect(displayNameOf('faq', [faq])).toBe('FAQ');
    expect(displayNameOf('team_members', undefined)).toBe('Team members');
  });

  it('lists a collection unless it was hidden', () => {
    expect(inMenu({})).toBe(true);
    expect(inMenu({ show_in_menu: false })).toBe(false);
  });
});
