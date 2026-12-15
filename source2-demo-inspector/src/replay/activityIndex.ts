export function activityIndex(data: Uint32Array, stride: 1 | 2 | 4) {
  const size = data.length / stride;
  const ticks = new Int32Array(size);
  const matches = new Float64Array(size + 1);
  const created = stride === 4 ? new Float64Array(size + 1) : undefined;
  const deleted = stride === 4 ? new Float64Array(size + 1) : undefined;
  let order: Uint32Array | undefined;
  for (let i = stride; i < data.length; i += stride) {
    if (data[i] < data[i - stride]) {
      order = new Uint32Array(size);
      for (let j = 0; j < size; j++) order[j] = j * stride;
      order.sort((a, b) => data[a] - data[b]);
      break;
    }
  }
  for (let i = 0; i < size; i++) {
    const offset = order ? order[i] : i * stride;
    ticks[i] = data[offset];
    matches[i + 1] = matches[i] + (stride === 1 ? 1 : data[offset + 1]);
    if (created && deleted) {
      created[i + 1] = created[i] + data[offset + 2];
      deleted[i + 1] = deleted[i] + data[offset + 3];
    }
  }
  return { ticks, matches, created, deleted };
}

export type ActivityIndex = ReturnType<typeof activityIndex>;
