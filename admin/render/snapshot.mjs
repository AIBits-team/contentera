// These values are set synchronously for one render, never across an await.
let data;
export function useSnapshot(value) {
  data = value;
}
export function picture(id) {
  return data.images[id];
}
export function articles() {
  return data.stories;
}
export function binding(o = {}) {
  return [
    o.source ?? 'articles',
    o.titleField ?? 'title',
    o.bodyField ?? 'summary',
    o.filterField ?? '',
    o.match ?? ''
  ];
}
export function records(o, offset, query, category) {
  const rows = data.tables[JSON.stringify(binding(o))],
    limit = o.limit ?? 6;
  const items = rows.filter(
    (r) =>
      (!query || r.title.toLowerCase().includes(query.toLowerCase())) &&
      (!category || !o.filterField || r.category === category)
  );
  return { items: items.slice(offset, offset + limit), more: items.length > offset + limit };
}
/** Where a form sends its answers: a path here, a full address from another server, or an email address. */
export function formPost(id) {
  const { site = '', address = '', email } = data.forms ?? {};
  return email ? 'mailto:' + email : address + '/_forms/' + site + '/' + id;
}
export const formLang = () => data.lang ?? 'en';
export function submitAnswers() {}
