import { replaySource } from "./replaySource";
import { readReplayInput } from "./readReplayInput";
import { expose, transfer } from "comlink";
import initInspector, {
  ReplayActivityIndex,
} from "../generated/wasm/inspector";
import type { ActivityApi } from "./activityQuery";

async function buildIndex(file: File) {
  await initInspector();
  const source = replaySource(file);
  return source
    ? ReplayActivityIndex.fromReader(file.size, source)
    : (await readReplayInput(file)).intoActivity();
}

let index: Promise<ReplayActivityIndex> | undefined;

const api: ActivityApi = {
  async read(file, query) {
    index ??= buildIndex(file);
    const activity = await index;
    const points =
      query.view === "entityOccurrences"
        ? activity.entityOccurrences(query.handle)
        : query.view === "stringTableOccurrences"
          ? activity.stringTableOccurrences(query.name)
          : query.view === "entities"
            ? activity.entities(query.handle)
            : query.view === "baselineEntities"
              ? activity.baselines(query.classId)
              : activity.stringTables(query.table, query.row);
    return transfer(points, [points.buffer as ArrayBuffer]);
  },
};
expose(api);
