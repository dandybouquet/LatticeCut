import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { inTauri } from "../bridge";
import type { CutJob } from "../generated/CutJob";
import type { DeviceEvent } from "../generated/DeviceEvent";
import type { DeviceInfo } from "../generated/DeviceInfo";
import type { Discovery } from "../generated/Discovery";
import type { DriverInfo } from "../generated/DriverInfo";
import type { JobFinished } from "../generated/JobFinished";
import type { Session } from "../generated/Session";
import { previewBackend } from "./previewSim";

export type ParamValues = Record<string, string>;

export interface DeviceListeners {
  event(e: DeviceEvent): void;
  session(s: Session | null): void;
  finished(f: JobFinished): void;
}

/**
 * Talks to devices: the Rust device manager in the desktop app, or an
 * in-page simulator in the browser preview.
 */
export interface DeviceBackend {
  /** True for the browser preview's simulator. */
  readonly preview: boolean;
  listDrivers(): Promise<DriverInfo[]>;
  discover(): Promise<Discovery>;
  session(): Promise<Session | null>;
  connect(info: DeviceInfo, params: ParamValues): Promise<Session>;
  disconnect(): Promise<void>;
  startJob(job: CutJob): Promise<void>;
  confirm(): Promise<void>;
  abort(): Promise<void>;
  /** Subscribes to device events; resolves to an unsubscribe function. */
  listen(listeners: DeviceListeners): Promise<() => void>;
}

const tauriBackend: DeviceBackend = {
  preview: false,
  listDrivers: () => invoke("list_drivers"),
  discover: () => invoke("discover_devices"),
  session: () => invoke("device_session"),
  connect: (info, params) => invoke("connect_device", { info, params }),
  disconnect: () => invoke("disconnect_device"),
  startJob: (job) => invoke("start_job", { job }),
  confirm: () => invoke("confirm_prompt"),
  abort: () => invoke("abort_job"),
  async listen(l) {
    const offs = await Promise.all([
      listen<DeviceEvent>("device://event", (e) => l.event(e.payload)),
      listen<Session | null>("device://session", (e) => l.session(e.payload)),
      listen<JobFinished>("device://job-finished", (e) => l.finished(e.payload)),
    ]);
    return () => {
      for (const off of offs) off();
    };
  },
};

export const deviceBackend: DeviceBackend = inTauri ? tauriBackend : previewBackend;
