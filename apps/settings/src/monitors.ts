import { invoke, type Monitor } from "./api.js";
import { check, h, row, select } from "./dom.js";
import type { App } from "./main.js";

export function monitorsPage(app: App): HTMLElement[] {
  const map = h("div", { id: "map" });
  const rest = h("div");
  void invoke<Monitor[]>("monitors").then((all) => draw(app, all, map, rest));
  return [
    h("h2", {}, "Monitores y HUD"),
    h("p", { className: "dim" }, "Los cambios de ventana ocurren solo en el monitor objetivo. El HUD puede estar en cualquiera."),
    map, rest,
  ];
}

const name = (m: Monitor): string => `Monitor ${m.number}${m.primary ? " (principal)" : ""}`;

function draw(app: App, all: Monitor[], map: HTMLElement, rest: HTMLElement): void {
  const { general, hud } = app.config;
  const target = all.find((m) => m.id === general.target_monitor) ?? all.find((m) => m.primary);
  const home = all.find((m) => m.id === hud.monitor) ?? target;
  if (!target || !home) return;

  // Posición real: un monitor a la izquierda del principal tiene X negativa.
  const left = Math.min(...all.map((m) => m.x)), top = Math.min(...all.map((m) => m.y));
  const w = Math.max(...all.map((m) => m.x + m.w)) - left, tall = Math.max(...all.map((m) => m.y + m.h)) - top;
  const scale = Math.min((map.clientWidth - 40) / w, (map.clientHeight - 30) / tall);
  const padX = (map.clientWidth - w * scale) / 2, padY = (map.clientHeight - tall * scale) / 2;
  map.replaceChildren(...all.map((m) => {
    const el = h("div", { className: m === target ? "monitor target" : "monitor" },
      h("b", {}, String(m.number)),
      h("span", { className: "dim" }, `${m.w}×${m.h} en (${m.x}, ${m.y})`),
      h("div", { className: "badges" },
        m === target && h("span", { className: "badge on" }, "Agentes y juego"),
        m === home && h("span", { className: "badge" }, "HUD")));
    el.style.left = `${padX + (m.x - left) * scale + 3}px`;
    el.style.top = `${padY + (m.y - top) * scale + 3}px`;
    el.style.width = `${m.w * scale - 6}px`;
    el.style.height = `${m.h * scale - 6}px`;
    return el;
  }));

  const options = all.map((m): [string, string] => [m.id, name(m)]);
  const lost = (id: string): [string, string][] =>
    id && !all.some((m) => m.id === id) ? [[id, "Monitor desconectado"]] : [];
  const others = all.filter((m) => m !== target).map((m): [string, string] => [m.id, name(m)]);
  const apart = home !== target;
  rest.replaceChildren(
    row("general.target_monitor", "Monitor objetivo", "Donde trabajas con los agentes y juegas.",
      select(general.target_monitor || target.id, [...options, ...lost(general.target_monitor)],
        (v) => void app.save((c) => { c.general.target_monitor = v; }, true))),
    h("h3", {}, "HUD"),
    row("hud.monitor", "Dónde vive", "También puedes arrastrarlo: se pega a los bordes de cualquier monitor.",
      select(hud.monitor || home.id, [...options, ...lost(hud.monitor)],
        (v) => void app.save((c) => { c.hud.monitor = v; }, true))),
    apart
      ? h("p", { className: "note" }, "Como está fuera del monitor objetivo, se queda donde está mientras juegas.")
      : h("div", {},
          row("hud.in_game", "Mientras juegas", "Una ventana encima del juego puede restar fluidez.",
            select(hud.in_game, [["hidden", "Oculto"], ["secondary", "Aparcado en otro monitor"]],
              (v) => void app.save((c) => { c.hud.in_game = v; }, true))),
          hud.in_game === "secondary" && row("hud.secondary_monitor", "Monitor donde aparcarlo", "Solo informa: los clics lo atraviesan.",
            select(hud.secondary_monitor, [["", "El primero disponible"], ...others, ...lost(hud.secondary_monitor)],
              (v) => void app.save((c) => { c.hud.secondary_monitor = v; }))),
          hud.in_game === "secondary" && row("hud.secondary_corner", "Esquina", "",
            select(hud.secondary_corner, [["top-left", "Arriba a la izquierda"], ["top-right", "Arriba a la derecha"],
              ["bottom-left", "Abajo a la izquierda"], ["bottom-right", "Abajo a la derecha"]],
              (v) => void app.save((c) => { c.hud.secondary_corner = v; })))),
    row("hud.collapsed", "Plegado", "Solo los puntos de estado.",
      check(hud.collapsed, (v) => void app.save((c) => { c.hud.collapsed = v; }))),
    row("hud.task_titles", "Mostrar en qué trabaja cada agente", "Usa el título de su ventana o el principio de tu último mensaje, como mucho 36 letras. Se queda en la memoria de este equipo. Apagado, solo se ve la carpeta del proyecto.",
      check(hud.task_titles, (v) => void app.save((c) => { c.hud.task_titles = v; }))),
    row("hud.opacity", "Opacidad", "", opacity(app)),
    h("p", { className: "dim" }, "El aviso antes de volver sale siempre en el monitor objetivo, porque es donde miras al jugar."),
  );
}

function opacity(app: App): HTMLElement {
  const out = h("span", {}, `${app.config.hud.opacity} %`);
  const el = h("input", {
    type: "range", min: "30", max: "100", value: String(app.config.hud.opacity),
    oninput: () => { out.textContent = `${el.value} %`; },
    onchange: () => void app.save((c) => { c.hud.opacity = el.valueAsNumber; }),
  });
  return h("div", { className: "unit" }, el, out);
}
