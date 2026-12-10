import { CFB, utils } from "xlsx";

const MAX_MEMBERS = 256;
const MAX_EXPANDED = 32 * 1024 * 1024;
const ZIP_ERROR = "Invalid or unsupported XLSX ZIP archive. Save it as a standard, unencrypted XLSX file.";

interface ZipEntry {
  name: string;
  directory: boolean;
  local: number;
  start: number;
  end: number;
  packed: number;
  unpacked: number;
  method: number;
  crc: number;
}

function requireZip(ok: unknown): asserts ok {
  if (!ok) throw new Error(ZIP_ERROR);
}

const crcTable = Uint32Array.from({ length: 256 }, (_, value) => {
  for (let i = 0; i < 8; i++) value = (value >>> 1) ^ (value & 1 ? 0xedb88320 : 0);
  return value;
});

function crc32(bytes: Uint8Array) {
  let crc = 0xffffffff;
  for (const byte of bytes) crc = (crc >>> 8) ^ crcTable[(crc ^ byte) & 0xff];
  return (crc ^ 0xffffffff) >>> 0;
}

async function expand(bytes: Uint8Array<ArrayBuffer>, expected: number) {
  let stream: DecompressionStream;
  try {
    stream = new DecompressionStream("deflate-raw");
  } catch {
    throw new Error("This WebView cannot safely read compressed XLSX files. Update the WebView or save as CSV.");
  }
  const writer = stream.writable.getWriter();
  const reader = stream.readable.getReader();
  const output = new Uint8Array(expected);
  async function write() {
    for (let i = 0; i < bytes.length; i += 4096) await writer.write(bytes.subarray(i, i + 4096));
    await writer.close();
  }
  async function read() {
    let offset = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (offset + value.byteLength > expected) throw new Error("XLSX ZIP member exceeded its declared expanded size.");
      output.set(value, offset);
      offset += value.byteLength;
    }
    requireZip(offset === expected);
  }
  try {
    await Promise.all([write(), read()]);
    return output;
  } catch (error) {
    await Promise.allSettled([reader.cancel(), writer.abort()]);
    if (error instanceof Error && error.message.startsWith("XLSX ZIP member")) throw error;
    throw new Error(ZIP_ERROR);
  }
}

export async function storedXlsx(buffer: ArrayBuffer): Promise<Uint8Array> {
  const bytes = new Uint8Array(buffer);
  const view = new DataView(buffer);
  const u16 = (i: number) => view.getUint16(i, true);
  const u32 = (i: number) => view.getUint32(i, true);
  let footer = bytes.length - 22;
  const earliest = Math.max(0, footer - 0xffff);
  while (footer >= earliest && (u32(footer) !== 0x06054b50 || footer + 22 + u16(footer + 20) !== bytes.length)) footer--;
  requireZip(footer >= earliest && u16(footer + 4) === 0 && u16(footer + 6) === 0);
  const count = u16(footer + 10);
  if (count > MAX_MEMBERS && count < 0xffff) throw new Error("XLSX may contain at most 256 ZIP members.");
  requireZip(count > 0 && count < 0xffff && u16(footer + 8) === count);
  const central = u32(footer + 16);
  requireZip(central > 0 && central + u32(footer + 12) === footer);

  function extras(start: number, end: number) {
    while (start < end) {
      requireZip(start + 4 <= end && u16(start) !== 0x0001 && u16(start) !== 0x9901);
      start += 4 + u16(start + 2);
    }
    requireZip(start === end);
  }

  const entries: ZipEntry[] = [];
  const names = new Set<string>();
  let total = 0;
  let cursor = central;
  for (let i = 0; i < count; i++) {
    requireZip(cursor + 46 <= footer && u32(cursor) === 0x02014b50 && u16(cursor + 34) === 0);
    const flags = u16(cursor + 8);
    const method = u16(cursor + 10);
    requireZip((flags & ~0x080e) === 0 && (method === 8 || (method === 0 && (flags & 6) === 0)));
    const crc = u32(cursor + 16);
    const packed = u32(cursor + 20);
    const unpacked = u32(cursor + 24);
    total += unpacked;
    if (total > MAX_EXPANDED && unpacked !== 0xffffffff) throw new Error("XLSX exceeds the 32 MiB expanded ZIP limit.");
    requireZip(unpacked !== 0xffffffff && packed !== 0xffffffff && (method !== 0 || packed === unpacked));
    const nameSize = u16(cursor + 28);
    const nameStart = cursor + 46;
    const extraStart = nameStart + nameSize;
    const extraEnd = extraStart + u16(cursor + 30);
    const next = extraEnd + u16(cursor + 32);
    requireZip(nameSize > 0 && nameSize <= 512 && next <= footer);
    extras(extraStart, extraEnd);
    const rawName = bytes.subarray(nameStart, extraStart);
    const name = String.fromCharCode(...rawName);
    const directory = name.endsWith("/");
    const key = name.toLowerCase().replace(/\/$/, "");
    requireZip(/^[\x21-\x7e]+$/.test(name) && !/[\\%:?#]/.test(name) &&
      !key.split("/").some((part) => !part || part === "." || part === "..") &&
      !key.startsWith("root entry/") && !names.has(key));
    names.add(key);
    requireZip(!directory || unpacked === 0);

    const local = u32(cursor + 42);
    requireZip(local + 30 <= central && u32(local) === 0x04034b50 &&
      u16(local + 4) === u16(cursor + 6) && u16(local + 6) === flags &&
      u16(local + 8) === method && u32(local + 10) === u32(cursor + 12) && u16(local + 26) === nameSize);
    const localExtra = local + 30 + nameSize;
    const start = localExtra + u16(local + 28);
    let end = start + packed;
    requireZip(end <= central && rawName.every((byte, j) => bytes[local + 30 + j] === byte));
    extras(localExtra, start);
    const descriptor = (flags & 8) !== 0;
    requireZip([[14, crc], [18, packed], [22, unpacked]].every(([offset, value]) =>
      u32(local + offset) === value || (descriptor && u32(local + offset) === 0)));
    if (descriptor) {
      const matches = (at: number) => at + 12 <= central &&
        u32(at) === crc && u32(at + 4) === packed && u32(at + 8) === unpacked;
      if (end + 16 <= central && u32(end) === 0x08074b50 && matches(end + 4)) end += 16;
      else { requireZip(matches(end)); end += 12; }
    }
    entries.push({ name, directory, local, start, end, packed, unpacked, method, crc });
    cursor = next;
  }
  requireZip(cursor === footer && names.has("[content_types].xml") &&
    !["meta-inf/manifest.xml", "objectdata.xml", "index/document.iwa", "index.zip", "index.xml", "index.xml.gz"]
      .some((name) => names.has(name)));
  entries.sort((a, b) => a.local - b.local);
  requireZip(entries[0].local === 0 && entries.every((entry, i) => i === 0 || entries[i - 1].end <= entry.local));
  const fileKeys = new Set(entries.filter((entry) => !entry.directory).map((entry) => entry.name.toLowerCase()));
  requireZip(entries.every(({ name }) => name.replace(/\/$/, "").split("/").slice(0, -1)
    .every((_, i, parts) => !fileKeys.has(parts.slice(0, i + 1).join("/").toLowerCase()))));

  // Pass only verified, stored members to SheetJS, never the original deflate streams.
  const archive = CFB.utils.cfb_new();
  let hyperlinkCells = 0;
  for (const entry of entries) {
    const payload = bytes.subarray(entry.start, entry.start + entry.packed);
    const content = entry.method === 0 ? payload : await expand(payload, entry.unpacked);
    requireZip(crc32(content) === entry.crc);
    if (entry.directory || /\.bin$/i.test(entry.name)) continue;
    const encoding = content[0] === 0xff && content[1] === 0xfe ? "utf-16le"
      : content[0] === 0xfe && content[1] === 0xff ? "utf-16be" : "utf-8";
    const text = new TextDecoder(encoding).decode(content);
    if (entry.name.toLowerCase() === "[content_types].xml") {
      requireZip(text.includes("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"));
    }
    // SheetJS creates hyperlink cells during read, before the worksheet range check.
    for (const [tag] of text.matchAll(/<(?:\w+:)?hyperlink [^<>]*>/g)) {
      let ref: string | undefined;
      for (const [raw, attr, quoted, single] of tag.matchAll(/\s([^"\s?>/]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^'">\s]+))/g)) {
        if (!/(^|:)ref(?:_|$)/i.test(attr)) continue;
        requireZip(!ref && /^\sref *= *["']/.test(raw) && (quoted || single));
        ref = quoted ?? single;
      }
      if (!ref) continue;
      requireZip(/^[A-Z]{1,3}[1-9]\d{0,6}(?::[A-Z]{1,3}[1-9]\d{0,6})?$/.test(ref));
      const { s, e } = utils.decode_range(ref);
      requireZip(s.r <= e.r && s.c <= e.c && e.r < 1_048_576 && e.c < 16_384);
      hyperlinkCells += (e.r - s.r + 1) * (e.c - s.c + 1);
      if (hyperlinkCells > 250_000) throw new Error("XLSX hyperlinks refer to more than 250,000 cells.");
    }
    CFB.utils.cfb_add(archive, entry.name, content, { unsafe: true });
  }
  return CFB.write(archive, { fileType: "zip", type: "array", compression: false });
}
