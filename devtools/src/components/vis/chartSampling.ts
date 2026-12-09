// SVG hit targets share a fixed budget. Their indices still refer to the full input.
export const MAX_CHART_MARKS = 1200;

export function sampleIndices(length: number, limit: number): number[] {
  const count = Math.min(length, limit);
  return Array.from({ length: count }, (_, i) =>
    count <= 1 ? 0 : Math.round(i * (length - 1) / (count - 1)),
  );
}

// Preserve short peaks and troughs in dense time series as well as both endpoints.
export function chartIndices(values: readonly number[], limit: number): number[] {
  if (values.length <= limit || limit < 4) return sampleIndices(values.length, limit);
  const buckets = Math.floor((limit - 2) / 2);
  const indices = [0];
  for (let b = 0; b < buckets; b++) {
    const start = 1 + Math.floor(b * (values.length - 2) / buckets);
    const end = 1 + Math.floor((b + 1) * (values.length - 2) / buckets);
    let lo = start;
    let hi = start;
    for (let i = start + 1; i < end; i++) {
      if (values[i]! < values[lo]!) lo = i;
      if (values[i]! > values[hi]!) hi = i;
    }
    indices.push(Math.min(lo, hi));
    if (lo !== hi) indices.push(Math.max(lo, hi));
  }
  indices.push(values.length - 1);
  return indices;
}
