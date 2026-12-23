import type { AlignmentResult } from "../generated/AlignmentResult";
import type { Capabilities } from "../generated/Capabilities";
import type { CutJob } from "../generated/CutJob";
import type { DeviceEvent } from "../generated/DeviceEvent";
import type { DeviceStatus } from "../generated/DeviceStatus";
import type { JobFinished } from "../generated/JobFinished";
import type { JobStage } from "../generated/JobStage";
import type { Point } from "../generated/Point";
import type { Prompt } from "../generated/Prompt";
import type { Session } from "../generated/Session";
import type { DeviceBackend, DeviceListeners } from "./backend";

/**
 * A stand-in device for the browser preview, which has no Rust backend. It
 * mimics the Rust simulator (`latticecut-sim`) closely enough to exercise the
 * cut view: prompts, timed motion, position and progress, or busy-only
 * feedback. The desktop app always uses the real device manager.
 */

const FEEDBACK = ["Position and progress", "Busy only"];
const SPEED = ["Real time", "10× faster"];
const STEP_MS = 50;

class Aborted extends Error {}

const listeners = new Set<DeviceListeners>();
let session: Session | null = null;
let confirmWaiter: (() => void) | null = null;
let aborted = false;
let running = false;
let speedUp = 1;

function emit(e: DeviceEvent) {
  for (const l of listeners) l.event(e);
}

function update(change: Partial<DeviceStatus>) {
  if (!session) return;
  session = { ...session, status: { ...session.status, ...change } };
  emit({ type: "status", data: session.status });
}

const stage = (s: JobStage) => emit({ type: "stage", data: s });

async function sleep(ms: number) {
  if (aborted) throw new Aborted();
  await new Promise((r) => setTimeout(r, ms / speedUp));
  if (aborted) throw new Aborted();
}

async function ask(prompt: Prompt) {
  stage({ stage: "waiting", prompt });
  await new Promise<void>((resolve, reject) => {
    confirmWaiter = resolve;
    const check = setInterval(() => {
      if (aborted) {
        clearInterval(check);
        reject(new Aborted());
      } else if (confirmWaiter !== resolve) clearInterval(check);
    }, 50);
  });
}

const dist = (a: Point, b: Point) => Math.hypot(a.x - b.x, a.y - b.y);

async function run(job: CutJob, caps: Capabilities) {
  const pos = caps.reports_position;
  const prog = caps.reports_progress;
  stage({ stage: "preparing" });
  await ask({ kind: "load_material" });
  update({ material: "loading" });
  await sleep(1500);
  stage({ stage: "measuring" });
  update({ material: "measuring" });
  await sleep(1500);
  update({ material: "loaded" });
  await ask({ kind: "press_start" });

  let head: Point = { x: 0, y: 0 };
  let alignment: AlignmentResult | undefined;
  if (job.alignment) {
    // Every line is printed 0.02" right of and 0.01" above where it should be.
    const offset = { x: 0.02, y: -0.01 };
    const marks = job.alignment.marks;
    const results: AlignmentResult["marks"] = [];
    for (const [i, mark] of marks.entries()) {
      stage({ stage: "aligning", mark: i, marks: marks.length });
      for (const scan of [...mark.x_scans, ...mark.y_scans]) {
        await sleep((dist(head, scan.start) / 10) * 1000 + 300);
        head = scan.end;
        if (pos) update({ position: head });
      }
      results.push({
        name: mark.name,
        expected: mark.expected,
        found: { x: mark.expected.x + offset.x, y: mark.expected.y + offset.y },
      });
    }
    alignment = { marks: results, error: offset, applied: [1, 0, offset.x, 0, 1, offset.y] };
    // Cut where the print is.
    job = {
      ...job,
      passes: job.passes.map((p) => ({
        ...p,
        paths: p.paths.map((path) => path.map((q) => ({ x: q.x + offset.x, y: q.y + offset.y }))),
      })),
    };
  }

  const runs = job.passes.flatMap((pass, i) => pass.paths.map((path) => ({ pass: i, tool: pass.tool, path })));
  const total = runs.reduce((s, r) => s + r.path.slice(1).reduce((a, p, i) => a + dist(r.path[i], p), 0), 0);
  let done = 0;
  update({ motion: "busy", progress: prog ? 0 : null });
  for (const [i, r] of runs.entries()) {
    update({ tool: r.tool });
    stage({
      stage: "running",
      pass: r.pass,
      passes: job.passes.length,
      progress: prog ? done / total : null,
      path: prog ? i : null,
    });
    await sleep((dist(head, r.path[0]) / 10) * 1000);
    head = r.path[0];
    if (pos) update({ position: head });
    for (let k = 1; k < r.path.length; k++) {
      const len = dist(r.path[k - 1], r.path[k]);
      // 4 in/s, stepped so the position moves visibly along long segments.
      const steps = Math.max(1, Math.ceil(((len / 4) * 1000) / STEP_MS));
      for (let s = 1; s <= steps; s++) {
        await sleep(((len / 4) * 1000) / steps);
        const t = s / steps;
        head = {
          x: r.path[k - 1].x + (r.path[k].x - r.path[k - 1].x) * t,
          y: r.path[k - 1].y + (r.path[k].y - r.path[k - 1].y) * t,
        };
        if (pos) update({ position: head });
      }
      done += len;
      if (prog) {
        update({ progress: done / total });
        stage({ stage: "running", pass: r.pass, passes: job.passes.length, progress: done / total, path: i });
      }
    }
  }
  update({ motion: "idle" });
  await ask({ kind: "unload_material" });
  stage({ stage: "unloading" });
  update({ material: "unloading" });
  await sleep(1500);
  update({ material: "empty", progress: null, position: pos ? { x: 0, y: 0 } : null });
  return { total, alignment };
}

export const previewBackend: DeviceBackend = {
  preview: true,
  async listDrivers() {
    return [
      {
        id: "sim",
        name: "Simulator (browser preview)",
        params: [
          {
            key: "feedback",
            label: "Feedback",
            kind: { type: "choice", options: FEEDBACK },
            required: false,
            help: null,
            shown_when: null,
          },
          {
            key: "speed",
            label: "Speed",
            kind: { type: "choice", options: SPEED },
            required: false,
            help: null,
            shown_when: null,
          },
        ],
      },
    ];
  },
  async discover() {
    return { devices: [{ driver: "sim", id: "sim-0", label: "Simulated cutter" }], errors: [] };
  },
  async session() {
    return session;
  },
  async connect(info, params) {
    const busyOnly = params.feedback === FEEDBACK[1];
    speedUp = params.speed === SPEED[1] ? 10 : 1;
    session = {
      info,
      capabilities: {
        mat_sizes: [
          { width: 12, height: 12 },
          { width: 12, height: 24 },
        ],
        tool_slots: [
          { name: "Slot 1", kinds: ["pen", "scorer"] },
          { name: "Slot 2", kinds: ["blade", "scorer"] },
        ],
        force_range: [10, 1500],
        loads_material: true,
        has_start_button: false,
        reports_position: !busyOnly,
        reports_progress: !busyOnly,
        scans: true,
      },
      status: {
        connection: "connected",
        material: "empty",
        motion: "idle",
        tool: null,
        progress: null,
        position: busyOnly ? null : { x: 0, y: 0 },
        error: null,
        indicators: [
          { label: "Start", state: "off" },
          { label: "Power", state: "on" },
        ],
      },
    };
    for (const l of listeners) l.session(session);
    return session;
  },
  async disconnect() {
    if (running) throw new Error("abort the running job before disconnecting");
    session = null;
    for (const l of listeners) l.session(null);
  },
  async startJob(job) {
    if (!session) throw new Error("device is not connected");
    if (running) throw new Error("a job is already running");
    running = true;
    aborted = false;
    const caps = session.capabilities;
    void (async () => {
      let finished: JobFinished;
      const started = performance.now();
      try {
        const { total, alignment } = await run(job, caps);
        stage({ stage: "done" });
        finished = {
          outcome: "done",
          report: {
            passes: job.passes.length,
            path_length: total,
            elapsed_secs: (performance.now() - started) / 1000,
            alignment,
          },
        };
      } catch (e) {
        if (e instanceof Aborted) {
          stage({ stage: "aborted" });
          finished = { outcome: "aborted" };
        } else {
          const message = e instanceof Error ? e.message : String(e);
          stage({ stage: "failed", message });
          finished = { outcome: "failed", message };
        }
      }
      update({ motion: "idle", progress: null });
      running = false;
      confirmWaiter = null;
      for (const l of listeners) l.finished(finished);
    })();
  },
  async confirm() {
    const w = confirmWaiter;
    confirmWaiter = null;
    w?.();
  },
  async abort() {
    aborted = true;
  },
  async listen(l) {
    listeners.add(l);
    return () => listeners.delete(l);
  },
};
