/** Puente con la parte Rust del panel. La página nunca ve el token ni la red. */
export type Pause = "key" | "native" | "none" | "suspend";

export interface Game {
  name: string; exe: string; title_pattern: string; pause: Pause; pause_key: string; pause_delay_ms: number;
  suspend_confirmed: boolean; prewarn_ms?: number | null; resume_on_enter: boolean; resume_always: boolean;
  resume_key: string; resume_delay_ms: number; ignore_exes: string[]; min_window_width: number;
  launch_path: string; last_played: number;
}

export interface Config {
  version: number;
  general: { target_monitor: string; sound: boolean; launcher_on_start: boolean; dev_apps: string[] };
  automation: {
    mode: string; grace_ms: number; reevaluate_after_idle_ms: number; visible_read_ms: number; user_active_ms: number;
    return_policy: string; approval_always_interrupts: boolean; prewarn_ms: number; postpone_ms: number;
  };
  hotkeys: Record<string, string>;
  hud: {
    monitor: string; in_game: string; secondary_monitor: string; secondary_corner: string;
    opacity: number; collapsed: boolean; task_titles: boolean; x: number; y: number;
  };
  games: Game[];
  desktop_agents: DesktopAgent[];
}

export interface DesktopAgent {
  id: string; name: string; exe: string; section: string; detection: string; title_pattern: string; ctrl_enter_sends: boolean; enabled: boolean;
}

export interface Monitor { number: number; id: string; primary: boolean; x: number; y: number; w: number; h: number }
export interface Win { exe: string; title: string; w: number; h: number; minimized: boolean; elevated: boolean }

export interface Agent {
  id: string; label: string; app: string | null; source: string | null; state: string; enabled: boolean;
  located: boolean; on_target: boolean; elevated: boolean; layer: string;
}

export interface State {
  enabled: boolean;
  agents: Agent[];
  sources: Record<string, number>;
  game: { name: string; exe: string; blocked: boolean; frozen: boolean } | null;
}

/** `status` 0: SwapSkreen cerrado. `field`: ajuste que hay que corregir. */
export interface Failure { status: number; error: string; field?: string }

declare global {
  interface Window { __TAURI__: { core: { invoke<T>(name: string, args?: object): Promise<T> } } }
}

export const invoke = <T>(name: string, args?: object): Promise<T> => window.__TAURI__.core.invoke<T>(name, args);

export function failure(e: unknown): Failure {
  if (typeof e === "object" && e !== null && "error" in e) return e as Failure;
  return { status: -1, error: String(e) };
}

let queue: Promise<unknown> = Promise.resolve();

/**
 * Aplica un cambio sobre la configuración más reciente. Si algo la tocó entretanto
 * (el HUD al moverse, o tú a mano), vuelve a leerla y repite solo este cambio.
 */
export function save(change: (c: Config) => void): Promise<Config> {
  const job = queue.then(async () => {
    for (let attempt = 0; ; attempt++) {
      const { rev, config } = await invoke<{ rev: string; config: Config }>("get_config");
      change(config);
      try {
        await invoke("put_config", { rev, config });
        return config;
      } catch (e) {
        if (failure(e).status !== 409 || attempt === 3) throw e;
      }
    }
  });
  queue = job.catch(() => undefined);
  return job;
}
