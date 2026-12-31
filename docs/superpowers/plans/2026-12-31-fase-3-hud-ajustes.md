# Fase 3: HUD, bandeja y ajustes. Plan de implementación

Estado: **aprobado**, con dos requisitos añadidos (lanzador y reanudación).

**Objetivo:** ver y controlar SwapSkreen sin terminal: HUD nativo, icono de bandeja y panel de ajustes bajo demanda.

**Arquitectura:** el HUD recibe un modelo ya calculado y devuelve órdenes; no conoce el motor. El núcleo es el único que escribe `config.toml`. El panel es otro proceso: su parte Rust habla con el núcleo y la página web nunca ve el token.

**Especificación:** `docs/fase-0-arquitectura.md` (§6.4 bis, §7, §8.4, §9.3, §10, §11)

## Restricciones globales

- Residente (núcleo + HUD + bandeja) < 50 MB de RAM y < 0,5 % de CPU en 10 min de reposo.
- El HUD nunca toma el foco. Oculto en el juego por defecto; en el Monitor 2 es pasivo y los clics lo atraviesan.
- Sin orígenes remotos en la CSP, ni actualizador, ni telemetría.
- Elevar solo a petición del usuario. `suspend` solo con confirmación por perfil.
- El `BUSY` provisional sigue sin provocar saltos. Las pruebas de las Fases 1 y 2 siguen pasando.

## Entorno comprobado

| | Estado |
|---|---|
| Node 26.15, npm 11.21, WebView2 159, Rust 1.101, Build Tools | Instalados |
| CLI de Tauri | No está y no hace falta: se compila con `cargo build`. Se reconsidera al empaquetar (Fase 4) |
| Dependencias de Tauri 2.13 (Rust) | Unos 370 paquetes en el archivo de bloqueo; cerca de 220 se usan en Windows |
| `typescript`, `esbuild`, `@tauri-apps/api` (npm, solo en `apps/settings`) | Unos 50 MB |

Nada se instala de forma global. La caché de Cargo y la carpeta de compilación pueden ocupar varios GB (estimación).

## Decisiones que completan la especificación

1. **Dibujo:** Direct2D por software sobre ventana con transparencia (`UpdateLayeredWindow`), para no cargar el controlador de la GPU en un proceso residente. Se mide antes de seguir.
2. **Avisos del `PREWARN`:** siempre en el monitor objetivo, también con el HUD aparcado en el Monitor 2, porque ahí es pasivo y no admite clics.
3. **Ratón capturado:** muchos juegos no dejan llegar al botón. Se añade el atajo `return_no_pause` (`Ctrl+Alt+X`), equivalente a "Volver sin pausar". Posponer ya tiene `Ctrl+Alt+Z`.
4. **Sin consola:** `swapskreen.exe` sigue siendo la versión de terminal. `swapskreenw.exe`, con el mismo código, arranca sin consola y escribe `logs\swapskreen.log` (1 MB como máximo, solo metadatos).
5. **Guardado:** la revisión de `/v1/config` es el hash del archivo. Si lo editaste a mano entretanto, `PUT` responde `409` y no lo pisa. Se guarda `config.toml.bak`. Los comentarios del archivo se pierden al guardar desde el panel.
6. **`--game`** crea un perfil temporal que nunca se guarda.
7. **Panel compilado aparte** del workspace, para que Tauri no afecte al núcleo ni a sus tiempos de compilación.
8. **Reiniciar como administrador:** la instancia nueva espera a que la vieja termine. Si cancelas el aviso de Windows, todo sigue igual. Los agentes reaparecen con su siguiente suceso.

### Lanzador de juegos

- **Cuándo sale:** al abrir `swapskreenw.exe` si no hay un juego conocido abierto ni se pasó `--game`. También desde la bandeja y el HUD.
- **Qué ofrece:** juegos recientes, "Elegir juego" (diálogo en el Escritorio) y "Ahora no" (modo escucha).
- **`.lnk`:** se lee su destino para saber qué ventana esperar, y se abre el propio acceso directo, para respetar argumentos y carpeta.
- **`.url`:** solo protocolos de lanzadores conocidos (`steam`, `com.epicgames.launcher`, `uplay`, `ubisoft`, `origin2`, `link2ea`, `battlenet`, `goggalaxy`). Una dirección web o `file:` se rechaza con un mensaje.
- **Qué ventana es la del juego:**
  1. la del `.exe` ya conocido por su perfil;
  2. una cuyo programa esté en la carpeta del juego (Steam y Epic la publican en sus manifiestos; en `.lnk` y `.exe` es la del destino);
  3. si no hay carpeta: una ventana nueva del monitor objetivo, grande, que dure 3 s y no sea de un lanzador ni de desarrollo. Se avisa de que es una suposición.
- Espera hasta 5 minutos. Si durante ese tiempo la ventana elegida se cierra y aparece otra válida, se corrige el perfil: era un lanzador o una pantalla de carga.
- **Si SwapSkreen es administrador**, el juego se abre a través del Explorador, para no contagiarle el permiso.
- `Game` gana `launch_path` y `last_played`.

### Reanudar al entrar

- `Game { resume_on_enter, resume_always, resume_key, resume_delay_ms }`. `resume_key` vacía usa `pause_key`; la espera es de 120 ms tras verificar el foco.
- La tecla se envía si SwapSkreen pausó el juego en el regreso anterior, o si `resume_always` está activo.
- **No** se envía en el primer salto, tras "Volver sin pausar", si el juego es otro proceso o si entraste a mano entretanto.
- Antes de enviarla se espera a que sueltes los modificadores (`Ctrl+Esc` abre Inicio) y se comprueba que el juego sigue delante.
- Con `native`, perder el foco cuenta como pausa salvo en "Volver sin pausar".
- El interruptor rápido del HUD y la bandeja vale para la sesión y no modifica el perfil.

## Puntos de revisión

1. `PUT` con un atajo ocupado: se conservan los atajos anteriores y se informa de cuál falla.
2. Cambiar el monitor objetivo durante una transición: se aplica al terminarla.
3. Desconectar el Monitor 2 con el HUD aparcado: se oculta, no salta sobre el juego.
4. SwapSkreen muere con el juego suspendido: el vigilante lo reanuda.
5. El Explorador se reinicia: el icono de bandeja vuelve a aparecer.

## Tareas

### 1. Configuración ampliada y motor en caliente
`swap-config`, `swap-core`
- `[hud] { in_game: hidden|secondary, secondary_monitor, secondary_corner, opacity, collapsed, x, y }`; `Game { prewarn_ms: Option<u64>, resume_on_enter, suspend_confirmed }`; `Pause::Suspend`; `hotkeys.return_no_pause`.
- `Engine::apply_settings(now, Settings)`; `Engine::set_prewarn(Option<Ms>)`; el `AgentView` incluye `read_ms`.
- Pruebas: el `config.toml` actual carga sin cambios; `suspend` sin confirmar es un error; bajar `grace_ms` durante la gracia no salta al instante; cambiar de política no repite avisos ya dados.

### 2. `GET/PUT /v1/config` y aplicación en caliente
`swap-ipc`, `apps/swapskreen`
- `GET` → `{rev, config}`; `PUT {rev, config}` → `200 {rev}`, `400`, `409` o `422 {field, error}`. Límite de 64 KB solo en esta ruta.
- Monitor, atajos, perfiles, sonido y tiempos se aplican sin reiniciar. Los atajos se registran todos o ninguno.
- Pruebas: conflicto de revisión, atajo ocupado con marcha atrás, persistencia tras reiniciar, perfil de `--game` no guardado.

### 3. `swap-hud`: modelo y distribución (sin Win32)
- `HudModel::from(...)`, `layout(&HudModel, scale) -> Layout`, `Layout::hit(x, y) -> Option<Action>`, `snap(rect, work) -> Rect`.
- Pruebas: imán con X negativa y escala de 150 %; 0, 1 y 12 agentes; botones correctos en `GRACE` y `PREWARN`; el aviso de administrador aparece si el juego o un agente están elevados y SwapSkreen no.

### 4. `swap-hud`: ventana y dibujo
- Primero, medir memoria con una píldora fija. Si supera 15 MB privados, revisar la decisión 1.
- Arrastrar, imán, plegar y recordar posición. Una actualización por segundo solo con cronómetro visible; el pulso y la cuenta atrás, a pocos fotogramas y solo mientras existan. Sin temporizadores en reposo u oculto.
- Prueba real: los clics no cambian la ventana activa; el modo pasivo deja pasar los clics.

### 5. Bandeja, versión sin consola y reinicio como administrador
- Tres iconos de estado (activo, en pausa, pendiente) y menú del alcance aprobado. Responde a `TaskbarCreated`.

### 6. Pausa por suspensión, reanudar al entrar y "Volver sin pausar"
- `suspend` con proceso vigilante; `resume_on_enter` solo si SwapSkreen envió la pausa y no hubo entrada después.
- Pruebas con el juego falso: matar SwapSkreen con el juego suspendido lo reanuda.

### 6 bis. Lanzador
`swap-win32::launch`, `swap-hud`, `apps/swapskreen`
- Pruebas: `.url` con protocolos permitidos y rechazados; manifiesto de Steam; elección entre ventanas candidatas; juego falso abierto desde un `.lnk` real y enlazado solo.

### 7. Panel de ajustes (requiere descargar Tauri)
`apps/settings`
- Cuatro secciones del alcance aprobado. Hooks: ver diff, instalar y desinstalar con el instalador existente. Claude Chat y ChatGPT Desktop, visibles como "disponible en Fase 4".
- El editor de atajos usa la distribución real del teclado para avisar de `AltGr`.
- Pruebas: `tsc` sin errores; cambios aplicados con el núcleo en marcha; con el núcleo cerrado lo explica y ofrece abrirlo; al cerrar no queda ningún proceso suyo.

### 8. Cierre
- Reposo de 10 min: RAM y CPU. Ajustes tras reinicio. `phase2.exe` 23 de 23 y prueba corta de la Fase 1.
- HUD oculto y aparcado, con el juego falso y con uno real. Tiempos de fotograma con y sin HUD.
- `docs/fase-3-resultados.md` y prueba del usuario con varios agentes.

Orden: 1, 3, 4, 5, 6 bis y la reanudación de 6; después 2, el resto de 6, 7 y 8.
