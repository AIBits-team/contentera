export type Place = { lat: number; lon: number };
const number = '(-?\\d{1,3}(?:\\.\\d+)?)';
/** Reads "35.01, 135.77", or the point in a shared Google Maps or OpenStreetMap address. */
export function parsePlace(text: string | undefined): Place | null {
  const s = (text ?? '').trim().slice(0, 2048);
  const found =
    new RegExp('^' + number + '\\s*,\\s*' + number + '$').exec(s) ??
    (/^https:\/\/(www\.)?(google\.[a-z.]{2,6}\/maps|maps\.google\.[a-z.]{2,6}|openstreetmap\.org)\b/i.test(s)
      ? // The place itself comes before the middle of the screen.
        (new RegExp('!3d' + number + '!4d' + number).exec(s) ??
        new RegExp('[?&]mlat=' + number + '&mlon=' + number).exec(s) ??
        new RegExp('@' + number + ',' + number).exec(s) ??
        new RegExp('#map=\\d+(?:\\.\\d+)?/' + number + '/' + number).exec(s))
      : null);
  if (!found) return null;
  const [lat, lon] = [Number(found[1]), Number(found[2])];
  return Math.abs(lat) <= 85 && Math.abs(lon) <= 180 ? { lat, lon } : null;
}
export const mapLink = ({ lat, lon }: Place) =>
  'https://www.openstreetmap.org/?mlat=' + lat + '&mlon=' + lon + '#map=16/' + lat + '/' + lon;
