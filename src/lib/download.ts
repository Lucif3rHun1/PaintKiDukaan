export function downloadBlob(blob: Blob, filename: string, live: () => boolean): void {
  if (!live()) return;
  const anchor = document.createElement("a");
  const urls = URL;
  const url = urls.createObjectURL(blob);
  let started = false;
  try {
    anchor.href = url;
    anchor.download = filename;
    anchor.rel = "noopener";
    document.body.appendChild(anchor);
    if (!live()) return;
    anchor.click();
    started = true;
  } finally {
    anchor.remove();
    if (started) setTimeout(() => urls.revokeObjectURL(url), 30_000);
    else urls.revokeObjectURL(url);
  }
}
