// A measured-volume worker reply with one occupied cell. For tests that
// exercise the viewer without downloading a full multi-tilt Level II scan.
export function volumePacket(fields) {
  const head = new TextEncoder().encode(JSON.stringify({
    version: 1, n: 161, nz: 37, half: 40, top: 18, count: 1, center: [0, 0], peak: 35,
    ...fields,
  }));
  const bytes = new Uint8Array(4 + head.length + 32);
  const view = new DataView(bytes.buffer);
  view.setUint32(0, head.length, true);
  bytes.set(head, 4);
  const record = 4 + head.length;
  view.setFloat32(record + 4, 35, true);
  view.setFloat32(record + 16, 60, true);
  view.setUint8(record + 30, 1);
  return bytes;
}
