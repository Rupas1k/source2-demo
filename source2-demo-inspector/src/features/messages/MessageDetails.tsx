import { useMemo, useState } from "react";
import { PacketGameEventFields } from "./PacketGameEventFields";
import { useTableSort } from "../../workbench/tableSort";
import { SearchBar } from "../../workbench/PaneControls";
import { TreeToggle } from "../../workbench/FieldColumnHeader";
import { SheetTable } from "../../workbench/SheetTable";
import {
  fieldExpansionDefaults,
  FieldRows,
  fieldsAllOpen,
  filterMessageFields,
  sortMessageFields,
} from "./MessageFields";
import { EntityChangeFields } from "./EntityChangeFields";
import { PacketTableEntries } from "./PacketStringTablesPanel";

import type { useMessageNavigation } from "./useMessageNavigation";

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
  const [fieldExpansion, setFieldExpansion] = useState<
    ReadonlyMap<string, boolean>
  >(() => new Map());
  const [forcedExpansion, setForcedExpansion] = useState<{
    query: string;
    open: boolean;
  }>();
  const fieldKey = (path: string) =>
    `${selected?.command}/${selected?.child}/${path}`;
  const { expandablePaths, openByDefault } = useMemo(
    () => fieldExpansionDefaults(details.value),
    [details.value],
  );
  const isFieldOpen = (path: string) =>
    fieldExpansion.get(fieldKey(path)) ?? openByDefault.has(path);
  const allExpanded = expandablePaths.every(isFieldOpen);
  const fieldTerm = fieldQuery.trim();
  const shownFields = useMemo(
    () =>
      sortMessageFields(
        filterMessageFields(details.value, fieldQuery),
        fieldSort.sort,
      ),
    [details.value, fieldQuery, fieldSort.sort],
  );
  const shownExpandable =
    fieldExpansionDefaults(shownFields).expandablePaths.length > 0;
  const forcedOpen =
    forcedExpansion?.query === fieldTerm ? forcedExpansion.open : undefined;
  const searchExpanded = forcedOpen ?? fieldsAllOpen(shownFields, isFieldOpen);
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
      />
      <SheetTable
        tableId="message-fields"
        tree
        leadingControl={
          shownExpandable ? (
            <TreeToggle
              expanded={fieldTerm ? searchExpanded : allExpanded}
              onToggle={() => {
                if (fieldTerm) {
                  setForcedExpansion({
                    query: fieldTerm,
                    open: !searchExpanded,
                  });
                  return;
                }
                setFieldsOpen(expandablePaths, !allExpanded);
              }}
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
              (fieldTerm ? String(forcedOpen) : "") +
              "/" +
              fieldSort.sort?.column +
              "/" +
              fieldSort.sort?.direction
            }
            expansion={{
              isOpen: isFieldOpen,
              setOpen: (path, open) => setFieldsOpen([path], open),
              forcedOpen: fieldTerm ? forcedOpen : undefined,
            }}
            fields={shownFields}
          />
        )}
      </SheetTable>
    </div>
  );
}
