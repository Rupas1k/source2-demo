const safeInteger = BigInt(Number.MAX_SAFE_INTEGER);
const wireNames = ["varint", "i64", "len", "", "", "i32"];

export function byteReadout(bytes: Uint8Array, offset: number) {
  if (offset < 0 || offset >= bytes.length) return "";
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const parts = [`u8 ${bytes[offset]}`];
  if (offset + 2 <= bytes.length) {
    parts.push(`u16 ${view.getUint16(offset, true)}`);
  }
  if (offset + 4 <= bytes.length) {
    parts.push(`u32 ${view.getUint32(offset, true)}`);
    const float = formatFloat(view.getFloat32(offset, true));
    if (float) parts.push(`f32 ${float}`);
  }
  const varint = readVarint(bytes, offset);
  if (varint !== undefined) {
    parts.push(`varint ${formatVarint(varint)}`);
    const tag = tagText(varint);
    if (tag) parts.push(tag);
  }
  return parts.join(" · ");
}

export function parseOffset(text: string, length: number) {
  const trimmed = text.trim();
  if (!trimmed) return;
  const hex =
    /^0x[0-9a-f]+$/i.test(trimmed) ||
    (/^[0-9a-f]+$/i.test(trimmed) && /[a-f]/i.test(trimmed));
  const value = hex
    ? Number.parseInt(trimmed.replace(/^0x/i, ""), 16)
    : Number.parseInt(trimmed, 10);
  if (!Number.isInteger(value) || value < 0 || value >= length) return;
  return value;
}

export function hexOffset(offset: number) {
  return offset.toString(16).padStart(8, "0");
}

function formatFloat(value: number) {
  if (!Number.isFinite(value)) return;
  const abs = Math.abs(value);
  if (abs !== 0 && (abs < 1e-6 || abs >= 1e8)) return value.toExponential(3);
  return String(Number(value.toPrecision(6)));
}

function readVarint(bytes: Uint8Array, offset: number) {
  let value = 0n;
  let shift = 0n;
  for (let index = 0; index < 10 && offset + index < bytes.length; index++) {
    const byte = bytes[offset + index];
    value |= BigInt(byte & 0x7f) << shift;
    if ((byte & 0x80) === 0) return value;
    shift += 7n;
  }
}

function formatVarint(value: bigint) {
  return value <= safeInteger ? Number(value).toString() : value.toString();
}

function tagText(tag: bigint) {
  if (tag <= 0n || tag > 0xffffffffn) return;
  const value = Number(tag);
  const wire = wireNames[value & 7];
  const field = value >>> 3;
  if (!wire || field < 1) return;
  return `tag ${field} ${wire}`;
}
