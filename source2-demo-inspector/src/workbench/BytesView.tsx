import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { CheckIcon, CopyIcon } from "../shared/components/Icons";
import { byteReadout, hexOffset, parseOffset } from "./byteReadout";
import { VirtualRows } from "./VirtualRows";
import type { VirtualizerHandle } from "virtua";

const rowBytes = 16;
const copyLimit = 512 * 1024;

export interface ByteSpan {
  offset: number;
  length: number;
}

function hex(byte: number) {
  return byte.toString(16).padStart(2, "0");
}

function ascii(byte: number) {
  return byte >= 32 && byte < 127 ? String.fromCharCode(byte) : ".";
}

function hexDump(bytes: Uint8Array) {
  const lines: string[] = [];
  for (let offset = 0; offset < bytes.length; offset += rowBytes) {
    const row = bytes.subarray(
      offset,
      Math.min(offset + rowBytes, bytes.length),
    );
    const pairs = Array.from(row, hex);
    if (pairs.length > 8) pairs.splice(8, 0, "");
    lines.push(
      `${offset.toString(16).padStart(8, "0")}  ${pairs.join(" ").padEnd(48, " ")} ${Array.from(row, ascii).join("")}`,
    );
  }
  return lines.join("\n");
}

export function BytesView({
  bytes,
  empty = "No bytes.",
  children,
  mark = null,
  compare = null,
  caption,
  note,
  fieldAt,
  resetKey = "",
}: {
  bytes: Uint8Array | null;
  empty?: string;
  children?: ReactNode;
  mark?: ByteSpan | null;
  compare?: Uint8Array | null;
  caption?: string;
  note?: string;
  fieldAt?: (offset: number) => string | undefined;
  resetKey?: string;
}) {
  const root = useRef<HTMLDivElement>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const list = useRef<VirtualizerHandle>(null);
  const drag = useRef(false);
  const [pick, setPick] = useState<{
    key: string;
    anchor: number;
    head: number;
  }>();
  const [copyState, setCopyState] = useState<{
    bytes: Uint8Array;
    status: string;
  }>();
  const length = bytes?.length ?? 0;
  const selection = pick?.key === resetKey ? pick : undefined;
  const anchor = selection?.anchor;
  const head = selection?.head;
  const rangeStart =
    anchor !== undefined && head !== undefined
      ? Math.min(anchor, head)
      : undefined;
  const rangeEnd =
    anchor !== undefined && head !== undefined
      ? Math.max(anchor, head)
      : undefined;
  const rangeLength =
    rangeStart !== undefined && rangeEnd !== undefined
      ? rangeEnd - rangeStart + 1
      : 0;
  const copyStatus = copyState?.bytes === bytes ? copyState.status : undefined;
  const copied = copyStatus?.startsWith("Copied") ?? false;
  const changedCount = useMemo(() => {
    if (!bytes || !compare) return 0;
    let count = Math.abs(bytes.length - compare.length);
    const shared = Math.min(bytes.length, compare.length);
    for (let index = 0; index < shared; index++) {
      if (bytes[index] !== compare[index]) count++;
    }
    return count;
  }, [bytes, compare]);

  function scrollToOffset(offset: number) {
    list.current?.scrollToIndex(Math.floor(offset / rowBytes), {
      align: "nearest",
    });
  }

  function select(nextAnchor: number, nextHead: number, scroll = true) {
    setPick({ key: resetKey, anchor: nextAnchor, head: nextHead });
    if (scroll) scrollToOffset(nextHead);
  }

  useEffect(() => {
    const end = () => {
      drag.current = false;
    };
    window.addEventListener("pointerup", end);
    return () => window.removeEventListener("pointerup", end);
  }, []);

  useEffect(() => {
    if (!mark || mark.offset >= length) return;
    setPick({ key: resetKey, anchor: mark.offset, head: mark.offset });
    scrollToOffset(mark.offset);
  }, [mark, resetKey, length]);

  async function copy() {
    if (!bytes?.length) return;
    const partial =
      rangeLength > 1 && rangeStart !== undefined && rangeEnd !== undefined;
    const chosen = partial ? bytes.subarray(rangeStart, rangeEnd + 1) : bytes;
    const limited = chosen.length > copyLimit;
    const source = limited ? chosen.subarray(0, copyLimit) : chosen;
    try {
      await navigator.clipboard.writeText(
        partial ? Array.from(source, hex).join(" ") : hexDump(source),
      );
      setCopyState({
        bytes,
        status: limited
          ? "Copied the first 512 KiB"
          : partial
            ? `Copied ${chosen.length.toLocaleString()} bytes`
            : "Copied",
      });
    } catch {
      setCopyState({ bytes, status: "Could not copy" });
    }
  }

  const selectedByte = head !== undefined ? bytes?.[head] : undefined;
  const reading =
    head !== undefined && bytes ? byteReadout(bytes, head) : undefined;
  const fieldName = head !== undefined ? fieldAt?.(head) : undefined;
  const readout = [note, fieldName, reading].filter(Boolean).join(" · ");

  return (
    <div
      className="bytes-view"
      ref={root}
      tabIndex={0}
      onKeyDown={(event) => {
        if (event.target !== event.currentTarget || !length) return;
        const current = head ?? 0;
        let next: number | undefined;
        if (event.key === "ArrowLeft") next = current - 1;
        else if (event.key === "ArrowRight") next = current + 1;
        else if (event.key === "ArrowUp") next = current - rowBytes;
        else if (event.key === "ArrowDown") next = current + rowBytes;
        else if (event.key === "Home") next = 0;
        else if (event.key === "End") next = length - 1;
        else return;
        event.preventDefault();
        const nextHead = Math.max(0, Math.min(length - 1, next));
        select(event.shiftKey ? (anchor ?? nextHead) : nextHead, nextHead);
      }}
    >
      <div className="field-tools bytes-toolbar">
        <span className="bytes-summary">
          {length
            ? `${length.toLocaleString()} ${length === 1 ? "byte" : "bytes"}`
            : empty}
          {caption ? ` · ${caption}` : ""}
          {changedCount > 0
            ? ` · ${changedCount.toLocaleString()} changed`
            : ""}
          {rangeLength > 1 &&
          rangeStart !== undefined &&
          rangeEnd !== undefined ? (
            <span className="bytes-detail">
              {` · ${hexOffset(rangeStart)}–${hexOffset(rangeEnd)} (${rangeLength.toLocaleString()})`}
            </span>
          ) : head !== undefined && selectedByte !== undefined ? (
            <span className="bytes-detail">
              {` · ${hexOffset(head)} = 0x${hex(selectedByte)}`}
              {selectedByte >= 32 && selectedByte < 127
                ? ` '${ascii(selectedByte)}'`
                : ""}
            </span>
          ) : null}
        </span>
        {children}
        <input
          className="bytes-offset-input"
          aria-label="Go to offset"
          placeholder="Offset"
          spellCheck={false}
          onKeyDown={(event) => {
            if (event.key !== "Enter") return;
            const at = parseOffset(event.currentTarget.value, length);
            if (at === undefined) return;
            event.preventDefault();
            select(at, at);
            root.current?.focus();
          }}
        />
        <button
          type="button"
          className="filter-toggle"
          disabled={!length}
          title={
            rangeLength > 1
              ? "Copy the selected bytes as hex"
              : length > copyLimit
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
      {readout && (
        <div className="bytes-readout" title={readout}>
          {readout}
        </div>
      )}
      <div className="sheet-scroll bytes-scroll" ref={viewport}>
        {length > 0 && bytes && (
          <VirtualRows
            viewport={viewport}
            list={list}
            count={Math.ceil(length / rowBytes)}
            renderRow={(index) => {
              const start = index * rowBytes;
              const row = bytes.subarray(
                start,
                Math.min(start + rowBytes, length),
              );
              const cells = Array.from(row, (byte, column) => ({
                at: start + column,
                byte,
              }));
              const buttons = (mode: "hex" | "ascii") =>
                cells.map(({ at, byte }) => {
                  const marked =
                    mark != null &&
                    at >= mark.offset &&
                    at < mark.offset + mark.length;
                  const changed =
                    compare != null &&
                    (at >= compare.length || compare[at] !== byte);
                  const pressed =
                    rangeStart !== undefined &&
                    rangeEnd !== undefined &&
                    at >= rangeStart &&
                    at <= rangeEnd;
                  return (
                    <button
                      key={at}
                      type="button"
                      className={
                        "byte" +
                        (marked ? " byte-mark" : "") +
                        (changed ? " byte-changed" : "")
                      }
                      aria-pressed={pressed}
                      aria-label={
                        mode === "hex"
                          ? `Byte ${at.toString(16)}, value ${hex(byte)}`
                          : undefined
                      }
                      tabIndex={mode === "ascii" ? -1 : undefined}
                      onPointerDown={(event) => {
                        if (event.button !== 0) return;
                        event.preventDefault();
                        root.current?.focus();
                        if (event.shiftKey) select(anchor ?? at, at, false);
                        else {
                          drag.current = true;
                          select(at, at, false);
                        }
                      }}
                      onPointerEnter={() => {
                        if (!drag.current) return;
                        setPick((current) =>
                          current?.key === resetKey
                            ? { ...current, head: at }
                            : { key: resetKey, anchor: at, head: at },
                        );
                      }}
                    >
                      {mode === "hex" ? hex(byte) : ascii(byte)}
                    </button>
                  );
                });
              const hexCells = buttons("hex");
              return (
                <div className="bytes-line">
                  <span className="bytes-offset">{hexOffset(start)}</span>
                  <span className="bytes-hex">
                    {[hexCells.slice(0, 8), hexCells.slice(8)].map(
                      (group, groupIndex) => (
                        <span className="bytes-group" key={groupIndex}>
                          {group}
                        </span>
                      ),
                    )}
                  </span>
                  <span className="bytes-ascii" aria-hidden="true">
                    {buttons("ascii")}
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
