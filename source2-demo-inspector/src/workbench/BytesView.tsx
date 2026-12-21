import { useRef, useState, type ReactNode } from "react";
import { CheckIcon, CopyIcon } from "../shared/components/Icons";
import { VirtualRows } from "./VirtualRows";

const rowBytes = 16;
const copyLimit = 512 * 1024;

function hex(byte: number) {
  return byte.toString(16).padStart(2, "0");
}

function ascii(byte: number) {
  return byte >= 32 && byte < 127 ? String.fromCharCode(byte) : ".";
}

function hexOffset(offset: number) {
  return offset.toString(16).padStart(8, "0");
}

function hexText(row: Uint8Array) {
  const pairs = Array.from(row, hex);
  const left = pairs.slice(0, 8).join(" ");
  const right = pairs.slice(8).join(" ");
  return right ? `${left.padEnd(23, " ")}  ${right}` : left;
}

function hexDump(bytes: Uint8Array) {
  const lines: string[] = [];
  for (let offset = 0; offset < bytes.length; offset += rowBytes) {
    const row = bytes.subarray(
      offset,
      Math.min(offset + rowBytes, bytes.length),
    );
    lines.push(
      `${hexOffset(offset)}  ${hexText(row).padEnd(48, " ")}  ${Array.from(row, ascii).join("")}`,
    );
  }
  return lines.join("\n");
}

export function BytesView({
  bytes,
  empty = "No bytes.",
  children,
}: {
  bytes: Uint8Array | null;
  empty?: string;
  children?: ReactNode;
}) {
  const viewport = useRef<HTMLDivElement>(null);
  const [copyState, setCopyState] = useState<{
    bytes: Uint8Array;
    status: string;
  }>();
  const length = bytes?.length ?? 0;
  const copyStatus = copyState?.bytes === bytes ? copyState.status : undefined;
  const copied = copyStatus?.startsWith("Copied") ?? false;

  async function copy() {
    if (!bytes?.length) return;
    const limited = bytes.length > copyLimit;
    const source = limited ? bytes.subarray(0, copyLimit) : bytes;
    try {
      await navigator.clipboard.writeText(hexDump(source));
      setCopyState({
        bytes,
        status: limited ? "Copied the first 512 KiB" : "Copied",
      });
    } catch {
      setCopyState({ bytes, status: "Could not copy" });
    }
  }

  return (
    <div className="bytes-view">
      <div className="field-tools bytes-toolbar">
        <span className="bytes-summary">
          {length
            ? `${length.toLocaleString()} ${length === 1 ? "byte" : "bytes"}`
            : empty}
        </span>
        {children}
        <button
          type="button"
          className="filter-toggle"
          disabled={!length}
          title={
            length > copyLimit
              ? "Copy the first 512 KiB as a hex dump"
              : "Copy hex dump"
          }
          onClick={() => void copy()}
        >
          {copied ? <CheckIcon size={13} /> : <CopyIcon size={13} />}
          {copyStatus ?? "Copy"}
        </button>
        <span className="sr-only" role="status">
          {copyStatus ?? ""}
        </span>
      </div>
      <div className="sheet-scroll bytes-scroll" ref={viewport}>
        {length > 0 && bytes && (
          <VirtualRows
            viewport={viewport}
            count={Math.ceil(length / rowBytes)}
            renderRow={(index) => {
              const start = index * rowBytes;
              const row = bytes.subarray(
                start,
                Math.min(start + rowBytes, length),
              );
              return (
                <div className="bytes-line">
                  <span className="bytes-offset">{hexOffset(start)}</span>
                  <span className="bytes-hex">
                    {hexText(row).padEnd(48, " ")}
                  </span>
                  <span className="bytes-ascii">
                    {Array.from(row, ascii).join("")}
                  </span>
                </div>
              );
            }}
          />
        )}
      </div>
    </div>
  );
}
