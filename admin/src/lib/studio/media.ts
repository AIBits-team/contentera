import type { CreateCollectionInput } from '#lib/api/types.ts';

export const library = 'studio_media';
export const definition: CreateCollectionInput = {
  name: library,
  display_name: 'Media library',
  show_in_menu: false, // people manage it in the studio's own Media window
  description: 'Reusable images for Writing Studio. Grant read and create access only to trusted contributors.',
  fields: [
    { name: 'filename', type: 'string' },
    { name: 'alt', type: 'text', nullable: true },
    { name: 'caption', type: 'text', nullable: true },
    { name: 'thumbnail', type: 'text' },
    { name: 'picture', type: 'text' }
  ]
};

/** Decode locally, strip file metadata and cap the encoded payload before sending it. */
export async function encode(file: File) {
  if (!['image/jpeg', 'image/png', 'image/webp'].includes(file.type) || file.size > 10 * 1024 * 1024)
    throw new Error('Choose a JPG, PNG or WebP image up to 10 MB.');
  const bitmap = await createImageBitmap(file);
  try {
    const canvas = document.createElement('canvas');
    const draw = (limit: number) => {
      const scale = Math.min(1, limit / Math.max(bitmap.width, bitmap.height));
      canvas.width = Math.max(1, Math.round(bitmap.width * scale));
      canvas.height = Math.max(1, Math.round(bitmap.height * scale));
      canvas.getContext('2d')!.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      return canvas.toDataURL('image/webp', 0.82);
    };
    const thumbnail = draw(240);
    for (const size of [1600, 1280, 960, 720, 480]) {
      const picture = draw(size);
      if (picture.length <= 350000) return { filename: file.name.slice(0, 255), picture, thumbnail };
    }
    throw new Error('Please choose a smaller image.');
  } finally {
    bitmap.close();
  }
}
