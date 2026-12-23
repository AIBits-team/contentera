export const devices = ['Desktop', 'Tablet', 'Phone'] as const;
export type Device = (typeof devices)[number];
/** Screens to look at in Studio. Those with a width of their own show, and change, another device's settings. */
export const previews: { name: string; device: Device; width?: number; sideways?: boolean; hint?: string }[] = [
  { name: 'Wide', device: 'Desktop', width: 1920, hint: 'A large screen. It uses the Desktop settings.' },
  ...devices.map((device) => ({ name: device, device })),
  {
    name: 'Sideways',
    device: 'Tablet',
    width: 844,
    sideways: true,
    hint: 'A phone on its side. It uses the Tablet settings.'
  }
];
export type Appearance = {
  width?: number;
  padding?: number[];
  size?: number;
  space?: number;
  align?: 'left' | 'center' | 'right';
  ink?: string;
};
export type Responsive = Partial<Record<Device, Appearance>>;

export function parseResponsive(value: unknown): Responsive | undefined {
  if (value === undefined) return;
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw Error('Invalid device styles.');
  const result: Responsive = {};
  for (const device of devices) {
    const entry = (value as Responsive)[device];
    if (entry === undefined) continue;
    if (!entry || typeof entry !== 'object' || Array.isArray(entry)) throw Error('Invalid widget styles.');
    const { size, space, ink, align } = entry;
    const style: Appearance = {};
    if (entry.width !== undefined) {
      if (!Number.isInteger(entry.width) || entry.width < 10 || entry.width > 100)
        throw Error('Choose 10–100% width.');
      style.width = entry.width;
    }
    if (entry.padding !== undefined) {
      if (
        !Array.isArray(entry.padding) ||
        entry.padding.length !== 4 ||
        !entry.padding.every((v) => Number.isInteger(v) && v >= 0 && v <= 160)
      )
        throw Error('Choose four padding values from 0–160.');
      style.padding = [...entry.padding];
    }
    if (size !== undefined) {
      if (!Number.isInteger(size) || size < 10 || size > 112) throw Error('Use 10–112 px for text.');
      style.size = size;
    }
    if (space !== undefined) {
      if (!Number.isInteger(space) || space < 0 || space > 160) throw Error('Use 0–160 px for spacing.');
      style.space = space;
    }
    if (ink !== undefined) {
      if (typeof ink !== 'string' || !/^#[0-9a-f]{6}$/i.test(ink)) throw Error('Invalid text color.');
      style.ink = ink;
    }
    if (align !== undefined) {
      if (!['left', 'center', 'right'].includes(align)) throw Error('Invalid text alignment.');
      style.align = align;
    }
    if (Object.keys(style).length) result[device] = style;
  }
  return Object.keys(result).length ? result : undefined;
}
