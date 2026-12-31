import { failure, invoke, type Config } from "./api.js";
import { check, h, number, row, select, toast } from "./dom.js";
import type { App } from "./main.js";

const HOTKEYS: [string, string][] = [
  ["force_game", "Ir al juego"], ["next_ready", "Ir al siguiente agente listo"], ["mark_read", "Marcar como leídos"],
  ["postpone_return", "Posponer el regreso"], ["return_no_pause", "Volver sin pausar"], ["toggle_automation", "Pausar o activar"],
];

export function flowPage(app: App): HTMLElement[] {
  const a = app.config.automation;
  const set = (change: (a: Config["automation"]) => void): void => void app.save((c) => change(c.automation));
  return [
    h("h2", {}, "Flujo, atajos y sonido"),
    h("h3", {}, "Ir al juego"),
    row("automation.mode", "Cuándo saltar", "Adaptativo espera a que dejes de preparar agentes.", select(a.mode, [
      ["adaptive", "Adaptativo"], ["all", "Cuando todos trabajen"], ["immediate", "Inmediato: el agente activo"],
    ], (v) => set((a) => { a.mode = v; }))),
    row("automation.grace_ms", "Cuenta atrás", "De 0,5 a 10 segundos.", number(a.grace_ms, "s", 1000, (v) => set((a) => { a.grace_ms = v; }))),
    row("automation.reevaluate_after_idle_ms", "Volver a intentarlo", "Tiempo sin actividad tras posponer el salto.", number(a.reevaluate_after_idle_ms, "s", 1000, (v) => set((a) => { a.reevaluate_after_idle_ms = v; }))),
    row("automation.visible_read_ms", "Dar por leído", "Tiempo con la respuesta a la vista. Solo cuenta si estás activo.", number(a.visible_read_ms, "s", 1000, (v) => set((a) => { a.visible_read_ms = v; }))),
    h("h3", {}, "Volver a los agentes"),
    row("automation.return_policy", "Cuándo volver", "", select(a.return_policy, [["first", "Con el primero que termine"], ["all", "Cuando terminen todos"]], (v) => set((a) => { a.return_policy = v; }))),
    row("automation.approval_always_interrupts", "Los permisos siempre interrumpen", "Aunque esperes a que terminen todos.", check(a.approval_always_interrupts, (v) => set((a) => { a.approval_always_interrupts = v; }))),
    row("automation.prewarn_ms", "Aviso antes de volver", "0 para volver sin avisar.", number(a.prewarn_ms, "s", 1000, (v) => set((a) => { a.prewarn_ms = v; }))),
    row("automation.postpone_ms", "Al posponer", "", number(a.postpone_ms, "s", 1000, (v) => set((a) => { a.postpone_ms = v; }))),
    h("h3", {}, "Atajos"),
    h("p", { className: "dim" }, "Pulsa la combinación dentro del cuadro. Si el atajo ya es de SwapSkreen, escríbelo, porque al pulsarlo se ejecuta."),
    ...HOTKEYS.map(([id, label]) => hotkey(app, id, label)),
    h("h3", {}, "Sonido y arranque"),
    row("general.sound", "Avisar con un sonido", "El de Windows, antes de volver del juego.", h("div", { className: "unit" },
      check(app.config.general.sound, (v) => void app.save((c) => { c.general.sound = v; })),
      h("button", { onclick: () => void invoke("play_sound") }, "Probar"))),
    autostart(),
    row("general.launcher_on_start", "Ofrecer un juego al abrir", "Si no hay ninguno en marcha.", check(app.config.general.launcher_on_start, (v) => void app.save((c) => { c.general.launcher_on_start = v; }))),
  ];
}

function autostart(): HTMLElement {
  const box = check(false, (v) => void invoke("set_autostart", { on: v }).then(() => toast(v ? "Se abrirá con Windows" : "Ya no se abrirá con Windows"), (e) => toast(failure(e).error, true)).then(refresh));
  const line = row("autostart", "Abrir al iniciar sesión en Windows", "Sin administrador. No ofrece un juego al arrancar.", box);
  const refresh = async (): Promise<void> => {
    const now = await invoke<string>("autostart_status");
    box.checked = now === "on";
    line.querySelector(".hint")?.remove();
    const hint = { elsewhere: "Ahora se abre otra copia de SwapSkreen, en otra carpeta. Márcalo para usar esta.", blocked: "Lo desactivaste en Windows. Márcalo para volver a activarlo." }[now];
    if (hint) line.append(h("div", { className: "hint" }, hint));
  };
  void refresh();
  return line;
}

function keyName(e: KeyboardEvent): string | null {
  // `code` y no `key`: con Ctrl+Alt, el teclado español convierte la E en €.
  const letter = /^(?:Key|Digit)(\w)$/.exec(e.code);
  if (letter) return letter[1]!;
  if (/^F\d{1,2}$/.test(e.code)) return e.code;
  return { Space: "Space", Enter: "Enter", Tab: "Tab", Pause: "Pause", Escape: "Esc" }[e.code] ?? null;
}

function hotkey(app: App, id: string, label: string): HTMLElement {
  const field = `hotkeys.${id}`;
  const store = async (value: string): Promise<void> => {
    if (value === app.config.hotkeys[id]) return;
    if (await app.save((c) => { c.hotkeys[id] = value; })) void hint();
  };
  const el = h("input", {
    type: "text", value: app.config.hotkeys[id], spellcheck: false,
    onkeydown: (e: KeyboardEvent) => {
      const key = keyName(e);
      const strong = e.ctrlKey || e.altKey || /^F\d/.test(key ?? "");
      if (!key || !strong || (e.ctrlKey && !e.altKey && /^[ACVXZ]$/.test(key))) return;
      e.preventDefault();
      el.value = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", key].filter(Boolean).join("+");
      void store(el.value);
    },
    onchange: () => void store(el.value.trim()),
  });
  const line = row(field, label, "", el);
  const hint = async (): Promise<void> => {
    line.querySelector(".hint")?.remove();
    const parts = el.value.toLowerCase().split("+").map((p) => p.trim());
    if (!parts.includes("ctrl") || !parts.includes("alt") || parts.includes("shift")) return;
    const symbol = await invoke<string | null>("altgr_symbol", { key: parts.at(-1) });
    if (symbol) line.append(h("div", { className: "hint" }, `En tu teclado, AltGr+${parts.at(-1)!.toUpperCase()} escribe «${symbol}». Con este atajo dejarías de poder escribirlo.`));
  };
  void hint();
  return line;
}
