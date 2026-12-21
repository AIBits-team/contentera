// Prepare a webhook body for a trusted sender. The guest has no network access.
export function invoke(kind, input) {
  if (kind !== 'endpoint') throw new Error('Expected endpoint');
  const { id, title } = JSON.parse(input);
  return JSON.stringify({ event: 'article.published', data: { id, title } });
}
