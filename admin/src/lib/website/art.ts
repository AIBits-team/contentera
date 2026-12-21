function landscape(n: number) {
  const [sky, sun, far, near, water, wood, leaves] = [
    ['#ffd2ae', '#fff2bb', '#c09391', '#705975', '#97b9bf', '#2a3649', '#dd5140'],
    ['#e5d8bb', '#fff7d2', '#a8b596', '#638774', '#7baba4', '#20453d', '#83ae51'],
    ['#d9cced', '#fff4c2', '#ac99c2', '#626c94', '#8fa4cf', '#343058', '#d76d88'],
    ['#ffcfa0', '#ffd36a', '#df976e', '#935469', '#dca092', '#432d44', '#e86728']
  ][n];
  let seed = n + 137;
  const rand = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  let s =
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 460"><rect width="1200" height="460" fill="' +
    sky +
    '"/><circle cx="' +
    (730 - n * 90) +
    '" cy="173" r="96" fill="' +
    sun +
    '"/>';
  for (let j = 0; j < 3; j++) {
    let pts = '0,460 ';
    for (let x = 0; x < 1250; x += 20)
      pts += x + ',' + (185 + j * 48 + 52 * Math.sin(x / 110 + j * 3 + n) + rand() * 20) + ' ';
    s += '<polygon points="' + pts + '1200,460" fill="' + [far, near, wood][j] + '"/>';
  }
  s += '<path d="M0 315H1200V460H0Z" fill="' + water + '"/>';
  for (let i = 0; i < 160; i++)
    s +=
      '<rect x="' +
      rand() * 1200 +
      '" y="' +
      (315 + rand() * 150) +
      '" width="' +
      (6 + rand() * 122) +
      '" height="2" fill="' +
      sun +
      '" opacity=".42"/>';
  if (n !== 1) {
    s +=
      '<g transform="translate(' +
      (n === 2 ? 705 : 352) +
      ' 77)" fill="' +
      wood +
      '"><rect x="-2" y="-40" width="4" height="100"/>';
    for (let i = 0; i < 5; i++) {
      const w = 65 + i * 12;
      s +=
        '<g transform="translate(0 ' +
        i * 43 +
        ')"><rect x="-' +
        w * 0.52 +
        '" width="' +
        w * 1.04 +
        '" height="55"/><path d="M-' +
        w +
        ' 17 Q-40 19 0 -18 Q40 19 ' +
        w +
        ' 17 L0 30Z"/><rect x="-' +
        w * 0.38 +
        '" y="29" width="' +
        w * 0.76 +
        '" height="9" fill="' +
        sun +
        '"/><path d="M-12 27v14M12 27v14" stroke="' +
        wood +
        '" stroke-width="5"/></g>';
    }
    s += '</g>';
  }
  s +=
    '<path d="M790 321 Q920 253 1100 321M790 304Q920 236 1100 304" fill="none" stroke="' +
    wood +
    '" stroke-width="9"/>';
  for (let j = 0; j < 2; j++) {
    s +=
      '<g transform="translate(' +
      (j ? 1200 : 0) +
      ' 0) scale(' +
      (j ? -1 : 1) +
      ' 1)"><path fill="' +
      wood +
      '" d="M0 390Q110 262 292 460H0Z M0 0H55L110 120L308 12L121 151L40 400H0Z"/>';
    for (let i = 0; i < 350; i++) {
      let x = rand() * 355,
        y = rand() * 143 - x * 0.13;
      if (i > 226) {
        x = rand() * 230;
        y = 320 + rand() * 160 + x * 0.28;
      }
      s +=
        '<circle cx="' +
        x +
        '" cy="' +
        y +
        '" r="' +
        (2 + rand() * 20) +
        '" fill="' +
        [wood, leaves, leaves, near][Math.floor(rand() * 4)] +
        '" opacity=".91"/>';
    }
    s += '</g>';
  }
  // Sub-pixel precision is sufficient for the 1200 × 460 illustration.
  const compact = s.replace(/-?\d+\.\d{3,}/g, (value) => Number(value).toFixed(2));
  return 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(compact + '</svg>');
}
export const art = [0, 1, 2, 3].map(landscape);
