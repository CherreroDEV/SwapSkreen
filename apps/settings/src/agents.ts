import { failure, invoke, type Agent } from "./api.js";
import { check, h, toast } from "./dom.js";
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
    ...app.config.desktop_agents.map((d) =>
      h("div", { className: "card line" }, h("span", { className: "dot" }),
        h("div", { className: "grow dim" }, d.name, h("small", {}, DESKTOP[d.id] ?? d.exe)),
        d.id === "claude-chat"
          ? h("label", { className: "line" }, "Seguir", check(d.enabled, (v) => void app.save((c) => {
              const mine = c.desktop_agents.find((o) => o.id === d.id);
              if (mine) mine.enabled = v;
            })))
          : h("span", { className: "badge" }, d.id === "chatgpt-chat" ? "Con los hooks de Codex" : "Sin lector para esta app"))));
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
