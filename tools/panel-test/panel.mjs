// Prueba del panel real contra un núcleo aislado: `node tools/panel-test/panel.mjs [carpeta de capturas]`
// Maneja la ventana por el protocolo de depuración de WebView2. No toca tu configuración ni tus hooks.
import { spawn, execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const dist = resolve(import.meta.dirname, "../../dist");
const user = mkdtempSync(join(tmpdir(), "swappanel-"));
const home = join(user, ".swapskreen"), shots = process.argv[2] ?? user, PORT = 9337;
mkdirSync(home); mkdirSync(join(user, ".claude")); mkdirSync(join(user, ".codex")); mkdirSync(shots, { recursive: true });
writeFileSync(join(user, ".claude", "settings.json"), '{\n  "model": "x"\n}\n');
const keys = ["force_game", "toggle_automation", "next_ready", "mark_read", "postpone_return", "return_no_pause"];
writeFileSync(join(home, "config.toml"), `[general]\nlauncher_on_start = false\n[hotkeys]\n${keys.map((k, i) => `${k} = "Ctrl+Alt+Shift+F${13 + i}"`).join("\n")}\n
[[games]]\nname = "Simulador"\nexe = "simulador.exe"\nlaunch_path = 'C:\\no\\existe.lnk'\n`);
const env = { ...process.env, CLAUDE_CONFIG_DIR: join(user, ".claude"), CODEX_HOME: join(user, ".codex"), SWAPSKREEN_HOME: home, SWAPSKREEN_PANEL_TEST_PORT: String(PORT) };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const config = () => readFileSync(join(home, "config.toml"), "utf8");
let failures = 0;
const check = (what, ok, detail = "") => { console.log(`${ok ? "  ok   " : "  FALLO"} ${what}${ok ? "" : `  ${detail}`}`); failures += !ok; };
const until = async (f, max = 5000) => { for (const t = Date.now(); Date.now() - t < max; await sleep(50)) { try { if (await f()) return true; } catch { /* aún no */ } } return false; };

const core = spawn(join(dist, "swapskreenw.exe"), { env, stdio: "ignore" });
await until(() => existsSync(join(home, "runtime.json")));
const panel = spawn(join(dist, "swapskreen-settings.exe"), { env, stdio: "ignore" });
process.on("exit", () => { core.kill(); panel.kill(); });
let page;
await until(async () => (page = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((t) => t.type === "page" && t.url.includes("tauri.localhost"))), 15000);
if (!page) { console.log("  FALLO el panel no arrancó"); core.kill(); panel.kill(); process.exit(1); }
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0; const waiting = new Map(), errors = [];
ws.onmessage = ({ data }) => {
  const m = JSON.parse(data);
  waiting.get(m.id)?.(m);
  if (m.method === "Runtime.exceptionThrown") errors.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
  if (m.method === "Log.entryAdded" && m.params.entry.level === "error") errors.push(m.params.entry.text);
};
const cdp = (method, params = {}) => new Promise((r) => { waiting.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
const js = async (expression) => { const r = (await cdp("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result; if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r.result.value; };
const shot = async (name) => writeFileSync(join(shots, `${name}.png`), Buffer.from((await cdp("Page.captureScreenshot")).result.data, "base64"));
await cdp("Runtime.enable"); await cdp("Log.enable");
await until(() => js("document.readyState === 'complete' && !!window.__TAURI__"));
await js(`globalThis.$ = (s) => document.querySelector(s);
globalThis.field = (f) => $('[data-field="' + f + '"]').querySelector('input,select');
globalThis.put = (f, v) => { const e = field(f); if (e.type === 'checkbox') e.checked = v; else e.value = v; e.dispatchEvent(new Event('change')); };
globalThis.press = (t, root = document) => [...root.querySelectorAll('button')].find((b) => b.textContent.startsWith(t)).click(); 1`);
const text = () => js("document.body.innerText");

check("abre y conecta", await until(async () => (await text()).includes("Monitor objetivo")), await text());
const mons = JSON.parse(await js("window.__TAURI__.core.invoke('monitors').then(JSON.stringify)"));
check(`el mapa muestra los ${mons.length} monitores`, await until(async () => await js("document.querySelectorAll('.monitor').length") === mons.length));
const order = await js("[...document.querySelectorAll('.monitor')].map((m) => parseFloat(m.style.left))");
check("cada uno en su sitio real, también con X negativa", mons.every((a, i) => mons.every((b, j) => a.x >= b.x || order[i] < order[j])), JSON.stringify([mons, order]));
await shot("1-monitores");
const other = mons.find((m) => !m.primary);
if (other) {
  await js(`put('hud.monitor', ${JSON.stringify(other.id)})`);
  check("mover el HUD a otro monitor", await until(() => config().includes(`monitor = '${other.id}'`)) && await until(async () => (await text()).includes("se queda donde está mientras juegas")), config());
}
await js("put('hud.opacity', '70')");
check("opacidad", await until(() => config().includes("opacity = 70")));

// El resumen de la tarea: ni en disco, ni en el registro, ni en el estado publicado.
const runtime = () => JSON.parse(readFileSync(join(home, "runtime.json"), "utf8"));
const api = (path, body) => fetch(`http://127.0.0.1:${runtime().port}${path}`, { method: body ? "POST" : "GET", headers: { Authorization: `Bearer ${runtime().token}` }, body: body && JSON.stringify(body) }).then((r) => r.text());
await api("/v1/events", { v: 1, event_id: "t1", source: "claude-code", session_id: "s", kind: "prompt_submitted", sent_at_ms: Date.now(), cwd_name: "repo", title: "Arregla ZANAHORIA", tasks: null });
await sleep(1500);
const files = readdirSync(home, { recursive: true, withFileTypes: true }).filter((f) => f.isFile() && !f.parentPath.includes("webview")).map((f) => readFileSync(join(f.parentPath, f.name), "latin1"));
const published = await api("/v1/state");
check("el resumen no llega a disco, registro ni estado", published.includes("repo") && files.length >= 3 && ![...files, published].some((t) => t.includes("ZANAHORIA")));
check("permitido por defecto", runtime().titles === true);
await js("put('hud.task_titles', false)");
check("al apagarlo se avisa a los relés al momento", await until(() => runtime().titles === false) && config().includes("task_titles = false"));

await js("press('Flujo')");
await js("put('automation.grace_ms', '1.5')");
check("cuenta atrás en segundos", await until(() => config().includes("grace_ms = 1500")));
await js("put('automation.grace_ms', '99')");
check("un valor fuera de rango señala su campo y no se guarda", await until(async () => (await js("$('[data-field=\"automation.grace_ms\"] .problem')?.textContent"))?.includes("entre")) && config().includes("grace_ms = 1500"));
await js("put('hotkeys.mark_read', 'Ctrl+Alt+Shift+F13')");
check("atajo repetido", await until(async () => (await js("$('[data-field=\"hotkeys.mark_read\"] .problem')?.textContent"))?.includes("ya está asignado")));
await js("put('hotkeys.mark_read', 'Ctrl+Alt+Shift+F16')");
await js("field('hotkeys.next_ready').dispatchEvent(new KeyboardEvent('keydown', { code: 'KeyE', key: '€', ctrlKey: true, altKey: true, cancelable: true }))");
check("captura Ctrl+Alt+E y avisa de AltGr", await until(async () => (await js("$('[data-field=\"hotkeys.next_ready\"] .hint')?.textContent"))?.includes("€")), await js("$('[data-field=\"hotkeys.next_ready\"]').innerText"));
await shot("4-flujo");

await js("press('Juegos')");
await js("$('details').open = true");
await js("put('games.0.resume_on_enter', true)");
check("quitar la pausa al volver", await until(() => config().includes("resume_on_enter = true")) && await until(() => js("!!$('[data-field=\"games.0.resume_delay_ms\"]')")));
await js("put('games.0.ignore_exes', 'updater.exe, plutonium.exe')");
check("programas intermedios", await until(() => /ignore_exes = \[\s*"updater.exe",\s*"plutonium.exe",?\s*\]/.test(config())), config());
await js("put('games.0.pause', 'suspend')");
check("congelar pide aceptar la advertencia antes de guardar", await until(async () => (await text()).includes("anti-cheat")) && config().includes('pause = "key"') && await js("$('.warning .danger').disabled"));
await shot("3-suspender");
await js("$('.warning input').click(); $('.warning .danger').click()");
check("y al aceptarla se guarda", await until(() => config().includes('pause = "suspend"') && config().includes("suspend_confirmed = true")));
await js("press('Volver a enlazar')");
check("lista las ventanas abiertas", await until(async () => await js("document.querySelectorAll('.list button').length") > 0));
await js("press('Cancelar')");
await shot("3-juegos");

await js("press('Agentes')");
const follow = (n) => js(`document.querySelectorAll('label.line input')[${n}].click()`);
check("Claude y ChatGPT se siguen por separado", await js("document.querySelectorAll('label.line input').length") === 2);
await follow(1);
check("se puede seguir el chat de ChatGPT", await until(() => /id = "chatgpt-chat"[\s\S]*?enabled = true/.test(config())) && !/id = "claude-chat"[^[]*enabled = true/.test(config()));
await follow(0);
check("y también el de Claude", await until(() => /id = "claude-chat"[^[]*enabled = true/.test(config())));
await follow(0); await until(() => !/id = "claude-chat"[^[]*enabled = true/.test(config())); await follow(1);
check("y dejar de seguirlos", await until(() => !config().includes("enabled = true")));
check("hooks sin instalar", await until(async () => (await text()).split("Sin instalar").length === 3), await text());
await js("press('Instalar')");
check("enseña el diff antes de tocar nada", await until(() => js("$('pre')?.textContent.includes('swap-hook')")) && !readFileSync(join(user, ".claude", "settings.json"), "utf8").includes("swap-hook"));
await shot("2-diff");
await js("press('Aplicar')");
check("instala conservando lo demás", await until(async () => (await text()).includes("Instalados")) && /"model": "x"[\s\S]*swap-hook/.test(readFileSync(join(user, ".claude", "settings.json"), "utf8")), await text());
await js("press('Desinstalar')");
await until(() => js("!!$('pre')"));
await js("press('Aplicar')");
check("y desinstala solo lo suyo", await until(() => !readFileSync(join(user, ".claude", "settings.json"), "utf8").includes("swap-hook")) && readFileSync(join(user, ".claude", "settings.json"), "utf8").includes('"model": "x"'));
await shot("2-agentes");

// Editado a mano con el panel abierto: el cambio siguiente no debe pisarlo.
writeFileSync(join(home, "config.toml"), config().replace(/postpone_ms = \d+/, "postpone_ms = 45000"));
await js("press('Flujo')");
await js("put('general.sound', false)");
check("no pisa lo editado a mano", await until(() => config().includes("sound = false")) && config().includes("postpone_ms = 45000") && existsSync(join(home, "config.toml.bak")));
check("sin errores en la página", errors.filter((e) => !e.includes("favicon")).length === 0, errors.join(" | "));
check("la página no puede salir a la red", await js("fetch('https://example.com').then(() => false, () => true)"));
const token = JSON.parse(readFileSync(join(home, "runtime.json"), "utf8")).token;
check("la página no contiene el token", !(await js("document.documentElement.outerHTML + JSON.stringify(Object.keys(window))")).includes(token));

const tree = () => execFileSync("powershell", ["-NoProfile", "-Command", `$a=Get-CimInstance Win32_Process|Where-Object{$_.CommandLine -like '*${user.split("\\").pop()}*' -or $_.ProcessId -eq ${panel.pid}}; $a=$a|Where-Object{$_.Name -ne 'powershell.exe' -and $_.ProcessId -ne ${core.pid}}; "$(@($a).Count) $([math]::Round((($a|Measure-Object WorkingSetSize -Sum).Sum)/1MB))"`]).toString().trim();
const before = tree();
core.kill();
check("si se cierra SwapSkreen, lo dice y ofrece abrirlo", await until(async () => (await text()).includes("no está en marcha"), 8000));
await js("setTimeout(() => window.__TAURI__.core.invoke('plugin:window|close', { label: 'main' }), 50); 1").catch(() => {});
let gone = await until(() => panel.exitCode !== null, 1500);
if (!gone) { execFileSync("taskkill", ["/PID", String(panel.pid)]); gone = await until(() => panel.exitCode !== null, 5000); }
await sleep(1500);
const after = tree();
check(`al cerrarlo no queda ningún proceso suyo (antes: procesos y MB: ${before}; después: ${after})`, gone && after.startsWith("0"));
console.log(failures ? "HAY FALLOS" : "TODO CORRECTO");
process.exit(failures);
