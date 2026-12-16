import { useMemo, useState } from "react";
import { PacketGameEventFields } from "./PacketGameEventFields";
import { useTableSort } from "../../workbench/tableSort";
import { FilterToggle, SearchBar } from "../../workbench/PaneControls";
import { TreeToggle } from "../../workbench/FieldColumnHeader";
import { SheetTable } from "../../workbench/SheetTable";
import { BytesView } from "../../workbench/BytesView";
import { hexOffset } from "../../workbench/byteReadout";
import { readMessageData } from "./readMessageData";
import {
  fieldExpansionDefaults,
  fieldPathAt,
  FieldRows,
  filterMessageFields,
  sortMessageFields,
  type ByteSpan,
} from "./MessageFields";
import { EntityChangeFields } from "./EntityChangeFields";
import { PacketTableEntries } from "./PacketStringTablesPanel";

import type { useMessageNavigation } from "./useMessageNavigation";

interface PayloadInfo {
  compressed: boolean;
  fileOffset?: number;
  storedLength?: number;
  decompressedLength: number;
}

interface ByteView {
  key: string;
  stored: boolean;
  mark: ByteSpan | null;
}

function payloadCaption(info: PayloadInfo, stored: boolean) {
  const file =
    info.fileOffset === undefined
      ? undefined
      : `file ${hexOffset(info.fileOffset)}`;
  if (stored) return ["stored", file].filter(Boolean).join(" · ");
  if (!info.compressed) return file;
  const size =
    info.storedLength === undefined
      ? undefined
      : `stored ${info.storedLength.toLocaleString()} bytes`;
  return ["decompressed", file, size].filter(Boolean).join(" · ");
}

export function MessageDetails({
  fieldQuery,
  setFieldQuery,
  eventFocus,
  gameEvents,
  linkError,
  tableFocus,
  inspector,
  tableDetails,
  tableBranch,
  entityFocus,
  changedEntityIndex,
  changedEntity,
  selectedBranch,
  openEntityView,
  problem,
  selected,
  details,
}: ReturnType<typeof useMessageNavigation>["detailsProps"]) {
  const fieldSort = useTableSort();
  const [showBytes, setShowBytes] = useState(false);
  const messageKey = `${selected?.command ?? ""}/${selected?.child ?? ""}`;
  const [byteView, setByteView] = useState<ByteView>({
    key: messageKey,
    stored: false,
    mark: null,
  });
  const bytesState: ByteView =
    byteView.key === messageKey
      ? byteView
      : { key: messageKey, stored: false, mark: null };
  if (byteView !== bytesState) setByteView(bytesState);
  const info = useMemo(
    () =>
      readMessageData(
        () =>
          showBytes && inspector && selected
            ? (JSON.parse(
                inspector.payloadInfo(
                  selected.command,
                  selected.child ?? undefined,
                ),
              ) as PayloadInfo)
            : null,
        null,
      ),
    [inspector, selected, showBytes],
  );
  const showStored = bytesState.stored && !!info.value?.compressed;
  const payload = useMemo(
    () =>
      readMessageData(
        () =>
          showBytes && inspector && selected
            ? inspector.payloadBytes(
                selected.command,
                selected.child ?? undefined,
                showStored,
              )
            : null,
        null,
      ),
    [inspector, selected, showBytes, showStored],
  );
  const [fieldExpansion, setFieldExpansion] = useState<
    ReadonlyMap<string, boolean>
  >(() => new Map());
  const fieldKey = (path: string) =>
    `${selected?.command}/${selected?.child}/${path}`;
  const { expandablePaths, openByDefault } = useMemo(
    () => fieldExpansionDefaults(details.value),
    [details.value],
  );
  const isFieldOpen = (path: string) =>
    fieldExpansion.get(fieldKey(path)) ?? openByDefault.has(path);
  const allExpanded = expandablePaths.every(isFieldOpen);
  function setFieldsOpen(paths: string[], open: boolean) {
    setFieldExpansion((previous) => {
      const next = new Map(previous);
      for (const path of paths) next.set(fieldKey(path), open);
      return next;
    });
  }
  return eventFocus ? (
    <PacketGameEventFields
      key={eventFocus.key + "/" + eventFocus.id}
      event={gameEvents.results
        .get(eventFocus.key)
        ?.changes.find((event) => event.id === eventFocus.id)}
      error={gameEvents.results.get(eventFocus.key)?.error || linkError}
    />
  ) : tableFocus && inspector ? (
    <div className="sheet">
      <PacketTableEntries
        key={tableFocus.key + "/" + tableFocus.name}
        table={tableDetails?.value}
        error={tableDetails?.error || tableBranch?.error || linkError}
      />
    </div>
  ) : entityFocus ? (
    <EntityChangeFields
      key={entityFocus.key + "/" + changedEntityIndex}
      change={changedEntity}
      targetPath={entityFocus.target?.path.join(".")}
      error={
        linkError ||
        selectedBranch?.error ||
        (selectedBranch && !changedEntity
          ? "The source field change is unavailable."
          : undefined)
      }
      openEntity={(change) => openEntityView(change.handle, false)}
      openLinkedEntity={(handle) => openEntityView(handle, false)}
      openBaseline={(change) => openEntityView(change.class_id, true)}
    />
  ) : (
    <div className="sheet">
      <SearchBar
        label="Filter fields"
        value={fieldQuery}
        onChange={setFieldQuery}
      >
        <FilterToggle
          pressed={showBytes}
          title="Show the protobuf payload"
          onClick={() => setShowBytes(!showBytes)}
        >
          Bytes
        </FilterToggle>
      </SearchBar>
      <SheetTable
        tableId="message-fields"
        tree
        leadingControl={
          expandablePaths.length > 0 && !fieldQuery.trim() ? (
            <TreeToggle
              expanded={allExpanded}
              onToggle={() => setFieldsOpen(expandablePaths, !allExpanded)}
            />
          ) : undefined
        }
        columns={["Field", "Type", "Value"]}
        sort={fieldSort.sort}
        onSort={fieldSort.toggleSort}
      >
        {problem && (
          <p role="alert" className="notice">
            {problem}
          </p>
        )}
        {inspector && (
          <FieldRows
            key={
              selected?.command +
              "/" +
              selected?.child +
              "/" +
              fieldQuery.trim() +
              "/" +
              fieldSort.sort?.column +
              "/" +
              fieldSort.sort?.direction
            }
            expansion={{
              isOpen: isFieldOpen,
              setOpen: (path, open) => setFieldsOpen([path], open),
            }}
            fields={sortMessageFields(
              filterMessageFields(details.value, fieldQuery),
              fieldSort.sort,
            )}
            onShowBytes={(span) => {
              setShowBytes(true);
              setByteView({
                key: messageKey,
                stored: false,
                mark: span ?? null,
              });
            }}
          />
        )}
      </SheetTable>
      {showBytes && (
        <section className="bytes-pane" aria-label="Protobuf payload">
          {payload.error ? (
            <p role="alert" className="notice">
              {payload.error}
            </p>
          ) : selected ? (
            <BytesView
              bytes={payload.value}
              empty="This message has an empty payload."
              mark={showStored ? null : bytesState.mark}
              caption={
                info.value ? payloadCaption(info.value, showStored) : undefined
              }
              fieldAt={
                showStored
                  ? undefined
                  : (offset) => fieldPathAt(details.value, offset)
              }
              resetKey={`${messageKey}/${showStored}`}
            >
              {info.value?.compressed && (
                <FilterToggle
                  pressed={showStored}
                  title="Show the Snappy bytes stored in the file"
                  onClick={() =>
                    setByteView({
                      key: messageKey,
                      stored: !showStored,
                      mark: bytesState.mark,
                    })
                  }
                >
                  Stored
                </FilterToggle>
              )}
            </BytesView>
          ) : (
            <p className="notice">Select a message to inspect its payload.</p>
          )}
        </section>
      )}
    </div>
  );
}
