import { failure, invoke, type Game, type Pause, type Win } from "./api.js";
import { check, h, number, row, select, text, toast } from "./dom.js";
import type { App } from "./main.js";

/** Perfil desplegado, para conservarlo al redibujar. */
let open = -1;

const blank = (part: Partial<Game>): Partial<Game> => ({ ...part });

export function gamesPage(app: App): HTMLElement[] {
  const chooser = h("div");
  const add = async (part: Partial<Game>): Promise<void> => {
    open = app.config.games.length;
    // Lo que falta lo completa el núcleo con sus valores por defecto.
    await app.save((c) => { c.games.push(blank(part) as Game); }, true);
    await reload(app);
  };
  return [
    h("h2", {}, "Juegos y simuladores"),
    h("p", { className: "dim" }, "Cada perfil dice cómo se reconoce un juego, cómo se pausa y cómo se reanuda."),
    h("div", { className: "buttons" },
      h("button", { className: "primary", onclick: () => void pickShortcut().then((p) => void (p && add({ name: stem(p), launch_path: p }))) }, "Añadir juego o acceso directo…"),
      h("button", { onclick: () => void pickWindow(chooser, "¿Cuál es el juego?", (w) => add({ name: stem(w.exe), exe: w.exe })) }, "Añadir una ventana abierta")),
    chooser,
    ...app.config.games.map((g, i) => profile(app, g, i)),
    app.config.games.length === 0 ? h("p", { className: "card dim" }, "Todavía no hay juegos.") : h("span"),
  ];
}

async function reload(app: App): Promise<void> {
  try {
    app.config = (await invoke<{ config: App["config"] }>("get_config")).config;
    app.redraw();
  } catch (e) {
    toast(failure(e).error, true);
  }
}

const stem = (path: string): string => path.split(/[\\/]/).pop()!.replace(/\.[^.]+$/, "");
const pickShortcut = (): Promise<string | null> => invoke<string | null>("pick_game");

export async function pickWindow(at: HTMLElement, title: string, chosen: (w: Win) => unknown): Promise<void> {
  const all = await invoke<Win[]>("windows");
  at.replaceChildren(h("p", {}, title),
    h("div", { className: "list" }, ...all.map((w) =>
      h("button", { onclick: () => { at.replaceChildren(); void chosen(w); } },
        h("b", {}, w.exe), h("span", { className: "grow dim" }, w.title),
        h("span", { className: "dim" }, w.minimized ? "minimizada" : `${w.w}×${w.h}`),
        w.elevated && h("span", { className: "badge warn" }, "Administrador")))),
    h("button", { onclick: () => at.replaceChildren() }, "Cancelar"));
}

function profile(app: App, g: Game, i: number): HTMLElement {
  const f = (name: string): string => `games.${i}.${name}`;
  // Se busca por contenido: la lista pudo cambiar desde que se dibujó.
  const edit = (change: (g: Game) => void, redraw = false): Promise<boolean> =>
    app.save((c) => {
      const same = (o: Game | undefined): boolean => o?.launch_path === g.launch_path && o?.exe === g.exe && o?.name === g.name;
      const now = same(c.games[i]) ? c.games[i] : c.games.find(same);
      if (!now) throw { status: -1, error: "Este perfil ya no existe." };
      change(now);
      Object.assign(g, now);
    }, redraw);
  const chooser = h("div"), danger = h("div");
  const running = app.state?.game?.exe && app.state.game.exe.toLowerCase() === g.exe.toLowerCase();

  const pause = select(g.pause, [
    ["key", "Pulsar una tecla"], ["native", "Se pausa solo al salir"], ["none", "No pausar"], ["suspend", "Congelar el proceso (avanzado)"],
  ], (v) => {
    if (v !== "suspend") return void edit((o) => { o.pause = v as Pause; o.suspend_confirmed = false; }, true);
    // Hasta aceptar la advertencia no se guarda nada.
    void warnSuspend(g, danger, () => edit((o) => { o.pause = "suspend"; o.suspend_confirmed = true; }, true), () => { pause.value = g.pause; });
  });

  let armed = false;
  const remove = h("button", {
    className: "danger", onclick: () => {
      if (!armed) { armed = true; remove.textContent = "Pulsa otra vez para borrar"; return; }
      open = -1;
      void app.save((c) => { c.games = c.games.filter((o) => !(o.launch_path === g.launch_path && o.exe === g.exe && o.name === g.name)); }, true);
    },
  }, "Borrar perfil");

  const card = h("details", { className: "card", open: open === i, ontoggle: () => { if (card.open) open = i; else if (open === i) open = -1; } },
    h("summary", {}, g.name || g.exe || "Sin nombre", h("small", {}, running ? "abierto ahora" : g.exe || "aún no se conoce su ventana")),
    h("div", { className: "buttons" },
      h("button", {
        className: "primary", disabled: !g.launch_path,
        onclick: () => void invoke("launch", { path: g.launch_path }).then(() => toast("Abriendo…"), (e) => toast(failure(e).error, true)),
      }, "Abrir"),
      h("button", {
        onclick: () => void pickWindow(chooser, "Elige la ventana del juego de verdad. La anterior se ignorará desde ahora.", (w) => edit((o) => {
          // Lo enlazado hasta ahora era un lanzador o un actualizador.
          if (o.exe && o.exe.toLowerCase() !== w.exe.toLowerCase() && !o.ignore_exes.includes(o.exe)) o.ignore_exes.push(o.exe);
          o.ignore_exes = o.ignore_exes.filter((e) => e.toLowerCase() !== w.exe.toLowerCase());
          o.exe = w.exe;
          o.title_pattern = "";
        }, true)),
      }, "Volver a enlazar…"), remove),
    chooser,
    row(f("name"), "Nombre", "", text(g.name, (v) => void edit((o) => { o.name = v; }, true))),
    row(f("launch_path"), "Con qué se abre", "Programa, .lnk o .url de Steam o Epic.",
      h("div", { className: "unit" }, text(g.launch_path, (v) => void edit((o) => { o.launch_path = v; }, true)),
        h("button", { "aria-label": "Elegir archivo", onclick: () => void pickShortcut().then((p) => void (p && edit((o) => { o.launch_path = p; }, true))) }, "…"))),
    row(f("exe"), "Programa del juego", "El .exe dueño de la ventana. Se rellena solo al abrirlo.", text(g.exe, (v) => void edit((o) => { o.exe = v; }, true), "juego.exe")),
    row(f("title_pattern"), "Parte del título", "Opcional, si el programa abre varias ventanas.", text(g.title_pattern, (v) => void edit((o) => { o.title_pattern = v; }))),
    h("h3", {}, "Pausa"),
    row(f("pause"), "Cómo se pausa", "", pause), danger,
    g.pause === "key" && row(f("pause_key"), "Tecla de pausa", "Esc, P, F9, Space…", text(g.pause_key, (v) => void edit((o) => { o.pause_key = v; }))),
    g.pause === "key" && row(f("pause_delay_ms"), "Espera tras pausar", "", number(g.pause_delay_ms, "ms", 1, (v) => void edit((o) => { o.pause_delay_ms = v; }))),
    row(f("prewarn_ms"), "Aviso antes de volver", "Vacío: el general.", optional(g.prewarn_ms, (v) => void edit((o) => { o.prewarn_ms = v; }))),
    g.pause !== "suspend" && h("div", {},
      h("h3", {}, "Reanudar al volver"),
      row(f("resume_on_enter"), "Quitar la pausa automáticamente", "Solo si SwapSkreen pausó el juego al salir.", check(g.resume_on_enter, (v) => void edit((o) => { o.resume_on_enter = v; }, true))),
      g.resume_on_enter && row(f("resume_always"), "Enviar siempre", "También en el primer salto. Puede abrir el menú sin querer.", check(g.resume_always, (v) => void edit((o) => { o.resume_always = v; }))),
      g.resume_on_enter && row(f("resume_key"), "Tecla", "Vacía: la misma de pausa.", text(g.resume_key, (v) => void edit((o) => { o.resume_key = v; }), g.pause_key)),
      g.resume_on_enter && row(f("resume_delay_ms"), "Espera antes de enviarla", "", number(g.resume_delay_ms, "ms", 1, (v) => void edit((o) => { o.resume_delay_ms = v; })))),
    h("h3", {}, "Si abre antes otras ventanas"),
    row(f("ignore_exes"), "Programas que no son el juego", "Actualizadores y lanzadores, separados por comas.",
      text(g.ignore_exes.join(", "), (v) => void edit((o) => { o.ignore_exes = v.split(",").map((e) => e.trim()).filter(Boolean); }))),
    row(f("min_window_width"), "Ignorar ventanas más estrechas que", "Al buscar la del juego. Las consolas ya se ignoran cuando no se conoce el programa.",
      number(g.min_window_width, "px", 1, (v) => void edit((o) => { o.min_window_width = v; }))),
  );
  return card;
}

function optional(value: number | null | undefined, change: (v: number | null) => void): HTMLElement {
  const el = h("input", {
    type: "number", min: "0", step: "100", value: value == null ? "" : String(value), placeholder: "general",
    onchange: () => change(el.value === "" ? null : Math.max(0, Math.round(el.valueAsNumber))),
  });
  return h("div", { className: "unit" }, el, h("span", {}, "ms"));
}

async function warnSuspend(g: Game, at: HTMLElement, accept: () => unknown, cancel: () => void): Promise<void> {
  const found = await invoke<string | null>("anti_cheat", { exe: g.exe, launchPath: g.launch_path });
  const go = h("button", { className: "danger", disabled: true, onclick: () => void accept() }, "Activar para este juego");
  at.replaceChildren(h("div", { className: "warning" },
    h("b", {}, found ? `Este juego usa ${found}. No lo actives.` : "No lo uses en juegos con anti-cheat ni online"),
    h("p", {}, "Congelar detiene el proceso entero desde fuera. Un anti-cheat puede tomarlo por una trampa y expulsarte o sancionar tu cuenta. En una partida online te desconectará."),
    !found && h("p", { className: "dim" }, "No se ha detectado ninguno, pero eso no garantiza que no lo haya."),
    h("p", { className: "dim" }, "El juego se reanuda al volver a él, al cerrar SwapSkreen y también si SwapSkreen falla."),
    h("label", {}, check(false, (v) => { go.disabled = !v; }), "Lo entiendo y acepto el riesgo para este juego"),
    h("div", { className: "buttons" }, go, h("button", { onclick: () => { at.replaceChildren(); cancel(); } }, "Cancelar"))));
}
