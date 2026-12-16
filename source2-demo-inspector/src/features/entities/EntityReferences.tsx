import { useRef } from "react";
import { SheetTable } from "../../workbench/SheetTable";
import { VirtualRows } from "../../workbench/VirtualRows";

export interface IncomingReference {
  index: number;
  name: string;
  field: string;
  value: string;
}

export function EntityReferences({
  rows,
  onOpen,
}: {
  rows: IncomingReference[];
  onOpen: (reference: IncomingReference) => void;
}) {
  const viewport = useRef<HTMLDivElement>(null);
  return (
    <SheetTable
      tableId="entity-references"
      columns={["Entity", "Field", "Handle"]}
      className="entity-references"
      viewportRef={viewport}
    >
      {rows.length === 0 ? (
        <p className="notice">Nothing points at this entity.</p>
      ) : (
        <VirtualRows
          viewport={viewport}
          count={rows.length}
          renderRow={(position) => {
            const row = rows[position];
            if (!row) return null;
            const label = `${row.name} ${row.index}, ${row.field}`;
            return (
              <div
                role="button"
                tabIndex={0}
                className="sheet-grid sheet-row"
                data-stripe={position % 2 === 1 || undefined}
                title={`Open ${label}`}
                onClick={() => onOpen(row)}
                onKeyDown={(event) => {
                  if (event.key !== "Enter" && event.key !== " ") return;
                  event.preventDefault();
                  onOpen(row);
                }}
              >
                <span className="message-select">
                  <span className="truncate">{row.name}</span>
                  <span className="entity-id">{row.index}</span>
                </span>
                <span className="truncate" title={row.field}>
                  {row.field}
                </span>
                <span className="field-value" title={row.value}>
                  {row.value}
                </span>
              </div>
            );
          }}
        />
      )}
    </SheetTable>
  );
}
