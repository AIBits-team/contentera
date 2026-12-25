// What the package in `admin/checks` offers: the checks that Studio runs on a website, for programs
// outside the admin. Studio imports the modules themselves, so both always follow the same rules.
export * from './site';
export { diagnose, type Finding } from './checks';
export { defaults, manual, theme, type Theme } from './catalog';
export { move, place, remove, rows, shiftRow, type Cell, type Grid } from './grid';
export { insertSection, pageTemplates, sections, templatePage, type PageTemplate, type Section } from './templates';
