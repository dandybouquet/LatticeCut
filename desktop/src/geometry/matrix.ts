import type { Transform } from "../generated/Transform";

/** A 2D point in inches (y down). */
export interface Vec {
  x: number;
  y: number;
}

/**
 * Affine matrix `[a, b, c, d, e, f]`, mapping (x, y) to
 * (a·x + c·y + e, b·x + d·y + f) — the SVG `matrix()` convention.
 */
export type Matrix = readonly [number, number, number, number, number, number];

export const IDENTITY: Matrix = [1, 0, 0, 1, 0, 0];

/** `m ∘ n`: applies `n` first, then `m`. */
export function multiply(m: Matrix, n: Matrix): Matrix {
  return [
    m[0] * n[0] + m[2] * n[1],
    m[1] * n[0] + m[3] * n[1],
    m[0] * n[2] + m[2] * n[3],
    m[1] * n[2] + m[3] * n[3],
    m[0] * n[4] + m[2] * n[5] + m[4],
    m[1] * n[4] + m[3] * n[5] + m[5],
  ];
}

export function apply(m: Matrix, p: Vec): Vec {
  return { x: m[0] * p.x + m[2] * p.y + m[4], y: m[1] * p.x + m[3] * p.y + m[5] };
}

export function invert(m: Matrix): Matrix {
  const det = m[0] * m[3] - m[1] * m[2];
  if (Math.abs(det) < 1e-12) return IDENTITY;
  return [
    m[3] / det,
    -m[1] / det,
    -m[2] / det,
    m[0] / det,
    (m[2] * m[5] - m[3] * m[4]) / det,
    (m[1] * m[4] - m[0] * m[5]) / det,
  ];
}

export function translation(dx: number, dy: number): Matrix {
  return [1, 0, 0, 1, dx, dy];
}

/** Scale by (sx, sy) about `origin`. */
export function scaling(sx: number, sy: number, origin: Vec = { x: 0, y: 0 }): Matrix {
  return [sx, 0, 0, sy, origin.x - sx * origin.x, origin.y - sy * origin.y];
}

/** Rotate by `degrees` (clockwise on screen, since y points down) about `origin`. */
export function rotation(degrees: number, origin: Vec = { x: 0, y: 0 }): Matrix {
  const r = (degrees * Math.PI) / 180;
  const cos = Math.cos(r);
  const sin = Math.sin(r);
  return multiply(
    translation(origin.x, origin.y),
    multiply([cos, sin, -sin, cos, 0, 0], translation(-origin.x, -origin.y)),
  );
}

/** The matrix of a node transform: scale, then rotate, then translate (as in Rust). */
export function fromTransform(t: Transform): Matrix {
  const r = (t.rotation * Math.PI) / 180;
  const cos = Math.cos(r);
  const sin = Math.sin(r);
  return [t.scale_x * cos, t.scale_x * sin, -t.scale_y * sin, t.scale_y * cos, t.x, t.y];
}

/** Rounds away float noise so files and inputs stay tidy. */
function clean(v: number): number {
  const r = Math.round(v * 1e9) / 1e9;
  return Object.is(r, -0) ? 0 : r;
}

/**
 * Decomposes a matrix into a node transform. Exact for matrices built from
 * transforms; any skew (from non-uniform scaling of a rotated group) is lost.
 */
export function toTransform(m: Matrix): Transform {
  const scaleX = Math.hypot(m[0], m[1]);
  let rotation = (Math.atan2(m[1], m[0]) * 180) / Math.PI;
  if (rotation <= -180) rotation += 360;
  const scaleY = scaleX === 0 ? Math.hypot(m[2], m[3]) : (m[0] * m[3] - m[1] * m[2]) / scaleX;
  return {
    x: clean(m[4]),
    y: clean(m[5]),
    rotation: clean(rotation),
    scale_x: clean(scaleX),
    scale_y: clean(scaleY),
  };
}

export function toSvg(m: Matrix): string {
  return `matrix(${m.join(" ")})`;
}
