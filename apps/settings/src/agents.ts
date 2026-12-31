import { failure, invoke, type Agent, type DesktopAgent } from "./api.js";
import { check, h, row, select, text, toast } from "./dom.js";
import { pickWindow } from "./games.js";
import type { App } from "./main.js";

const STATES: Record<string, string> = {
  idle: "En reposo", busy: "Trabajando", busy_provisional: "Sin confirmar", waiting_approval: "Pide permiso", done_unread: "Listo, sin leer",
};
const SOURCES: Record<string, string> = { "claude-code": "Claude Code", codex: "Codex" };

const DESKTOP: Record<string, string> = {
  "claude-chat": "Lee en su ventana si está respondiendo. Activa su modo de accesibilidad.",
  "chatgpt-chat": "Sus tareas ya llegan por los hooks de Codex: instálalos abajo.",
};

let list: HTMLElement | null = null;
let shown = "";

export function agentsPage(app: App): HTMLElement[] {
  list = h("div");
  shown = "";
  refreshAgents(app);
  return [
    h("h2", {}, "Agentes y hooks"),
    h("p", { className: "dim" }, "Todos los agentes en una sola lista, estén en una terminal o en una aplicación de escritorio."),
    list,
    h("h3", {}, "Otras ventanas"),
    h("p", { className: "dim" }, "Último recurso para chats en el navegador u otras aplicaciones. Supone que empieza a responder al enviar un mensaje escrito con el teclado, y que termina cuando la ventana deja de moverse 6 segundos. Puede equivocarse: úsalo solo si no hay otra forma."),
    ...generic(app),
    h("h3", {}, "Hooks"),
    h("p", { className: "dim" }, "Avisan a SwapSkreen de cuándo trabaja, termina o pide permiso un agente. Nunca envían tus prompts ni las respuestas. Se guarda una copia del archivo antes de cada cambio."),
    hookCard(app, "claude", "claude-code"), hookCard(app, "codex", "codex"),
  ];
}

function agentLine(a: Agent): HTMLElement {
  const warn = a.elevated ? "Es de administrador" : !a.located ? "Sin localizar" : !a.on_target ? "En otro monitor" : "";
  return h("div", { className: "card line" },
    h("span", { className: `dot ${a.state}` }),
    h("div", { className: "grow" }, a.label, h("small", {}, `${a.app ?? "ventana desconocida"} · por ${a.layer}`)),
    warn && h("span", { className: "badge warn" }, warn),
    h("span", { className: "badge" }, STATES[a.state] ?? a.state),
    h("button", {
      onclick: () => void invoke("command", { body: { command: "set_agent_enabled", agent: a.id, enabled: !a.enabled } })
        .catch((e) => toast(failure(e).error, true)),
    }, a.enabled ? "Ignorar" : "Tener en cuenta"));
}

/** Se llama en cada consulta; solo toca la página si algo ha cambiado. */
export function refreshAgents(app: App): void {
  if (!list?.isConnected && shown) return;
  const agents = app.state?.agents ?? [];
  const now = JSON.stringify([agents, app.config.desktop_agents]);
  if (now === shown || !list) return;
  shown = now;
  list.replaceChildren(
    agents.length === 0 ? h("p", { className: "card dim" }, "Ningún agente abierto. Aparecen con su próximo prompt.") : "",
    ...agents.map(agentLine),
    ...app.config.desktop_agents.filter((d) => d.detection !== "enter_visual").map((d) =>
      h("div", { className: "card line" }, h("span", { className: "dot" }),
        h("div", { className: "grow dim" }, d.name, h("small", {}, DESKTOP[d.id] ?? d.exe)),
        d.id === "claude-chat"
          ? h("label", { className: "line" }, "Seguir", check(d.enabled, (v) => void app.save((c) => {
              const mine = c.desktop_agents.find((o) => o.id === d.id);
              if (mine) mine.enabled = v;
            })))
          : h("span", { className: "badge" }, d.id === "chatgpt-chat" ? "Con los hooks de Codex" : "Sin lector para esta app"))));
}

function generic(app: App): HTMLElement[] {
  const chooser = h("div");
  const mine = app.config.desktop_agents.filter((d) => d.detection === "enter_visual");
  return [
    ...mine.map((d) => genericCard(app, d)),
    h("div", { className: "buttons" }, h("button", {
      onclick: () => void pickWindow(chooser, "¿Qué ventana quieres vigilar?", (w) => app.save((c) => {
        const id = `ventana-${Date.now().toString(36)}`;
        c.desktop_agents.push({
          id, name: w.exe.replace(/\.exe$/i, ""), exe: w.exe, section: "", detection: "enter_visual",
          title_pattern: "", ctrl_enter_sends: false, enabled: false,
        });
      }, true)),
    }, "Añadir ventana…")),
    chooser,
  ];
}

function genericCard(app: App, d: DesktopAgent): HTMLElement {
  const i = app.config.desktop_agents.indexOf(d);
  const edit = (change: (d: DesktopAgent) => void, redraw = false): void => void app.save((c) => {
    const now = c.desktop_agents.find((o) => o.id === d.id);
    if (!now) throw { status: -1, error: "Esta ventana ya no está en la lista." };
    change(now);
  }, redraw);
  const f = (name: string): string => `desktop_agents.${i}.${name}`;
  return h("div", { className: "card" },
    row(f("enabled"), d.name, d.exe, h("label", { className: "line" }, check(d.enabled, (v) => edit((o) => { o.enabled = v; })), "Vigilar")),
    row(f("name"), "Nombre", "", text(d.name, (v) => edit((o) => { o.name = v; }, true))),
    row(f("title_pattern"), "Parte del título", "Obligatorio en navegadores: solo vale la pestaña que lo muestra.", text(d.title_pattern, (v) => edit((o) => { o.title_pattern = v; }))),
    row(f("ctrl_enter_sends"), "Se envía con", "La otra combinación, y Mayús+Intro, se toman como línea nueva.", select(String(d.ctrl_enter_sends), [["false", "Intro"], ["true", "Ctrl+Intro"]], (v) => edit((o) => { o.ctrl_enter_sends = v === "true"; }))),
    h("div", { className: "buttons" }, h("button", { className: "danger", onclick: () => void app.save((c) => { c.desktop_agents = c.desktop_agents.filter((o) => o.id !== d.id); }, true) }, "Quitar")));
}

function hookCard(app: App, id: string, source: string): HTMLElement {
  const badge = h("span", { className: "badge" }, "Comprobando…");
  const body = h("div");
  const card = h("div", { className: "card" },
    h("div", { className: "line" }, h("b", { className: "grow" }, SOURCES[source]!), badge), body);

  const run = async (action: string): Promise<string | null> => {
    try {
      return await invoke<string>("hooks", { action, source: id });
    } catch (e) {
      toast(failure(e).error, true);
      return null;
    }
  };

  const refresh = async (): Promise<void> => {
    const [diff, undo] = [await run("diff"), await run("diff-uninstall")];
    if (diff === null || undo === null) {
      badge.textContent = "No se puede comprobar";
      return;
    }
    const nothing = (t: string): boolean => t.includes("nada que cambiar");
    const installed = nothing(diff), present = !nothing(undo);
    badge.textContent = installed ? "Instalados" : present ? "Hay que actualizarlos" : "Sin instalar";
    badge.className = installed ? "badge on" : "badge warn";
    const preview = h("div");
    const propose = (what: string, text: string, action: string): void => {
      preview.replaceChildren(h("p", {}, what), h("pre", { tabIndex: 0 }, text.split("\n\nNo se ha modificado")[0]!),
        h("div", { className: "buttons" },
          h("button", {
            className: "primary", onclick: async () => {
              const out = await run(action);
              if (out === null) return;
              toast(action === "install" ? "Hooks instalados" : "Hooks retirados");
              await refresh();
              body.append(h("pre", { tabIndex: 0 }, out));
            },
          }, "Aplicar"),
          h("button", { onclick: () => preview.replaceChildren() }, "Cancelar")));
    };
    const seen = app.state?.sources[source];
    body.replaceChildren(
      source === "codex" && present
        ? h("p", { className: seen ? "dim" : "note" }, seen
            ? "Codex ya ha enviado avisos: están aprobados."
            : "Codex ignora los hooks hasta que los apruebas: ábrelo, escribe /hooks y acepta los de SwapSkreen. Todavía no ha llegado ningún aviso desde que se abrió SwapSkreen.")
        : h("p", { className: "dim" }, seen ? `Último aviso a las ${new Date(seen).toLocaleTimeString("es")}.` : "Sin avisos desde que se abrió SwapSkreen."),
      h("div", { className: "buttons" },
        !installed && h("button", { className: "primary", onclick: () => propose("Se añadirá esto:", diff, "install") }, present ? "Actualizar…" : "Instalar…"),
        present && h("button", { onclick: () => propose("Se quitará esto y nada más:", undo, "uninstall") }, "Desinstalar…")),
      preview);
  };
  void refresh();
  return card;
}
