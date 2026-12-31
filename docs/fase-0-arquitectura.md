# SwapSkreen: Fase 0, arquitectura y diseño técnico

Fecha: 2026-12-31 · Estado: **aprobado** con 4 ajustes (§6.1, §5.1 y §5.3, §8.4, §12); ampliado en la Fase 3 (§7, §8.4, §10, §11)

Leyenda de evidencia usada en todo el documento:

- **[Comprobado]**: leído en la documentación oficial o medido en este equipo.
- **[A validar]**: diseño razonado que aún no se ha ejecutado. Lleva plan B.

---

## 1. Objetivo

Aprovechar los tiempos de espera de los agentes de IA para jugar o simular **en el mismo monitor**, sin tener que vigilar cuándo acaban. El éxito es que el cambio ocurra en el momento justo y que nunca estorbe.

**Sería un fracaso, aunque técnicamente funcione, si la app:**

1. Te saca de una terminal mientras escribes.
2. Deja que una tecla del juego acabe aprobando un permiso de un agente.
3. Pelea contigo por el foco o toca el segundo monitor.
4. Despausa el juego al intentar pausarlo.

**Fuera de alcance:** aprobar permisos por ti, leer o guardar el contenido de los prompts, saltarse un anti-cheat, soporte para otros sistemas operativos.

## 2. Punto de partida en el equipo de desarrollo

| Hallazgo | Consecuencia |
|---|---|
| **Los perfiles de Windows Terminal pueden abrirse como administrador (`elevate: true`)** [Comprobado]. | Windows impide que una app normal envíe teclas a una elevada o la controle. Con esos perfiles es el caso normal, no un caso borde. Ver §9.3. |
| No hay Rust, SDK de .NET ni enlazador de C++ [Comprobado]. Solo el runtime de .NET 8. | Cualquier stack exige instalar herramientas en la Fase 1. |
| .NET 8 dejó de tener soporte el 10-11-2026 [Comprobado]. | La alternativa en C# tendría que ser .NET 10 LTS. |
| Claude Code 2.1.358 y Codex 0.180.0. Ambos con hooks de prompt, permiso, fin e interrupción [Comprobado]. | Codex **no** necesita wrapper ni leer sus JSONL. Quedan como plan B. |
| Windows Terminal 1.25 expone pestañas (`TabItem`) y paneles (`TermControl`) por UI Automation [Comprobado]. | Se puede identificar y activar una pestaña concreta. |
| Dos monitores 1920×1080; el secundario está a la izquierda, con X negativa [Comprobado]. | Las coordenadas negativas entran en las pruebas desde el principio. |

## 3. Stack

### Opciones consideradas

| | A. Tauri v2 para todo | **B. Rust nativo + Tauri solo en ajustes** | C. C# .NET 10 + WPF |
|---|---|---|---|
| RAM residente | WebView2 usa varios procesos y difícilmente baja de 50 MB | Objetivo ≤ 20 MB | Probablemente en el límite o por encima |
| Widget siempre visible | HTML | Direct2D nativo | XAML |
| Panel de ajustes | HTML | HTML (Tauri v2) | XAML |
| Win32 / UIA | Crate `windows` | Crate `windows` | P/Invoke o CsWin32 |
| Coste | Menor | Dibujar el widget a mano | El más rápido de desarrollar |

Las cifras de RAM son estimaciones. La Fase 1 mide el núcleo y la Fase 3 el conjunto.

### Elección: B

El widget está siempre abierto y el panel de ajustes casi nunca. Mantener un navegador embebido solo para una píldora con puntos de color incumpliría tu límite de 50 MB. En B, el panel es **otro proceso**: se abre bajo demanda y al cerrarlo libera toda su memoria.

- **Rust estable, edición 2024, `x86_64-pc-windows-msvc`.**
- **Win32:** crate `windows`. **Widget:** Direct2D + DirectWrite sobre ventana `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`.
- **HTTP local:** `tiny_http` en un hilo, sin runtime asíncrono.
- **Configuración:** `serde` + TOML.
- **Ajustes:** Tauri v2 con TypeScript, sin framework. Recursos empaquetados y CSP sin orígenes remotos.

**Offline:** ni el núcleo ni el relé llevan cliente HTTP externo, auto-actualizador ni informes de fallos. Compilar sí necesita red una vez para descargar dependencias.

## 4. Componentes

```mermaid
flowchart LR
  CC[Claude Code] -->|hook| R[swap-hook.exe]
  CX[Codex CLI] -->|hook| R
  R -->|HTTP 127.0.0.1 + token| IPC
  subgraph Core[swapskreen.exe, residente]
    IPC[Servidor IPC] --> E[Máquina de estados pura]
    AD[Adaptadores: títulos, UIA, entrada] --> E
    E -->|efectos| W[Controlador Win32]
    E --> H[HUD y bandeja]
    W -->|resultado| E
  end
  S[swapskreen-settings.exe, bajo demanda] <-->|HTTP + token| IPC
  W --> G[Juego]
  W --> T[Terminal / IDE]
```

Regla principal: **la máquina de estados no conoce Windows**. Recibe `(evento, instante)` y devuelve una lista de efectos. Así, los temporizadores y las carreras entre agentes se prueban con un reloj falso, sin abrir ventanas.

| Hilo | Trabajo |
|---|---|
| Principal | Bucle de mensajes, HUD, bandeja, atajos, máquina de estados |
| IPC | Servidor HTTP. Solo encola eventos |
| UIA | Consultas de accesibilidad con límite de tiempo, porque una app colgada puede bloquearlas |
| Conmutador | Secuencias de cambio con esperas. Una a la vez y cancelables |

### Estructura de carpetas

```text
SwapSkreen/
├─ Cargo.toml                    workspace
├─ crates/
│  ├─ swap-core/                 estados, políticas, cola, reloj inyectable (sin Win32)
│  │  ├─ src/{agent,engine,policy,effect,queue}.rs
│  │  └─ tests/                  escenarios con reloj falso
│  ├─ swap-win32/                monitores, ventanas, foco, entrada, elevación, sesión
│  ├─ swap-adapters/             trait AgentAdapter y sus implementaciones
│  │  └─ src/{hooks,wt_title,uia,enter_visual}.rs
│  ├─ swap-ipc/                  contrato, servidor y cliente
│  ├─ swap-config/               TOML, versión, migraciones
│  └─ swap-hud/                  Direct2D y bandeja
├─ apps/
│  ├─ swapskreen/                ejecutable residente
│  ├─ swap-hook/                 relé que invocan los hooks
│  └─ settings/                  Tauri v2
├─ tools/fake-game/              ventana de prueba que registra teclas y foco
└─ docs/
```

Datos del usuario en `%USERPROFILE%\.swapskreen\` (`config.toml`, `runtime.json`, `logs\`). Se evita `%LOCALAPPDATA%` a propósito: las apps empaquetadas pueden ver una copia privada de esa carpeta, y el relé podría no encontrar el token.

## 5. Máquina de estados

### 5.1 Por agente

```mermaid
stateDiagram-v2
  [*] --> IDLE: sesión registrada
  IDLE --> COMPOSING: teclas en su superficie
  COMPOSING --> IDLE: 5 s sin teclas
  IDLE --> BUSY: prompt enviado
  COMPOSING --> BUSY: prompt enviado
  BUSY --> WAITING_APPROVAL: pide permiso o pregunta
  WAITING_APPROVAL --> BUSY_PROVISIONAL: respuesta por teclado
  WAITING_APPROVAL --> BUSY: hook lo confirma
  BUSY_PROVISIONAL --> BUSY: hook lo confirma
  BUSY_PROVISIONAL --> WAITING_APPROVAL: pide otro permiso
  BUSY_PROVISIONAL --> IDLE: interrumpido o rechazado
  BUSY_PROVISIONAL --> DONE_UNREAD: fin o error
  WAITING_APPROVAL --> IDLE: interrumpido
  BUSY --> DONE_UNREAD: fin o error
  BUSY --> IDLE: interrumpido por el usuario
  WAITING_APPROVAL --> DONE_UNREAD: fin
  DONE_UNREAD --> IDLE: leído (ver reglas)
  DONE_UNREAD --> BUSY: prompt enviado
```

Desde cualquier estado, el fin de sesión o la muerte del proceso elimina al agente.

- **`COMPOSING` es una marca superpuesta**, no solo un estado: también se puede escribir a un agente que está `BUSY` para encolar un mensaje, y eso debe impedir el salto.
- **Un agente que termina con subagentes o workflows en marcha sigue `BUSY`.** El hook `Stop` de Claude Code incluye `background_tasks` [Comprobado]. Un servidor en segundo plano (`shell`, `monitor`) no cuenta, porque puede no acabar nunca.
- **Superficie** es el lugar exacto donde vive el agente: ventana + pestaña + panel.
- **Visible no es lo mismo que enfocado.** En una pestaña dividida se ven todos sus paneles, aunque solo uno tenga el foco.

**Cuándo se da por leído un `DONE_UNREAD`:**

| Situación | Se marca como leído |
|---|---|
| Escribes en su panel | Al instante |
| Su panel está visible (enfocado o no) y la terminal en primer plano | A los 15 s acumulados (`visible_read_ms`). Solo cuentan con el usuario activo: hubo entrada en los últimos 60 s (`user_active_ms`). En `AWAY` o sin actividad, la cuenta se detiene. Rueda, clic o movimiento del ratón sobre ese panel reinicia la cuenta, porque sigues leyendo |
| Pestaña oculta u otra ventana delante | Nunca por tiempo |
| Acción "Marcar como leídos" | Al instante, uno o todos |

La acción rápida está en `Ctrl+Alt+L`, en el botón ✓ del HUD junto a "N listos" y en la bandeja. **No afecta a `WAITING_APPROVAL`:** ese agente sigue bloqueado de verdad hasta que respondas.

### 5.2 Global

```mermaid
stateDiagram-v2
  DEV --> GRACE: agente BUSY y sin pendientes
  GRACE --> DEV: actividad en otra superficie o Cancelar
  GRACE --> TO_GAME: fin de cuenta atrás o Saltar ya
  DEV --> TO_GAME: salto forzado
  TO_GAME --> GAME: foco verificado
  TO_GAME --> DEV: foco denegado
  GAME --> PREWARN: agente listo o pide permiso
  PREWARN --> GAME: posponer
  PREWARN --> TO_DEV: fin del aviso
  TO_DEV --> DEV: foco verificado
  DEV --> AWAY: el usuario va a otra app
  GAME --> AWAY: el usuario va a otra app
  AWAY --> DEV: vuelve a una superficie dev
  AWAY --> GAME: vuelve al juego
```

`SUSPENDED` se aplica por encima de todo: automatización pausada o Windows bloqueado. Los estados de los agentes se siguen actualizando, pero no se mueve ninguna ventana.

### 5.3 De desarrollo a juego

| Modo | Condición de salto |
|---|---|
| **Adaptativo** | Un agente pasa a `BUSY` → gracia de 3 s (0,5 a 10 s). Se pospone si hay teclas, cambio de foco o el ratón entra en **otra** ventana dev del monitor objetivo |
| **Todos** | Todos los agentes habilitados en `BUSY`, más 400 ms de estabilidad |
| **Inmediato** | El agente activo en `BUSY`, más 400 ms |
| **Forzado** (`Ctrl+Alt+G`) | Siempre, salvo que no exista juego válido |

Tras posponerse, el modo Adaptativo vuelve a evaluar cuando otro agente pasa a `BUSY` o tras **8 s** sin actividad en ventanas dev, siempre que quede algún agente `BUSY` **confirmado** (§6.1).

Condiciones comunes a todo salto automático:

1. La ventana en primer plano es una superficie dev del monitor objetivo.
2. Nadie está escribiendo.
3. No hay agentes en `DONE_UNREAD` ni `WAITING_APPROVAL`. Sin esta regla, saltarías al juego dejando algo pendiente. El modo Inmediato solo mira el agente activo.
   - Un panel visible deja de bloquear al darse por leído (§5.1), como máximo 15 s después de tu última interacción con él.
   - Al desaparecer el último pendiente, el salto se **reevalúa** y empieza una gracia completa; nunca se salta de golpe.
4. El juego existe y está en el monitor objetivo.

### 5.4 De juego a desarrollo

- **Primero que termine** (por defecto) o **cuando terminen todos**.
- **Prioridad de permisos**, activada por defecto: `WAITING_APPROVAL` interrumpe también en "cuando terminen todos".
- El retorno se dispara por **transición**, no por estado. Si fuerzas el juego con un agente ya listo, ese agente no te vuelve a sacar.
- Un permiso debe mantenerse 300 ms antes de disparar, por si se resuelve solo.
- **Cola:** primero los permisos, luego los terminados, por orden de llegada. `Ctrl+Alt+N` cicla entre ellos.

### 5.5 Ejemplo con dos agentes

```text
t=0,0  Prompt a Claude       Claude BUSY, gracia 3 s
t=1,4  Tecla en Codex        gracia pospuesta, Codex COMPOSING
t=9,0  Prompt a Codex        Codex BUSY, gracia 3 s
t=12,0 Sin actividad         salto al juego
t=95   Claude pide permiso   aviso 1,5 s, pausa, foco en la pestaña de Claude
```

## 6. Detección

```rust
trait AgentAdapter {
    fn id(&self) -> &'static str;
    fn reliability(&self) -> u8;             // hooks 100, título 60, UIA 50, Enter+visual 20
    fn start(&mut self, sink: EventSink) -> Result<()>;
    fn stop(&mut self);
}
```

Mientras una capa fiable tenga viva la sesión, las inferiores solo aportan pistas y **no pueden cambiar su estado**.

### 6.1 Claude Code [eventos comprobados en la documentación]

| Hook | Resultado |
|---|---|
| `SessionStart` / `SessionEnd` | Alta / baja |
| `UserPromptSubmit` | `BUSY` |
| `PermissionRequest` | `WAITING_APPROVAL` inmediato |
| `PreToolUse` con `AskUserQuestion\|ExitPlanMode` | `WAITING_APPROVAL` (pregunta o plan) |
| `Notification` con `permission_prompt`, `elicitation_dialog`, `elicitation_url_dialog` | `WAITING_APPROVAL`, como respaldo |
| `PostToolUse`, `PostToolUseFailure` | `BUSY`, si corresponde a la herramienta que pidió permiso |
| `Stop` | `DONE_UNREAD`, o sigue `BUSY` según `background_tasks` |
| `StopFailure` | `DONE_UNREAD` con marca de error |
| `Interrupt` | `IDLE` |

Tres detalles que cambian el plan original:

- `Notification` de permiso tarda **unos 6 s** y cada tecla lo retrasa. Por eso manda `PermissionRequest`.
- `Stop` **no se dispara al pulsar `Esc`**. Sin `Interrupt`, el agente se quedaría `BUSY` para siempre.
- **No existe un hook de "permiso concedido".** `PostToolUse` llega cuando la herramienta *acaba*, quizá minutos después. Por eso una respuesta (`Enter`, número, `y`/`n`) en esa superficie marca `BUSY` **provisional**, que el siguiente hook confirma o corrige.

**El `BUSY` provisional nunca dispara un salto automático al juego.** Una tecla no distingue "sí" de "no, hazlo de otra forma", y tras rechazar una herramienta puedes pasar unos segundos pensando la corrección.

- No inicia la ventana de gracia, no cuenta como `BUSY` en los modos "Todos" e "Inmediato" ni en la reevaluación por inactividad.
- Si está en la superficie activa, además bloquea el salto que pudiera provocar otro agente.
- Solo un hook (`UserPromptSubmit`, `PostToolUse`, `PostToolUseFailure`) lo convierte en `BUSY` confirmado, y entonces empieza la gracia normal.
- Para "volver cuando terminen todos" sí cuenta como trabajo en curso.

**Coste asumido:** si apruebas un comando largo, por ejemplo una compilación de 10 minutos, no hay salto automático hasta que termina, porque ningún hook avisa antes. Para eso está `Ctrl+Alt+G`.

### 6.2 Codex CLI [eventos comprobados en la documentación]

Mismos eventos: `SessionStart`, `SessionEnd`, `UserPromptSubmit`, `PermissionRequest`, `PostToolUse`, `Stop`, `Interrupt`. Se instalan en `~/.codex/hooks.json`, o en `config.toml` si ya declaras hooks ahí, porque mezclar ambos genera un aviso.

**Codex ignora los hooks nuevos hasta que los apruebas con `/hooks`.** El asistente lo explicará y mostrará "pendiente de confianza" hasta recibir el primer evento. No usará la opción que se salta esa revisión.

Plan B: vigilar los JSONL de sesión. En sesiones reales aparecen `task_started` y `task_complete` [Comprobado], pero OpenAI advierte que ese formato no es estable.

### 6.3 Relé `swap-hook.exe`

Los hooks invocan un ejecutable pequeño y no un POST directo, porque el relé:

- conoce su árbol de procesos y `WT_SESSION`, necesarios para localizar la ventana;
- lee puerto y token en el momento, sin variables de entorno;
- termina en silencio si SwapSkreen está cerrado.

Reglas: máximo 200 ms, código de salida 0 siempre, **nunca** emite decisiones de permiso y nunca bloquea al agente. Descarta la respuesta y los argumentos en memoria y envía metadatos. La única excepción es el resumen de la tarea (abajo).

**Resumen de la tarea (Fase 4).** Con `hud.task_titles` activado, que es lo habitual, `UserPromptSubmit` incluye el nombre de la sesión o la primera línea del prompt, saneada y de 36 caracteres como máximo. No se envía si parece una clave o si el mensaje es automático. SwapSkreen lo guarda solo en memoria y solo lo muestra en el HUD: no está en registros, disco ni `/v1/state`. `runtime.json` indica al relé si está permitido; si no, el texto no sale de su proceso.

**Progreso.** `TaskCreated` y `TaskCompleted` (Claude Code) y `update_plan` (Codex) se envían como identificadores o cantidades, sin el nombre de las tareas.

El instalador hace copia de seguridad, muestra el diff, fusiona sin tocar otros hooks y sabe desinstalar únicamente los suyos.

### 6.4 Alcance por aplicación

| Dónde corre | Detección | Precisión al volver |
|---|---|---|
| Windows Terminal | Hooks | Pestaña y panel |
| Terminal integrada de VS Code | Hooks | Ventana |
| Claude Desktop, pestaña Code | Hooks [Comprobado con la app real] | Ventana; no la conversación concreta |
| ChatGPT Desktop («Trabaja con Codex») | Hooks de Codex [Comprobado con la app real] | Ventana |
| Claude Desktop, pestaña Chat | UIA [Comprobado con la app real]; se activa en Ajustes | Ventana |
| ChatGPT Desktop, chat normal | UIA [Comprobado con la app real]; se activa en Ajustes. El botón de modo decide si es chat o Codex | Ventana |
| Web y otras apps | Tecla de envío y quietud de la imagen; se activa por ventana | Ventana; no elige la pestaña |

Las sesiones no interactivas (`claude -p`, `codex exec`) y los subagentes no se registran.

### 6.4 bis Aplicaciones de escritorio

Son agentes como los demás: mismos estados, cola, modos y políticas. Cambia cómo se detectan y dónde viven.

**Ventana.** Es la del **antepasado más cercano que tenga ventanas**. Los de más arriba solo lo lanzaron; el Explorador, por ejemplo, es padre de casi todo.

**Varias conversaciones en una ventana.** Windows no dice cuál se ve. Se supone visible la última con la que trataste (tu último prompt, o a la que se te devolvió). Solo esa avanza su tiempo de lectura y recibe tus teclas; las demás se comportan como una pestaña oculta y siguen pendientes hasta marcarlas como leídas. Si no se sabe cuál es, no se atribuye a ninguna.

**Permisos con el ratón.** Al pulsar "Permitir" no hay tecla ni estado provisional: el agente sigue en `WAITING_APPROVAL` hasta que el hook confirma.

**Otro monitor.** Un agente fuera del monitor objetivo se muestra, pero no cuenta para saltar ni para volver. Al mover la ventana al objetivo empieza a contar.

**Ventanas flotantes.** Una ventana siempre visible, de herramienta o que no se puede maximizar es una *companion window*. Nunca es destino de un regreso ni cuenta como zona de desarrollo.

**Capas.** Cada agente recuerda la capa que lo sigue (`hooks` > `title` > `uia` > `enter_visual`). Una señal de capa inferior se ignora.

#### Previsto para UIA (Fase 4)

| Caso | Regla |
|---|---|
| ChatGPT Desktop: ventana principal y flotante del mismo proceso | Se observa solo la principal. Si preguntas en la flotante, no hay seguimiento, porque no es una sesión de trabajo |
| Claude Desktop: Code y Chat en la misma ventana | Agentes distintos: `claude-code:<sesión>` por hooks y `desktop:claude-chat` por UIA. Superficies `w<hwnd>#code` y `w<hwnd>#chat` |
| Pestaña Code visible | El adaptador UIA de Chat calla: su botón "Detener" pertenece a Code. Conserva el último estado de Chat, sin darlo por terminado |
| No se reconoce la pestaña visible | UIA no emite nada. Es preferible perder un aviso a duplicarlo |
| ChatGPT Desktop con hooks de Codex | Igual que Claude: la parte Codex por hooks y `desktop:chatgpt-chat` por UIA |

Se configuran en `[[desktop_agents]]` y vienen desactivados hasta que exista el adaptador. La Fase 4 debe comprobar qué expone el árbol de accesibilidad de cada app, porque las basadas en Chromium pueden no activarlo por sí solas.

#### Interfaz (Fase 3)

`GET /v1/state` ya incluye por agente `label`, `app` (ejecutable de su ventana), `layer`, `located` y `on_target`. El gestor de agentes tendrá una sola lista, no una por tipo: icono de la app, estado, fuente de detección y avisos "en otro monitor" o "sin localizar". Las conversaciones de una misma ventana se agrupan.

### 6.5 Entrada del usuario

Se usa **Raw Input**, no hooks globales de teclado: estos añaden latencia a cada tecla y pueden incomodar a un anti-cheat. Solo está registrado en contexto dev y se retira al entrar al juego. Se conserva instante, superficie y clase (`Enter`, respuesta, otra). **Nunca se guarda qué tecla se pulsó ni se escribe en logs.**

## 7. Contrato IPC v1

Servidor en `127.0.0.1`, puerto preferido **47615**; si está ocupado, uno libre. `runtime.json` publica puerto, PID y token.

**Seguridad:** token de 256 bits nuevo en cada arranque, comparación en tiempo constante, archivo accesible solo para tu usuario, `Host` exacto, rechazo de cualquier petición con `Origin` (así una web abierta no puede llamarlo) y cuerpo máximo de 16 KB. Límite honesto: no protege frente a otro programa que ya se ejecute con tu usuario.

Cabecera obligatoria: `Authorization: Bearer <token>`.

### `POST /v1/events`

```json
{
  "v": 1,
  "event_id": "0b0c3c1e-6c0e-4a53-9f5e-0d8d3c0c7a11",
  "source": "claude-code",
  "session_id": "abc123",
  "kind": "permission_requested",
  "sent_at_ms": 1798700000000,
  "turn_id": null,
  "request_fingerprint": "sha256:9f2c",
  "background": { "agents": 0, "shells": 1 },
  "cwd_name": "SwapSkreen",
  "origin": {
    "agent_pid": 5656,
    "agent_started_at_ms": 1798690000000,
    "ancestor_pids": [5656, 1204, 2368],
    "wt_session": "5b0e7c3a-1111-2222-3333-444455556666",
    "elevated": false
  }
}
```

`source`: `claude-code`, `codex` o `custom:<nombre>`.

`kind`: `session_started`, `session_ended`, `prompt_submitted`, `permission_requested`, `question_asked`, `tool_finished`, `turn_completed`, `turn_failed`, `turn_interrupted`, `task_changed`.

Respuesta: `202 {"accepted": true}`. Errores: `400` formato, `401` token, `403` origen, `413` tamaño, `426` versión.

- **Duplicados:** se descartan por `event_id`.
- **Desorden:** los hooks de estado son síncronos. Además, se descarta un evento anterior al último aplicado de la misma sesión.
- **Varias herramientas en paralelo:** `request_fingerprint` es un hash de herramienta y argumentos. Evita que el fin de la herramienta B dé por concedido el permiso de A.
- **PID reciclado:** PID y hora de inicio se validan juntos.

### Otros

| Método | Uso |
|---|---|
| `GET /v1/state?since=<rev>` | Estado completo. Espera hasta 25 s si no hay cambios |
| `POST /v1/commands` | `force_game`, `return_to_agent`, `next_ready`, `postpone`, `mark_read`, `cancel_grace`, `set_mode`, `set_enabled` |
| `GET` / `PUT /v1/config` | Leer y guardar con revisión (hash del archivo). Se aplica al momento. `409` si cambió entretanto; `422 {field, error}` si un valor no vale. Hasta 64 KB |
| `POST /v1/launcher` | Muestra el selector de juegos, o abre el `path` de un perfil ya guardado |
| `GET /v1/health` | Diagnóstico |

## 8. Controlador Win32

### 8.1 Ir al juego

1. Validar que el HWND existe y conserva PID, ejecutable y monitor.
2. Repetir las condiciones de §5.3. Pudo cambiar algo durante la cuenta atrás.
3. Esperar a que no haya teclas pulsadas.
4. Restaurar si está minimizado y dar foco.
5. Verificar con `GetForegroundWindow`.
6. Enviar la tecla de reanudar solo si el perfil lo permite.

### 8.2 Volver a desarrollo

1. **Aviso** de 1,5 s con sonido opcional. `Ctrl+Alt+Z` pospone 30 s.
2. **Comprobar que el juego sigue en primer plano.** Si no, se cancela: `SendInput` escribe en la ventana activa, sea cual sea.
3. **Pausa** según el perfil: tecla por *scan code*, mantenida 50 ms, y 120 ms de espera.
4. **Esclusa de foco** (abajo).
5. Con la esclusa cerrada, seleccionar la pestaña y localizar el panel. Comprobar otra vez que no hay teclas, entregar el foco al panel y verificar.

**Esclusa de foco.** Si machacas teclas en un juego y el foco pasa de golpe a la terminal, un `Enter` o un `1` podría **aprobar un permiso**. Para evitarlo, el foco pasa primero a una ventanita propia que absorbe las pulsaciones. Solo se entrega a la terminal cuando no hay teclas pulsadas y pasan 300 ms de calma. Si sigues pulsando, muestra "Suelta las teclas" y espera. La esclusa obtiene el foco con la misma escalera de §8.3; a cambio, el paso final es más fiable, porque la app ya posee el primer plano. Si no lo obtiene, el retorno se detiene en el aviso del HUD: nunca se salta la esclusa.

**Doble pausa.** `Esc` suele alternar, así que pulsarlo con el juego ya pausado lo reanudaría. No se puede leer el estado del juego sin tocar su memoria, de modo que:

- si no has tocado nada desde que la app te llevó al juego, sigue pausado y no se reenvía la tecla;
- en otro caso se envía, y el aviso ofrece **"Volver sin pausar"**;
- se recomienda una tecla que solo pause, si el juego la tiene.

### 8.3 `SetForegroundWindow`

Windows solo permite el cambio en ciertos casos, por ejemplo si el proceso recibió la última entrada, y puede denegarlo incluso entonces [Comprobado]. Escalera, verificando tras cada peldaño:

1. Llamada directa. Los clics en el HUD y los atajos suelen conceder el permiso.
2. `SendInput` neutro, sin efecto visible, para ser el último receptor de entrada, y reintento.
3. `AttachThreadInput` breve con el hilo en primer plano. **Nunca con juegos** ni con ventanas que no responden, porque puede arrastrar su bloqueo.
4. Rendirse: el HUD y un sonido avisan, y un clic completa el cambio.

La escalera se recorre una sola vez por transición, sin bucles. No se modifica `ForegroundLockTimeout`, que es un ajuste global de tu Windows. **[Comprobado]** en la Fase 1: 200 de 200 ciclos ([resultados](fase-1-resultados.md)).

### 8.4 Aislamiento de monitor

- El monitor se guarda por identificador de dispositivo, no por número, que cambia al reconectar.
- Una ventana pertenece al objetivo según `MonitorFromWindow`. Las demás nunca reciben llamadas de posición, foco ni orden.
- Solo se eleva la ventana destino. No se minimiza nada.
- Proceso *Per-Monitor DPI v2*; se admiten coordenadas negativas.
- Si se desconecta el objetivo, la automatización se suspende. No elige otro por su cuenta.
- **Pantalla completa exclusiva:** se deduce con `SHQueryUserNotificationState`, el tamaño y si el juego se minimiza al perder el foco. Es una heurística; la interfaz dirá "parece" y recomendará *borderless*. Una pantalla exclusiva puede hacer parpadear también el otro monitor, y eso la app no lo puede evitar.
- **El HUD vive donde lo dejes.** Se arrastra y se pega a los bordes de cualquier monitor; se guardan su identificador (`hud.monitor`) y la posición. Si ese monitor se desconecta, pasa al objetivo sin olvidar el elegido. Fuera del objetivo se queda visible y pulsable durante el juego.
- **Aviso previo:** siempre en el monitor objetivo.
- **HUD durante el juego**, si está en el monitor objetivo, configurable con `hud.in_game`:
  - `hidden` (por defecto): se oculta. Una ventana superpuesta puede impedir la ruta de presentación más rápida (MPO / *independent flip*). Reaparece en el aviso previo.
  - `secondary`: se muestra **pasivo** en una esquina del monitor secundario elegido. Al volver a desarrollo regresa al monitor objetivo.

**HUD pasivo en el monitor secundario.** El HUD es la única ventana que SwapSkreen coloca fuera del objetivo, y es suya; el aislamiento de las demás ventanas no cambia.

- No acepta foco y los clics lo atraviesan (`WS_EX_NOACTIVATE | WS_EX_TRANSPARENT`): no puede sacarte del juego.
- Se redibuja solo al cambiar un estado, y una vez por segundo si hay un cronómetro visible.
- Tapa la esquina elegida; se puede cambiar de esquina y ajustar la opacidad.
- Si ese monitor se desconecta, pasa a `hidden`. Nunca salta encima del juego.
- No debería afectar a los FPS del monitor objetivo. **[A validar]** en la Fase 3, comparando tiempos de fotograma con y sin HUD.

## 9. Casos borde

### 9.1 Multilínea

Con hooks no hay problema: `UserPromptSubmit` solo existe si el prompt se envió. En la capa de `Enter` se comprueban los modificadores, se aplica una regla por app (en algunas `Ctrl+Enter` sí envía), se descarta el IME activo y se consulta por UIA si el campo está vacío. Si no se puede saber, **no** dispara.

### 9.2 Pestañas y paneles de Windows Terminal

El problema: una sola ventana y a menudo un solo proceso para todas las pestañas. Ni el PID ni el HWND bastan, y Windows no ofrece una tabla de "sesión → pestaña".

**Identidad de sesión:** `source + session_id`. `WT_SESSION` es una pista para reconocer el mismo panel, no una prueba, porque los procesos hijos la heredan.

**Vincular sesión y pestaña:**

1. **Correlación con `Enter` (principal).** Al pulsar `Enter`, tú estás en esa pestaña. Se anotan ventana, pestaña seleccionada y panel enfocado. Cuando llega `UserPromptSubmit`, se asocia al `Enter` más reciente (menos de 2 s) de una terminal compatible con su árbol de procesos. Se refuerza con cada prompt.
2. **Marca temporal en el título.** Si hay ambigüedad, Claude Code puede escribir un título único mediante `terminalSequence`, admitido en Windows [Comprobado]. UIA busca la pestaña que lo muestra. Para Codex sirve `AttachConsole` + `SetConsoleTitle` [Comprobado con un programa de prueba]. El título de la pestaña sigue al panel activo; el nombre del `TermControl` es el del perfil y no sirve para distinguir paneles.
3. **Manual:** "vincular esta pestaña" desde el HUD.

**Volver:** `SelectionItemPattern.Select()` en la pestaña y `SetFocus()` en el panel [Comprobado: 40 de 40, 54 ms de mediana; [detalle](prueba-pestanas-wt.md)]. Los identificadores de UIA se mantienen al cambiar de pestaña y al cerrar otra; falta probar al reordenarlas o separarlas. Si caduca, se desvincula y se reaprende.

**Degradación:** panel → pestaña → ventana, con aviso en el HUD. Nunca se selecciona una pestaña dudosa: ante la duda, solo la ventana.

### 9.3 Ventanas elevadas

Los perfiles elevados afectan a: enviar teclas, recibir Raw Input, leer UIA y dar foco. `SendInput` además **no informa** de que UIPI lo bloqueó.

- Se consulta la elevación de cada ventana al vincularla y el HUD muestra un escudo.
- Opciones claras: **(a)** quitar `elevate` del perfil usado para los agentes, o **(b)** "Reiniciar SwapSkreen como administrador".
- Nunca se eleva por su cuenta. Los hooks siguen funcionando, así que los estados serán correctos aunque el cambio no sea posible.

**Elegida: (a)**, un perfil sin `elevate` para los agentes. Un agente de IA con permisos de administrador tiene mucho más alcance del que suele necesitar.

### 9.4 Resto

| Caso | Solución |
|---|---|
| Cierre del juego | Espera sobre el proceso, sin sondeo. Se limpia el enlace, se cancela la secuencia y se sigue en dev. Al reabrirlo, el perfil lo reconoce |
| Muerte del agente | Se vigila el PID. Se elimina sin robar el foco. El modo "Todos" se reevalúa |
| HWND reciclado | Se valida HWND + PID + hora de inicio antes de cada acción |
| Agente `BUSY` eterno | A los 30 min sin eventos se marca "sin señal" y deja de bloquear. No dispara ningún retorno |
| Alt+Tab ajeno al flujo | Contexto `AWAY`: se cancela la secuencia, no se mueve nada y los avisos quedan en el HUD. Solo un atajo o clic tuyo cambia de ventana |
| Windows bloqueado | `WTSRegisterSessionNotification`. Al desbloquear, los pendientes se muestran, pero no hay cambio automático hasta una nueva transición |
| Suspensión del equipo | Los temporizadores vencidos se descartan |
| Cambio en curso y nuevo evento | Se encola. Nunca hay dos secuencias a la vez |
| Atajo ocupado | Se detecta al registrar y se pide otro |

`Ctrl+Alt` equivale a `AltGr` en el teclado español. `G`, `P`, `N`, `L` y `Z` no producen símbolos con `AltGr` en esa distribución, pero el editor de atajos avisará si eliges uno que sí, como `E` (€).

## 10. Anti-cheat

No hay inyección, lectura de memoria ni modificación de ejecutables. Aun así, **`SendInput` marca sus teclas como sintéticas y un anti-cheat puede ignorarlas o penalizarlas**; no se puede prometer lo contrario. En juegos online competitivos se recomienda "pausa nativa" o "sin pausa".

La suspensión de proceso exige abrir el proceso del juego con permisos especiales. Queda desactivada, con confirmación por perfil. Si se activa, el juego se reanuda al volver a él (también a mano), al salir de SwapSkreen y si la app falla.

**Vigilante.** Es otro proceso, creado antes de congelar, que espera en una tubería. Windows la cierra sea cual sea el final de SwapSkreen, y entonces reanuda el juego. Una marca en disco sirve de segunda red si también muere él: el juego se reanuda en el siguiente arranque.

## 11. Configuración de ejemplo

```toml
version = 1

[general]
target_monitor = '\\?\DISPLAY#EJEMPLO'   # vacío: el principal

[automation]
mode = "adaptive"                # adaptive | all | immediate
grace_ms = 3000
reevaluate_after_idle_ms = 8000
visible_read_ms = 15000
user_active_ms = 60000           # sin entrada durante este tiempo, la lectura no avanza
return_policy = "first"          # first | all
approval_always_interrupts = true

[hud]
monitor = ""                     # donde lo dejes; vacío: el objetivo
in_game = "hidden"               # hidden | secondary; solo si está en el objetivo
secondary_monitor = ""
secondary_corner = "top-right"
opacity = 95
collapsed = false
task_titles = true               # en qué trabaja cada agente
x = 1.0                          # 0 izquierda, 1 derecha
y = 1.0

[hotkeys]
force_game = "Ctrl+Alt+G"
toggle_automation = "Ctrl+Alt+P"
next_ready = "Ctrl+Alt+N"
mark_read = "Ctrl+Alt+L"
postpone_return = "Ctrl+Alt+Z"
return_no_pause = "Ctrl+Alt+X"

[[desktop_agents]]
id = "chatgpt-chat"
name = "ChatGPT Desktop (Chat)"
exe = "ChatGPT.exe"
section = "chat"
detection = "uia"                # uia | enter_visual
enabled = false                  # hasta la Fase 4

[[games]]
name = "Mi simulador"
exe = "simulador.exe"
title_pattern = ""
pause = "key"                    # key | native | none | suspend
pause_key = "Esc"
pause_delay_ms = 120
prewarn_ms = 1500                # opcional; sin él, el general
suspend_confirmed = false        # imprescindible para pause = "suspend"
resume_on_enter = false          # quitar la pausa al volver, si la puso SwapSkreen
resume_always = false
resume_key = ""                  # vacía: la misma de pausa
resume_delay_ms = 120
ignore_exes = []                 # actualizadores y lanzadores
min_window_width = 640
launch_path = 'C:\ruta\juego.lnk'
```

Se guarda de forma atómica. Si el archivo está dañado, se conserva una copia y se arranca con valores por defecto y la automatización pausada.

## 12. Verificación por fase

| Fase | Se da por buena cuando |
|---|---|
| **1** | 200 ciclos completos (ver abajo); ventanas del monitor 2 idénticas antes y después; RAM medida; prueba de pestañas y paneles documentada |
| **2** | Escenarios de §5 con reloj falso; sesiones reales de Claude Code y Codex en dos pestañas y en dos paneles; `Esc`, permiso concedido y permiso rechazado |
| **3** | Total residente < 50 MB y < 0,5 % de CPU durante 10 min en reposo; ajustes persistentes; HUD en monitor 2 sin efecto medible en el monitor 1 |
| **4** | UIA en apps reales, 8 h de uso continuado, bloqueo, cierre forzado y ventanas elevadas |

### Prueba de 200 ciclos de la Fase 1

Cada ciclo recorre `Terminal → Juego → tecla de pausa → Esclusa → Terminal` y exige:

| Qué se mide | Criterio |
|---|---|
| Los dos saltos de foco del retorno (Juego → Esclusa y Esclusa → Terminal) y el de ida, por separado | ≥ 99 % de ciclos con los tres verificados |
| Pausa | Recibida por el juego antes de perder el foco, en el 100 % |
| Teclas pulsadas durante la esclusa | **0** llegan a la terminal |
| Ventana ajena en primer plano entre los saltos | 0 veces |
| Parpadeo | Se muestrea la pantalla en cada fotograma compuesto. Solo puede verse el juego o la terminal; cualquier otro contenido (escritorio, negro, blanco) cuenta como parpadeo. Objetivo: 0 |

## 13. Riesgos principales

| Riesgo | Si falla |
|---|---|
| Activar pestaña o panel por UIA | Se vuelve a la ventana correcta y el HUD indica la pestaña |
| Windows deniega el foco | Escalera de §8.3 y, al final, un clic |
| Un juego ignora teclas sintéticas | Pausa nativa o sin pausa |
| Claude Code o Codex cambian sus hooks | El adaptador está aislado y el diagnóstico muestra el último evento recibido |

**Aprobado:** la Fase 1 empieza con una prueba pequeña y desechable de pestañas y paneles, la mayor incógnita.

## 14. Decisiones

1. Widget nativo y Tauri solo para ajustes, en lugar de Tauri para todo.
2. Un agente listo o esperando permiso impide el salto automático.
3. Esclusa de foco antes de entregar el teclado a la terminal.
4. HUD oculto durante el juego, con opción de mostrarlo pasivo en el monitor secundario.
5. Aviso previo de 1,5 s activado por defecto.
6. Prioridad de permisos activada por defecto.
7. Subagentes en marcha mantienen al agente en `BUSY`; los procesos de shell no.
8. El `BUSY` provisional por teclado no provoca saltos.
9. Un panel visible se da por leído a los 15 s.

## 15. Qué necesita la Fase 1

- Instalar **Rust** (`rustup`) y **Visual Studio Build Tools** con C++ y el SDK de Windows; ocupan varios GB. Aprobado.
- Inicializar un repositorio git en esta carpeta.

## Fuentes

- Hooks de Claude Code: <https://code.claude.com/docs/en/hooks>
- Hooks de Codex: <https://developers.openai.com/codex/hooks>
- Restricciones de foco: <https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setforegroundwindow>
- Soporte de .NET: <https://dotnet.microsoft.com/platform/support/policy/dotnet-core>
