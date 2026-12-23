import { defineStore } from "pinia";
import { computed, ref, shallowRef } from "vue";
import { appLog } from "../bridge";
import { deviceBackend, type ParamValues } from "../device/backend";
import type { AlignmentResult } from "../generated/AlignmentResult";
import type { CutJob } from "../generated/CutJob";
import type { DeviceInfo } from "../generated/DeviceInfo";
import type { DriverInfo } from "../generated/DriverInfo";
import type { JobFinished } from "../generated/JobFinished";
import type { JobStage } from "../generated/JobStage";
import type { LogEntry } from "../generated/LogEntry";
import type { Project } from "../generated/Project";
import type { Session } from "../generated/Session";
import { useDocument } from "./document";
import { useNotices } from "./notices";

const LOG_LIMIT = 200;

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** The running (or last) job and which mat it is for. */
export interface ActiveJob {
  layoutId: string;
  matId: string;
  matName: string;
  job: CutJob;
}

/** Connection, status and job state of the cutting device. */
export const useDevice = defineStore("device", () => {
  const doc = useDocument();
  const notices = useNotices();

  const drivers = shallowRef<DriverInfo[]>([]);
  const devices = shallowRef<DeviceInfo[]>([]);
  const session = shallowRef<Session | null>(null);
  const stage = shallowRef<JobStage | null>(null);
  const active = shallowRef<ActiveJob | null>(null);
  /** Where the last finished job found its print alignment marks. */
  const lastAlignment = shallowRef<AlignmentResult | null>(null);
  const running = ref(false);
  const busy = ref(false);
  const log = shallowRef<(LogEntry & { time: number })[]>([]);
  let started = false;

  const connected = computed(() => session.value?.status.connection === "connected");
  const preview = deviceBackend.preview;

  function pushLog(entry: LogEntry) {
    log.value = [...log.value, { ...entry, time: Date.now() }].slice(-LOG_LIMIT);
  }

  /** Marks the mat as cut when its job finishes. */
  function onFinished(f: JobFinished) {
    running.value = false;
    lastAlignment.value = f.outcome === "done" ? (f.report.alignment ?? null) : null;
    const job = active.value;
    if (f.outcome === "done" && job) {
      doc.mutate(`Mark ${job.matName} as cut`, (d: Project) => {
        const mat = d.layouts.find((l) => l.id === job.layoutId)?.mats.find((m) => m.id === job.matId);
        if (mat) mat.completed = true;
      });
      notices.info(`${job.matName} is done.`);
      // Move on to the next mat that hasn't been cut.
      const layout = doc.project.layouts.find((l) => l.id === job.layoutId);
      const next = layout?.mats.find((m) => !m.completed);
      if (next && doc.activeLayoutId === job.layoutId) doc.setActiveMat(next.id);
    } else if (f.outcome === "aborted") {
      notices.info("Job aborted.");
    } else if (f.outcome === "failed") {
      notices.error(`Job failed: ${f.message}`);
    }
  }

  /** Loads drivers and the current session, and starts listening. Safe to call repeatedly. */
  async function init() {
    if (started) return;
    started = true;
    await deviceBackend.listen({
      event(e) {
        if (e.type === "status" && session.value) session.value = { ...session.value, status: e.data };
        else if (e.type === "stage") stage.value = e.data;
        else if (e.type === "log") pushLog(e.data);
      },
      session(s) {
        session.value = s;
        if (!s) stage.value = null;
      },
      finished: onFinished,
    });
    try {
      [drivers.value, session.value] = await Promise.all([deviceBackend.listDrivers(), deviceBackend.session()]);
      await refresh();
    } catch (e) {
      notices.error(`Couldn't load devices: ${message(e)}`);
    }
  }

  async function refresh() {
    try {
      const found = await deviceBackend.discover();
      devices.value = found.devices;
      for (const err of found.errors) pushLog({ level: "warn", message: err });
    } catch (e) {
      notices.error(`Couldn't search for devices: ${message(e)}`);
    }
  }

  async function guarded<T>(what: string, fn: () => Promise<T>): Promise<T | undefined> {
    busy.value = true;
    try {
      return await fn();
    } catch (e) {
      notices.error(`${what}: ${message(e)}`);
      return undefined;
    } finally {
      busy.value = false;
    }
  }

  async function connect(info: DeviceInfo, params: ParamValues) {
    const s = await guarded("Couldn't connect", () => deviceBackend.connect(info, params));
    if (s) {
      session.value = s;
      stage.value = null;
      pushLog({ level: "info", message: `Connected to ${s.info.label}` });
    }
  }

  async function disconnect() {
    await guarded("Couldn't disconnect", async () => {
      await deviceBackend.disconnect();
      session.value = null;
      stage.value = null;
    });
  }

  /** Starts cutting `job` for a mat. */
  async function cut(job: CutJob, layoutId: string, matId: string, matName: string) {
    appLog(`starting cut of ${matName}`);
    active.value = { job, layoutId, matId, matName };
    stage.value = null;
    lastAlignment.value = null;
    running.value = true;
    const ok = await guarded("Couldn't start", async () => {
      await deviceBackend.startJob(job);
      return true;
    });
    if (!ok) running.value = false;
  }

  const confirm = () => guarded("Couldn't continue", () => deviceBackend.confirm());
  const abort = () => guarded("Couldn't abort", () => deviceBackend.abort());

  return {
    drivers,
    devices,
    session,
    stage,
    active,
    lastAlignment,
    running,
    busy,
    log,
    connected,
    preview,
    init,
    refresh,
    connect,
    disconnect,
    cut,
    confirm,
    abort,
  };
});
