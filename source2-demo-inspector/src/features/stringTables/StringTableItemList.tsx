import { StringTableRows } from "./StringTableRows";
import { compareTableRows } from "./stringTableChanges";
import { readStringTable } from "../../replay/readStringTable";
import { BytesView, type ByteSpan } from "../../workbench/BytesView";
import { FieldRows, fieldPathAt, type Field } from "../messages/MessageFields";
import { FilterToggle, SearchBar } from "../../workbench/PaneControls";
import { useMemo, useRef, useState } from "react";
import { useReplayStore } from "../../replay/state";

const closedFields = {
  isOpen: () => false,
  setOpen: () => {},
};
const noBytes = new Uint8Array();

function sameBytes(a?: Uint8Array | null, b?: Uint8Array | null) {
  return (
    a === b ||
    (a != null &&
      b != null &&
      a.length === b.length &&
      a.every((byte, index) => byte === b[index]))
  );
}

function formatData(data?: Uint8Array | null) {
  return data == null ? null : `${data.length} bytes`;
}

export function StringTableItemList({
  tableName,
  selectedRow,
  onSelectRow,
}: {
  tableName: string | undefined;
  selectedRow: number | undefined;
  onSelectRow: (index: number) => void;
}) {
  const session = useReplayStore((state) => state.replaySession);
  const [query, setQuery] = useState("");
  const tick = useReplayStore((state) => state.currentTick);

  const comparison = useReplayStore((state) => state.comparison);
  const previous =
    comparison?.view === "stringTables" && comparison.table === tableName
      ? comparison
      : undefined;
  const [changes, setChanges] = useState(false);
  const [previousBytesFor, setPreviousBytesFor] = useState<number>();
  const entries = useMemo(() => {
    void tick;
    return session && tableName !== undefined
      ? readStringTable(session, tableName)
      : [];
  }, [session, tableName, tick]);
  const rows = useMemo(
    () =>
      compareTableRows(entries, changes ? previous?.rows : undefined).map(
        (entry) => ({
          ...entry,
          keyText: (entry.current ?? entry.previous)?.key,
          dataSize: (entry.current ?? entry.previous)?.data?.length,
          oldData: entry.dataChanged ? formatData(entry.previous?.data) : null,
          data: formatData(entry.current?.data),
          searchValues: [
            entry.current?.key,
            entry.previous?.key,
            formatData(entry.current?.data),
            entry.dataChanged ? formatData(entry.previous?.data) : null,
          ],
        }),
      ),
    [entries, changes, previous],
  );
  const viewportRef = useRef<HTMLDivElement>(null);
  const selectedEntry = entries.find((entry) => entry.index === selectedRow);
  const previousEntry = previous?.rows.find(
    (entry) => entry.index === selectedRow,
  );
  const currentData = selectedEntry?.data ?? null;
  const previousData = previousEntry?.data ?? null;
  const bytesDiffer = previous != null && !sameBytes(currentData, previousData);
  const showingPrevious = previousBytesFor === selectedRow && bytesDiffer;
  const selectedBytes = showingPrevious
    ? previousData
    : selectedEntry
      ? currentData
      : previousData;
  const hasBytes =
    (currentData?.length ?? 0) > 0 || (previousData?.length ?? 0) > 0;
  const bytesKey = `${tableName}/${selectedRow}/${showingPrevious}`;
  const otherBytes = showingPrevious ? currentData : previousData;
  const compareBytes =
    bytesDiffer && selectedBytes ? (otherBytes ?? noBytes) : null;
  const decoded = useMemo(() => {
    if (tableName !== "userinfo" || !session || !selectedBytes?.length)
      return null;
    try {
      const text = session.decodeTableUserData("userinfo", selectedBytes);
      if (!text || text === "null") return null;
      const fields = JSON.parse(text) as Field[];
      return fields.length ? fields : null;
    } catch {
      return null;
    }
  }, [session, tableName, selectedBytes]);
  const [marked, setMarked] = useState<{
    key: string;
    span: ByteSpan | null;
  }>();
  const mark = marked?.key === bytesKey ? marked.span : null;
  const shownKey = (showingPrevious ? previousEntry : selectedEntry)?.key;
  const baselineNote =
    tableName === "instancebaseline"
      ? `Entity baseline bitstream for class ${shownKey ?? selectedRow}`
      : undefined;

  return (
    <div className="bytes-split">
      <div className="sheet">
        <SearchBar label="Filter entries" value={query} onChange={setQuery}>
          {previous && (
            <FilterToggle
              pressed={changes}
              title={`Compare with tick ${previous.tick}`}
              onClick={() => {
                setChanges(!changes);
                viewportRef.current?.scrollTo({ top: 0 });
              }}
            >
              Changes
            </FilterToggle>
          )}
        </SearchBar>
        <StringTableRows
          rows={rows}
          renderCells={(entry) => ({
            keyCell: renderTableCell({
              changed: entry.keyChanged,
              before: entry.previous?.key,
              after: entry.current?.key,
              added: !entry.previous,
              removed: !entry.current,
            }),
            dataCell: renderTableCell({
              changed: entry.dataChanged,
              before: entry.oldData,
              after: entry.data,
              added: !entry.previous,
              removed: !entry.current,
            }),
          })}
          query={query}
          viewport={viewportRef}
          selectedRow={selectedRow}
          onSelectRow={onSelectRow}
        />
      </div>
      {selectedRow !== undefined && hasBytes && (
        <section
          className="bytes-pane"
          aria-label={`User data for row ${selectedRow}`}
        >
          {decoded && (
            <div className="bytes-decoded field-tree">
              <div className="sheet-grid sheet-heading">
                <span>Field</span>
                <span>Type</span>
                <span>Value</span>
              </div>
              <FieldRows
                fields={decoded}
                expansion={closedFields}
                onShowBytes={(span) =>
                  setMarked({ key: bytesKey, span: span ?? null })
                }
              />
            </div>
          )}
          <BytesView
            bytes={selectedBytes}
            empty={
              showingPrevious
                ? "The previous row has no user data."
                : "This row has no user data."
            }
            mark={mark}
            compare={compareBytes}
            caption={decoded ? "CMsgPlayerInfo" : undefined}
            note={baselineNote}
            fieldAt={
              decoded ? (offset) => fieldPathAt(decoded, offset) : undefined
            }
            resetKey={bytesKey}
          >
            {bytesDiffer && (
              <FilterToggle
                pressed={showingPrevious}
                title={`Compare with tick ${previous?.tick}`}
                onClick={() =>
                  setPreviousBytesFor(showingPrevious ? undefined : selectedRow)
                }
              >
                Previous
              </FilterToggle>
            )}
          </BytesView>
        </section>
      )}
    </div>
  );
}

function renderTableCell({
  changed,
  before,
  after,
  added,
  removed,
}: {
  changed: boolean;
  before?: string | null;
  after?: string | null;
  added: boolean;
  removed: boolean;
}) {
  if (!changed) return after;
  const prior = added ? "absent" : (before ?? "—");
  const current = removed ? "absent" : (after ?? "—");
  const title = `${prior} → ${current}`;
  return (
    <>
      <span className="prior-value" title={title}>
        {prior} →{" "}
      </span>
      <span className="table-change-value" title={title}>
        {current}
      </span>
    </>
  );
}
