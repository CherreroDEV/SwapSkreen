# SwapSkreen

Juega mientras tus agentes de IA trabajan, **en el mismo monitor**.

SwapSkreen es una aplicación para Windows 11 que cambia sola entre tus agentes de programación (Claude Code, Codex CLI) y un juego o simulador. Cuando todos están ocupados, te lleva al juego. Cuando uno termina o pide permiso, pausa el juego y te devuelve a su ventana, pestaña y panel exactos.

- **Todo ocurre en un monitor.** El otro no se toca.
- **Funciona sin conexión.** Sin telemetría, sin cuentas y sin servicios externos.
- **Ligera.** Medido en 10 minutos de reposo: 25 MB de RAM y 0,008 % de un núcleo.
- **Respeta los juegos.** No inyecta código ni lee su memoria.

## Qué agentes sigue

| Agente | Cómo |
|---|---|
| Claude Code, en terminal o en Claude Desktop | Hooks |
| Codex CLI | Hooks |
| ChatGPT Desktop, «Trabaja con Codex» | Los mismos hooks de Codex |
| Claude Desktop, pestaña Chat | Lee en su ventana si está respondiendo. Se activa en Ajustes |
| ChatGPT Desktop, chat normal | Igual. Se activa en Ajustes, aparte del anterior |
| Chats en el navegador y otras apps | Último recurso, por ventana: tecla de envío y quietud de la imagen. Se activa en Ajustes |

## Cómo funciona

1. Los *hooks* de Claude Code y Codex avisan de cada cambio: trabajando, esperando permiso, terminado.
2. Un motor decide cuándo saltar. No lo hace si estás escribiendo o si queda algo por leer.
3. Antes de volver avisa, pausa el juego y absorbe las teclas que estuvieras pulsando, para que ninguna apruebe un permiso por accidente.

Un HUD pequeño muestra en qué trabaja cada agente y su estado, y un icono en la bandeja da acceso al resto.

| Atajo | Acción |
|---|---|
| `Ctrl+Alt+G` | Ir al juego |
| `Ctrl+Alt+N` | Ir al siguiente agente listo |
| `Ctrl+Alt+L` | Marcar como leídos |
| `Ctrl+Alt+Z` | Posponer el regreso |
| `Ctrl+Alt+X` | Volver sin pausar |
| `Ctrl+Alt+P` | Pausar o activar SwapSkreen |

## Instalar y usar

**[Descargar la última versión](https://github.com/NerfOneR/SwapSkreen/releases/latest)**: un `.zip` con cuatro programas que se descomprime donde quieras, sin instalador ni administrador. No están firmados, así que Windows SmartScreen puede avisar la primera vez; puedes comprobar sus sumas SHA-256 o compilarlo tú (abajo).

1. Abre `swapskreenw.exe` y elige un juego: `.exe`, acceso directo o enlace de Steam o Epic. Úsalo en **ventana sin bordes**.
2. En **Ajustes → Agentes y hooks**, instala los hooks de Claude Code y Codex. Verás los cambios antes de aplicarlos y se guarda una copia de tu archivo.
3. En Codex, escribe `/hooks` y aprueba los de SwapSkreen. Hasta entonces los ignora. Con eso también funciona ChatGPT Desktop en «Trabaja con Codex».
4. Para seguir la pestaña Chat de Claude Desktop o el chat normal de ChatGPT Desktop, marca **Seguir** en cada uno, en esa misma página.
5. Si quieres que se abra con Windows, actívalo en **Ajustes → Flujo, atajos y sonido**.

La **[guía completa](docs/guia.md)** explica el uso diario, los problemas habituales, cómo actualizar y cómo **desinstalar sin dejar restos**. También va dentro del paquete como `LEEME.md`.

## Compilar

Necesitas Windows 11 con WebView2 (viene incluido), y:

- [Rust](https://rustup.rs) estable, probado con 1.101
- Visual Studio Build Tools, con C++ y el SDK de Windows
- [Node.js](https://nodejs.org), probado con 26
- PowerShell 7

```powershell
.\tools\build.ps1
```

Descarga las dependencias la primera vez y deja en `dist` el paquete limpio, con sus sumas SHA-256. El script elimina las rutas del equipo donde se compila y se detiene si encuentra alguna. Con el mismo código y las mismas herramientas, `swapskreen.exe`, `swapskreenw.exe` y `swap-hook.exe` salen idénticos byte a byte; el panel de ajustes, que usa Tauri, cambia en cada compilación.

| Programa | Uso |
|---|---|
| `swapskreenw.exe` | El de uso diario: HUD, bandeja y selector de juegos |
| `swapskreen.exe` | Lo mismo desde una terminal, con diagnóstico (`status`, `windows`, `monitors`) |
| `swapskreen-settings.exe` | Panel de ajustes; se abre desde el HUD o la bandeja |
| `swap-hook.exe` | Lo ejecutan los hooks de los agentes |

## Estado

| Fase | Contenido | Estado |
|---|---|---|
| 0 | [Arquitectura](docs/fase-0-arquitectura.md) | Aprobada |
| 1 | Cambio de ventana fiable ([resultados](docs/fase-1-resultados.md)) | Terminada |
| 2 | Motor adaptativo y hooks ([resultados](docs/fase-2-resultados.md)) | Terminada |
| 3 | HUD, bandeja, lanzador y ajustes ([resultados](docs/fase-3-resultados.md)) | Terminada |
| 4 | Apps de escritorio, estrés y empaquetado ([resultados](docs/fase-4-resultados.md)) | Terminada |

## Avisos

- **Administrador.** Windows no deja que un programa normal controle ventanas de administrador. El HUD lo avisa. Lo mejor es usar un perfil de terminal sin elevar.
- **Anti-cheat.** Las teclas que envía SwapSkreen son sintéticas, y un anti-cheat puede ignorarlas o penalizarlas. La opción de congelar el proceso del juego viene desactivada: **no la uses en juegos online ni con anti-cheat**.
- **Privacidad.** Todo se queda en tu equipo. Los hooks envían a `127.0.0.1` el estado, la carpeta del proyecto, los procesos y cuántas tareas hay hechas. Nunca las respuestas ni los argumentos.
  - Para mostrar en qué trabaja cada agente, también envían **el principio de tu mensaje, como mucho 36 letras**, o el nombre de la sesión. SwapSkreen lo guarda solo en memoria: no lo escribe en disco ni en el registro, y descarta lo que parezca una clave.
  - Si lo apagas en **Ajustes → Monitores y HUD**, ninguna parte del mensaje sale del hook.

## Estructura

```text
crates/swap-core       motor de decisiones, sin dependencias de Windows
crates/swap-win32      ventanas, foco, entrada, lanzador y suspensión
crates/swap-adapters   traducción de los hooks y su instalador
crates/swap-ipc        servidor y cliente locales
crates/swap-config     config.toml
crates/swap-hud        HUD y bandeja (Direct2D)
apps/swapskreen        aplicación residente
apps/swap-hook         relé de los hooks
apps/settings          panel de ajustes (Tauri)
tools                  compilación, juego falso y pruebas completas
```

```powershell
cargo test --workspace
```

Las pruebas completas de `tools` toman el control del teclado y del ratón mientras duran.

## Licencia

[MIT](LICENSE). Los programas incluyen software de terceros; sus licencias van en el paquete, en `THIRD-PARTY-NOTICES.txt`, que se genera al compilar.

## Capturas del programa

<img width="414" height="265" alt="image" src="https://github.com/user-attachments/assets/11c68522-b804-4340-ae6c-80386d1232be" />
<img width="984" height="754" alt="image" src="https://github.com/user-attachments/assets/f363a6f4-212d-4256-b48d-706c53a58a1f" />
