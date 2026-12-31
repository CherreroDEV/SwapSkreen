type Child = Node | string | null | undefined | false;
type Props = Record<string, unknown>;

/** Crea un elemento. El texto siempre entra como texto: un título de ventana no puede inyectar HTML. */
export function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Props = {}, ...children: Child[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [name, value] of Object.entries(props)) {
    if (value === undefined || value === false) continue;
    if (name.startsWith("on")) el.addEventListener(name.slice(2), value as EventListener);
    else if (name in el && !name.startsWith("aria")) (el as unknown as Props)[name] = value;
    else el.setAttribute(name, String(value));
  }
  el.append(...children.filter((c): c is Node | string => c !== null && c !== undefined && c !== false));
  return el;
}

let timer = 0;
export function toast(text: string, bad = false): void {
  const el = document.getElementById("toast")!;
  el.textContent = text;
  el.className = bad ? "show bad" : "show";
  clearTimeout(timer);
  timer = setTimeout(() => (el.className = ""), bad ? 6000 : 1600);
}

let nextId = 0;

/** Fila «texto — control» con su etiqueta, ayuda y hueco para el error de ese campo. */
export function row(field: string, label: string, help: string, control: HTMLElement): HTMLElement {
  const input = control.matches("input, select") ? control : control.querySelector<HTMLElement>("input, select");
  if (input && !input.id) input.id = `c${nextId++}`;
  return h("div", { className: "row", "data-field": field },
    h("label", { htmlFor: input?.id ?? "" }, label, help && h("small", {}, help)), control);
}

export function select(value: string, options: [string, string][], change: (v: string) => void): HTMLSelectElement {
  const el = h("select", { onchange: () => change(el.value) }, ...options.map(([v, t]) => h("option", { value: v }, t)));
  el.value = value;
  return el;
}

export function check(value: boolean, change: (v: boolean) => void): HTMLInputElement {
  const el = h("input", { type: "checkbox", checked: value, onchange: () => change(el.checked) });
  return el;
}

/** Número con unidad. `scale` 1000 muestra segundos y guarda milisegundos. */
export function number(value: number, unit: string, scale: number, change: (v: number) => void): HTMLElement {
  const el = h("input", {
    type: "number", step: scale === 1 ? "10" : "0.5", min: "0", value: String(value / scale),
    onchange: () => { if (el.valueAsNumber >= 0) change(Math.round(el.valueAsNumber * scale)); },
  });
  return h("div", { className: "unit" }, el, h("span", {}, unit));
}

export function text(value: string, change: (v: string) => void, placeholder = ""): HTMLInputElement {
  const el = h("input", { type: "text", value, placeholder, spellcheck: false, onchange: () => change(el.value.trim()) });
  return el;
}
