import { failure, invoke, save, type Config, type State } from "./api.js";
import { h, toast } from "./dom.js";
import { monitorsPage } from "./monitors.js";
import { agentsPage, refreshAgents } from "./agents.js";
import { gamesPage } from "./games.js";
import { flowPage } from "./flow.js";

export interface App {
  config: Config;
  state: State | null;
  /** Guarda un cambio. `redraw` vuelve a dibujar la sección cuando cambia lo que se muestra. */
  save(change: (c: Config) => void, redraw?: boolean): Promise<boolean>;
  redraw(): void;
}

const PAGES = [
  ["Monitores y HUD", monitorsPage],
  ["Agentes y hooks", agentsPage],
  ["Juegos", gamesPage],
  ["Flujo, atajos y sonido", flowPage],
] as const;

const page = document.getElementById("page")!;
const status = document.getElementById("status")!;
let current = 0;
let online = false;

function showProblem(field: string | undefined, error: string): void {
  page.querySelectorAll(".row > .problem").forEach((p) => p.remove());
  const at = field && page.querySelector(`[data-field="${CSS.escape(field)}"]`);
  if (at) at.append(h("div", { className: "problem" }, error));
  toast(error, true);
}

const app: App = {
  config: undefined as unknown as Config,
  state: null,
  async save(change, redraw = false) {
    try {
      app.config = await save(change);
      // Un valor rechazado antes no debe seguir en pantalla como si valiera.
      const stale = page.querySelector(".row > .problem") !== null;
      toast("Guardado y aplicado");
      if (redraw || stale) app.redraw();
      return true;
    } catch (e) {
      const f = failure(e);
      if (f.status === 0) offline();
      else showProblem(f.field, f.error);
      return false;
    }
  },
  redraw() {
    const top = page.scrollTop;
    page.replaceChildren(...PAGES[current]![1](app));
    page.scrollTop = top;
    tabs();
  },
};

function tabs(): void {
  document.getElementById("tabs")!.replaceChildren(...PAGES.map(([name], i) =>
    h("button", {
      role: "tab", "aria-selected": String(i === current), disabled: !online,
      onclick: () => { current = i; page.scrollTop = 0; app.redraw(); },
    }, name)));
}

function offline(): void {
  online = false;
  status.textContent = "SwapSkreen está cerrado";
  tabs();
  page.replaceChildren(
    h("h2", {}, "SwapSkreen no está en marcha"),
    h("p", { className: "dim" }, "Los ajustes se aplican al momento en la aplicación, así que tiene que estar abierta."),
    h("button", { className: "primary", onclick: () => void invoke("start_core").catch((e) => toast(failure(e).error, true)) }, "Abrir SwapSkreen"),
  );
}

async function connect(): Promise<void> {
  try {
    app.config = (await invoke<{ config: Config }>("get_config")).config;
    online = true;
    app.redraw();
  } catch (e) {
    const f = failure(e);
    if (f.status === 0) return offline();
    page.replaceChildren(h("h2", {}, "No se pueden leer los ajustes"), h("p", { className: "problem" }, f.error),
      h("p", { className: "dim" }, "Corrige config.toml a mano; el panel no lo sobrescribe."));
  }
}

async function poll(): Promise<void> {
  if (!document.hidden) {
    try {
      app.state = (await invoke<{ state: State | null }>("get_state")).state;
      const s = app.state;
      const game = s?.game ? `Juego: ${s.game.name || s.game.exe}${s.game.frozen ? " (congelado)" : ""}` : "Sin juego abierto";
      status.textContent = `${s?.enabled === false ? "En pausa" : "Activo"} · ${game}`;
      if (!online) await connect();
      else refreshAgents(app);
    } catch {
      if (online) offline();
    }
  }
  setTimeout(() => void poll(), 1500);
}

void connect().then(poll);
