export interface Picture {
  src: string;
  alt: string;
}
/**
 * The files of a website by their path, such as `index.html` and `about/index.html`. Serve them at the root of a host.
 * `images` has the pictures by the id that the website uses. Throws with a sentence for the person when the document is not valid.
 */
export function websiteFiles(
  document: unknown,
  images?: Record<string, Picture>
): Promise<{ files: Record<string, string | Uint8Array>; warnings: string[] }>;
