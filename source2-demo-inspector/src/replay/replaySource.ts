declare const FileReaderSync: new () => {
  readAsArrayBuffer(blob: Blob): ArrayBuffer;
};

const chunkSize = 1024 * 1024;

export function replaySource(file: File) {
  if (file.size > 0xffffffff) {
    throw new Error("Replay exceeds the 32-bit reader size limit.");
  }
  if (typeof FileReaderSync === "undefined") {
    return undefined;
  }
  const reader = new FileReaderSync();
  let start = 0;
  let chunk = new Uint8Array();
  return {
    read(offset: number, target: Uint8Array) {
      if (offset < start || offset >= start + chunk.length) {
        start = offset;
        chunk = new Uint8Array(
          reader.readAsArrayBuffer(file.slice(start, start + chunkSize)),
        );
      }
      const relative = offset - start;
      const bytes = chunk.subarray(relative, relative + target.length);
      target.set(bytes);
      return bytes.length;
    },
  };
}
