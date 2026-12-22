/** The video and start time in any address that YouTube's share button gives. */
export function youtubeVideo(address: string | undefined): { id: string; start: number } | null {
  if (!address || !URL.canParse(address)) return null;
  const url = new URL(address);
  const host = url.hostname.replace(/^(?:www|m|music)\./, '');
  const [first, second] = url.pathname.split('/').filter(Boolean);
  const id =
    host === 'youtu.be'
      ? first
      : host === 'youtube.com' || host === 'youtube-nocookie.com'
        ? first === 'watch'
          ? url.searchParams.get('v')
          : ['embed', 'shorts', 'live'].includes(first)
            ? second
            : null
        : null;
  if (!id || !/^[\w-]{11}$/.test(id)) return null;
  const time = /^(?:(\d{1,2})h)?(?:(\d{1,4})m)?(?:(\d{1,6})s?)?$/.exec(
    url.searchParams.get('t') ?? url.searchParams.get('start') ?? ''
  );
  const [h, m, s] = (time?.slice(1) ?? []).map((n) => Number(n ?? 0));
  return { id, start: time ? h * 3600 + m * 60 + s : 0 };
}
/** A smaller file for a place that takes only one address, such as a video cover. */
export function cover(image: { src: string; srcset?: string }) {
  return image.srcset?.split(', ').find((s) => s.endsWith(' 960w'))?.split(' ')[0] ?? image.src;
}
