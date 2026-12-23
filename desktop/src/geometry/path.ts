import type { Vec } from "./matrix";

/** Points per curve segment when flattening for bounds and hit tests. */
const CURVE_STEPS = 12;

const cache = new Map<string, Vec[][]>();

/**
 * Flattens SVG path data into polylines (curves sampled), for bounds,
 * snapping and selection. Supports M, L, H, V, Q, C and Z in absolute and
 * relative form, which covers what the importer writes. Results are cached.
 */
export function flatten(d: string): Vec[][] {
  let hit = cache.get(d);
  if (!hit) {
    hit = parse(d);
    if (cache.size > 5000) cache.clear();
    cache.set(d, hit);
  }
  return hit;
}

const controlCache = new Map<string, Vec[]>();

/**
 * Every end and control point in the path, in absolute coordinates. Their
 * bounds anchor layout instances; this must match the Rust side
 * (`Project::unit_origin`), which uses the same points.
 */
export function controlPoints(d: string): Vec[] {
  let hit = controlCache.get(d);
  if (!hit) {
    hit = parse(d, true).flat();
    if (controlCache.size > 5000) controlCache.clear();
    controlCache.set(d, hit);
  }
  return hit;
}

function parse(d: string, controls = false): Vec[][] {
  const tokens = d.match(/[MLHVQCZmlhvqcz]|[-+]?(?:\d*\.\d+|\d+\.?)(?:[eE][-+]?\d+)?/g) ?? [];
  const lines: Vec[][] = [];
  let line: Vec[] = [];
  let cur: Vec = { x: 0, y: 0 };
  let start: Vec = { x: 0, y: 0 };
  let cmd = "";
  let i = 0;

  const num = () => Number(tokens[i++]);
  const hasNumber = () => i < tokens.length && !/[A-Za-z]/.test(tokens[i]);
  const point = (rel: boolean): Vec => {
    const x = num();
    const y = num();
    return rel ? { x: cur.x + x, y: cur.y + y } : { x, y };
  };
  const push = (p: Vec) => {
    line.push(p);
    cur = p;
  };

  while (i < tokens.length) {
    if (/[A-Za-z]/.test(tokens[i])) cmd = tokens[i++];
    const rel = cmd === cmd.toLowerCase();
    switch (cmd.toUpperCase()) {
      case "M": {
        if (line.length) lines.push(line);
        const p = point(rel);
        line = [p];
        cur = start = p;
        // Further pairs after M are implicit L.
        cmd = rel ? "l" : "L";
        break;
      }
      case "L":
        push(point(rel));
        break;
      case "H": {
        const x = num();
        push({ x: rel ? cur.x + x : x, y: cur.y });
        break;
      }
      case "V": {
        const y = num();
        push({ x: cur.x, y: rel ? cur.y + y : y });
        break;
      }
      case "Q": {
        const p0 = cur;
        const c = point(rel);
        const p = point(rel);
        if (controls) {
          line.push(c);
          push(p);
          break;
        }
        for (let s = 1; s <= CURVE_STEPS; s++) {
          const t = s / CURVE_STEPS;
          const u = 1 - t;
          push({
            x: u * u * p0.x + 2 * u * t * c.x + t * t * p.x,
            y: u * u * p0.y + 2 * u * t * c.y + t * t * p.y,
          });
        }
        break;
      }
      case "C": {
        const p0 = cur;
        const c1 = point(rel);
        const c2 = point(rel);
        const p = point(rel);
        if (controls) {
          line.push(c1, c2);
          push(p);
          break;
        }
        for (let s = 1; s <= CURVE_STEPS; s++) {
          const t = s / CURVE_STEPS;
          const u = 1 - t;
          push({
            x: u * u * u * p0.x + 3 * u * u * t * c1.x + 3 * u * t * t * c2.x + t * t * t * p.x,
            y: u * u * u * p0.y + 3 * u * u * t * c1.y + 3 * u * t * t * c2.y + t * t * t * p.y,
          });
        }
        break;
      }
      case "Z":
        if (line.length) {
          if (!controls) line.push(start);
          lines.push(line);
        }
        line = [];
        cur = start;
        // A command letter must follow Z.
        if (hasNumber()) i++;
        break;
      default:
        // Unsupported command: skip its numbers.
        i++;
        while (hasNumber()) i++;
    }
  }
  if (line.length) lines.push(line);
  return lines;
}
