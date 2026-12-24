/** Pages that a test opens without a server, with their CSS inside. */
export function whole({ files, sheets }) {
  return Object.fromEntries(
    Object.entries(files).map(([path, html]) => [
      path,
      html.replace(/<link rel="stylesheet" href="\/(site-[a-f0-9]{16}\.css)">/, (_, name) => '<style>' + sheets[name] + '</style>')
    ])
  );
}
