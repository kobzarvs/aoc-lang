import type { VisItemIR } from '@/core/domain/schemas';

export interface ResolvedGraphNode {
  key: string;
  label: string;
  x: number;
  y: number;
  color?: string;
  group?: string;
  target?: boolean;
  bornStep: number;
}

export interface ResolvedGraphEdge {
  u: string;
  v: string;
  label?: string;
  directed: boolean;
  dashed: boolean;
  curve: number;
  color?: string;
  group?: string;
  bornStep: number;
}

export interface ComputedGraphLayout {
  positions: Map<string, [number, number]>;
  nodes: ResolvedGraphNode[];
  edges: ResolvedGraphEdge[];
}

type LayoutMode = 'auto' | 'layered' | 'force' | 'circle';

export const FORCE_MAX_NODES = 600;
export const FORCE_MAX_EDGES = 4000;
const LAYERED_SWEEP_MAX_NODES = 2000;
const graphPositionsCache = new WeakMap<readonly VisItemIR[], Map<string, [number, number]>>();

function computeCirclePositions(
  keys: readonly string[],
  pinned: ReadonlyMap<string, readonly [number, number]>,
): Map<string, [number, number]> {
  const out = new Map<string, [number, number]>();
  const n = keys.length;
  if (n === 0) return out;
  if (n === 1) {
    const p = pinned.get(keys[0]!);
    out.set(keys[0]!, p ? [p[0], p[1]] : [0, 0]);
    return out;
  }
  const radius = Math.max(90, n * 26);
  for (let i = 0; i < n; i += 1) {
    const key = keys[i]!;
    const p = pinned.get(key);
    if (p) {
      out.set(key, [p[0], p[1]]);
    } else {
      const angle = Math.PI * 0.5 - (2 * Math.PI * i) / n;
      out.set(key, [Math.cos(angle) * radius, Math.sin(angle) * radius]);
    }
  }
  return out;
}

function tryLayeredDagPositions(
  keys: readonly string[],
  edgePairs: ReadonlyArray<readonly [string, string]>,
  pinned: ReadonlyMap<string, readonly [number, number]>,
  requireAcyclic: boolean,
): Map<string, [number, number]> | null {
  const n = keys.length;
  if (n === 0) return new Map();
  const idxByKey = new Map<string, number>();
  keys.forEach((k, idx) => idxByKey.set(k, idx));

  const adj: number[][] = Array.from({ length: n }, () => []);
  const parents: number[][] = Array.from({ length: n }, () => []);
  const indeg = new Int32Array(n);

  for (const [uKey, vKey] of edgePairs) {
    const u = idxByKey.get(uKey);
    const v = idxByKey.get(vKey);
    if (u === undefined || v === undefined || u === v) continue;
    adj[u]!.push(v);
    parents[v]!.push(u);
    indeg[v]! += 1;
  }

  const queue: number[] = [];
  for (let i = 0; i < n; i += 1) {
    if (indeg[i] === 0) queue.push(i);
  }

  const rank = new Int32Array(n);
  const visited = new Uint8Array(n);
  let head = 0;
  while (head < queue.length) {
    const u = queue[head++]!;
    visited[u] = 1;
    for (const v of adj[u]!) {
      if (rank[u]! + 1 > rank[v]!) {
        rank[v] = rank[u]! + 1;
      }
      indeg[v]! -= 1;
      if (indeg[v] === 0) {
        queue.push(v);
      }
    }
  }

  if (queue.length < n) {
    if (requireAcyclic) return null;
    // Assign remaining cycle nodes via BFS wave fallback when user explicitly requested `layered`
    for (let i = 0; i < n; i += 1) {
      if (!visited[i]) {
        let maxParentRank = 0;
        for (const p of parents[i]!) {
          if (visited[p] && rank[p]! + 1 > maxParentRank) {
            maxParentRank = rank[p]! + 1;
          }
        }
        rank[i] = maxParentRank;
        visited[i] = 1;
      }
    }
  }

  let maxRank = 0;
  for (let i = 0; i < n; i += 1) {
    if (rank[i]! > maxRank) maxRank = rank[i]!;
  }

  const layers: number[][] = Array.from({ length: maxRank + 1 }, () => []);
  for (let i = 0; i < n; i += 1) {
    layers[rank[i]!]!.push(i);
  }

  // Barycenter crossing reduction sweeps (precomputed per layer; skipped on huge graphs)
  if (n <= LAYERED_SWEEP_MAX_NODES) {
    const orderInLayer = new Float64Array(n);
    const bary = new Float64Array(n);
    for (const layer of layers) {
      layer.forEach((nodeIdx, pos) => {
        orderInLayer[nodeIdx] = pos;
      });
    }

    for (let sweep = 0; sweep < 4; sweep += 1) {
      for (let r = 1; r <= maxRank; r += 1) {
        const layer = layers[r]!;
        for (const nodeIdx of layer) {
          const ps = parents[nodeIdx]!;
          if (ps.length === 0) {
            bary[nodeIdx] = orderInLayer[nodeIdx]!;
          } else {
            let sum = 0;
            for (let k = 0; k < ps.length; k += 1) sum += orderInLayer[ps[k]!]!;
            bary[nodeIdx] = sum / ps.length;
          }
        }
        layer.sort((a, b) => bary[a]! - bary[b]!);
        layer.forEach((nodeIdx, pos) => { orderInLayer[nodeIdx] = pos; });
      }
    }
  }

  const xSpacing = 150;
  const ySpacing = 100;
  const out = new Map<string, [number, number]>();

  for (let r = 0; r <= maxRank; r += 1) {
    const layer = layers[r]!;
    const totalH = (layer.length - 1) * ySpacing;
    for (let idx = 0; idx < layer.length; idx += 1) {
      const nodeIdx = layer[idx]!;
      const key = keys[nodeIdx]!;
      const p = pinned.get(key);
      if (p) {
        out.set(key, [p[0], p[1]]);
      } else {
        const x = (r - maxRank * 0.5) * xSpacing;
        const y = totalH * 0.5 - idx * ySpacing;
        out.set(key, [x, y]);
      }
    }
  }

  return out;
}

function computeForcePositions(
  keys: readonly string[],
  edgePairs: ReadonlyArray<readonly [string, string]>,
  pinned: ReadonlyMap<string, readonly [number, number]>,
): Map<string, [number, number]> {
  const n = keys.length;
  if (n <= 2 || n > FORCE_MAX_NODES || edgePairs.length > FORCE_MAX_EDGES) {
    return computeCirclePositions(keys, pinned);
  }

  const idxByKey = new Map<string, number>();
  keys.forEach((k, i) => idxByKey.set(k, i));

  const xs = new Float64Array(n);
  const ys = new Float64Array(n);
  const isFixed = new Uint8Array(n);
  const initRadius = Math.max(90, Math.sqrt(n) * 65);

  for (let i = 0; i < n; i += 1) {
    const p = pinned.get(keys[i]!);
    if (p) {
      xs[i] = p[0];
      ys[i] = p[1];
      isFixed[i] = 1;
    } else {
      const angle = (2 * Math.PI * i) / n;
      const r = initRadius * (0.65 + 0.35 * ((i * 7) % 11) / 10);
      xs[i] = Math.cos(angle) * r;
      ys[i] = Math.sin(angle) * r;
    }
  }

  const edgesIdx: Array<[number, number]> = [];
  for (const [uKey, vKey] of edgePairs) {
    const u = idxByKey.get(uKey);
    const v = idxByKey.get(vKey);
    if (u !== undefined && v !== undefined && u !== v) {
      edgesIdx.push([u, v]);
    }
  }

  const idealLen = Math.max(85, Math.min(180, initRadius * 1.4 / Math.sqrt(n)));
  const iters = n > 300 ? 24 : n > 140 ? 36 : 72;
  const dispX = new Float64Array(n);
  const dispY = new Float64Array(n);

  for (let iter = 0; iter < iters; iter += 1) {
    dispX.fill(0);
    dispY.fill(0);
    const temp = initRadius * 0.45 * (1 - iter / iters);

    // Repulsive forces (stride-sampled for n > 180 to stay under frame budget)
    const stride = n > 180 ? Math.max(1, Math.ceil(n / 96)) : 1;
    for (let i = 0; i < n; i += 1) {
      for (let j = i + 1; j < n; j += stride) {
        const dx = xs[i]! - xs[j]!;
        const dy = ys[i]! - ys[j]!;
        const dist = Math.max(1, Math.hypot(dx, dy));
        const force = ((idealLen * idealLen) / dist) * stride;
        const fx = (dx / dist) * force;
        const fy = (dy / dist) * force;
        dispX[i]! += fx;
        dispY[i]! += fy;
        dispX[j]! -= fx;
        dispY[j]! -= fy;
      }
    }

    // Attractive spring forces along edges
    for (const [u, v] of edgesIdx) {
      const dx = xs[u]! - xs[v]!;
      const dy = ys[u]! - ys[v]!;
      const dist = Math.max(1, Math.hypot(dx, dy));
      const force = (dist * dist) / idealLen;
      const fx = (dx / dist) * force;
      const fy = (dy / dist) * force;
      dispX[u]! -= fx;
      dispY[u]! -= fy;
      dispX[v]! += fx;
      dispY[v]! += fy;
    }

    // Gentle centering gravity so disconnected components stay cohesive
    for (let i = 0; i < n; i += 1) {
      if (isFixed[i]) continue;
      dispX[i]! -= xs[i]! * 0.04;
      dispY[i]! -= ys[i]! * 0.04;
      const d = Math.hypot(dispX[i]!, dispY[i]!);
      if (d > 1e-6) {
        const step = Math.min(d, Math.max(2, temp));
        xs[i]! += (dispX[i]! / d) * step;
        ys[i]! += (dispY[i]! / d) * step;
      }
    }
  }

  const out = new Map<string, [number, number]>();
  for (let i = 0; i < n; i += 1) {
    out.set(keys[i]!, [xs[i]!, ys[i]!]);
  }
  return out;
}

/** Coordinates depend only on the complete scene, independently of playback and filters. */
export function computeGraphPositions(allSceneItems: readonly VisItemIR[]) {
  const cached = graphPositionsCache.get(allSceneItems);
  if (cached) return cached;

  const allKeys: string[] = [];
  const seenKeys = new Set<string>();
  const pinned = new Map<string, readonly [number, number]>();
  const allEdgePairs: Array<[string, string]> = [];
  let layoutMode: LayoutMode = 'auto';
  let defaultDirected = false;

  const registerKey = (k: string) => {
    if (!seenKeys.has(k)) {
      seenKeys.add(k);
      allKeys.push(k);
    }
  };

  for (const item of allSceneItems) {
    if (item.op === 'graph') {
      layoutMode = item.layout;
      defaultDirected = item.directed;
      for (const nk of item.nodes) registerKey(nk);
      for (const [u, v] of item.edges) {
        registerKey(u);
        registerKey(v);
        allEdgePairs.push([u, v]);
      }
    } else if (item.op === 'node') {
      registerKey(item.key);
      if (item.pos) {
        pinned.set(item.key, item.pos);
      }
    } else if (item.op === 'edge') {
      registerKey(item.u);
      registerKey(item.v);
      allEdgePairs.push([item.u, item.v]);
      if (item.directed) defaultDirected = true;
    }
  }

  let positions: Map<string, [number, number]>;
  if (allKeys.length === 0) {
    positions = new Map();
  } else if (pinned.size === allKeys.length) {
    positions = new Map();
    for (const k of allKeys) {
      const p = pinned.get(k)!;
      positions.set(k, [p[0], p[1]]);
    }
  } else if (layoutMode === 'circle') {
    positions = computeCirclePositions(allKeys, pinned);
  } else if (layoutMode === 'layered') {
    positions =
      tryLayeredDagPositions(allKeys, allEdgePairs, pinned, false) ??
      computeForcePositions(allKeys, allEdgePairs, pinned);
  } else if (layoutMode === 'force') {
    positions = computeForcePositions(allKeys, allEdgePairs, pinned);
  } else {
    // 'auto': prefer layered DAG layout for directed acyclic graphs, circle for edgeless small sets, force otherwise
    const dag =
      defaultDirected && allEdgePairs.length > 0 && allKeys.length <= 240
        ? tryLayeredDagPositions(allKeys, allEdgePairs, pinned, true)
        : null;
    if (dag) {
      positions = dag;
    } else if (allEdgePairs.length === 0 && allKeys.length <= 16) {
      positions = computeCirclePositions(allKeys, pinned);
    } else {
      positions = computeForcePositions(allKeys, allEdgePairs, pinned);
    }
  }

  graphPositionsCache.set(allSceneItems, positions);
  return positions;
}

export function resolveVisibleGraph(
  layout: Map<string, [number, number]>,
  visibleItems: readonly VisItemIR[],
): ComputedGraphLayout {
  let positions = layout;
  const visibleNodeMap = new Map<string, ResolvedGraphNode>();
  const rawEdges: ResolvedGraphEdge[] = [];
  let visibleGraphDirected = false;

  const ensureVisibleNode = (key: string, bornStep: number): ResolvedGraphNode => {
    const existing = visibleNodeMap.get(key);
    if (existing) return existing;
    const pos = positions.get(key) ?? [0, 0];
    const created: ResolvedGraphNode = {
      key,
      label: key,
      x: pos[0],
      y: pos[1],
      bornStep,
    };
    visibleNodeMap.set(key, created);
    return created;
  };

  for (const item of visibleItems) {
    if (item.op === 'graph') {
      visibleGraphDirected = item.directed;
      for (const nk of item.nodes) {
        const nd = ensureVisibleNode(nk, item.bornStep);
        if (item.color && !nd.color) nd.color = item.color;
        if (item.group && !nd.group) nd.group = item.group;
      }
      for (const [u, v, edgeLbl] of item.edges) {
        ensureVisibleNode(u, item.bornStep);
        ensureVisibleNode(v, item.bornStep);
        rawEdges.push({
          u,
          v,
          label: edgeLbl ?? undefined,
          directed: item.directed,
          dashed: false,
          curve: 0,
          color: item.color,
          group: item.group,
          bornStep: item.bornStep,
        });
      }
    } else if (item.op === 'node') {
      const nd = ensureVisibleNode(item.key, item.bornStep);
      if (item.pos) {
        nd.x = item.pos[0];
        nd.y = item.pos[1];
        const pinned = positions.get(item.key);
        if (pinned?.[0] !== nd.x || pinned[1] !== nd.y) {
          if (positions === layout) positions = new Map(positions);
          positions.set(item.key, [nd.x, nd.y]);
        }
      }
      if (item.label) nd.label = item.label;
      if (item.color) nd.color = item.color;
      if (item.group) nd.group = item.group;
      if (item.target !== undefined) nd.target = item.target;
      if (item.bornStep > nd.bornStep) nd.bornStep = item.bornStep;
    } else if (item.op === 'edge') {
      ensureVisibleNode(item.u, item.bornStep);
      ensureVisibleNode(item.v, item.bornStep);
      rawEdges.push({
        u: item.u,
        v: item.v,
        label: item.label,
        directed: item.directed ?? visibleGraphDirected,
        dashed: Boolean(item.dashed),
        curve: item.curve ?? 0,
        color: item.color,
        group: item.group,
        bornStep: item.bornStep,
      });
    }
  }

  // Auto-curve opposite directed edges `(u -> v)` and `(v -> u)` so they don't collide
  const pairSet = new Set(rawEdges.map((e) => `${e.u}\u0000${e.v}`));
  for (const edge of rawEdges) {
    if (edge.curve === 0 && edge.u !== edge.v && pairSet.has(`${edge.v}\u0000${edge.u}`)) {
      edge.curve = 0.22;
    }
  }

  return {
    positions,
    nodes: Array.from(visibleNodeMap.values()),
    edges: rawEdges,
  };
}
