/** A stored date in the form that a date and time field expects, in the local time zone. */
export function local(value?: string) {
  if (!value) return '';
  const d = new Date(value);
  return new Date(+d - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
}
