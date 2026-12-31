# Fase 4: apps de escritorio, mejoras del HUD y empaquetado. Plan

Estado: **aprobado**

**Objetivo:** seguir a ChatGPT y Claude Desktop (Chat) sin hooks, mostrar en qué trabaja cada agente y dejar SwapSkreen listo para instalar.

**Especificación:** `docs/fase-0-arquitectura.md` (§6.4 bis, §9.1, §12)

## Lo comprobado antes de planificar

| Hallazgo | Consecuencia |
|---|---|
| Claude Desktop muestra 15 elementos UIA en la primera consulta y 481 poco después | Su accesibilidad se activa al pedirla. Hay que reintentar, no rendirse |
| Se ven la pestaña activa (`RadioButton` «Code», seleccionado) y el botón «Detener» | Permite detectar el trabajo y callar cuando la pestaña es Code |
| El título de la ventana incluye el de la conversación («… — Claude») | El título sale gratis, sin recorrer el árbol |
| Recorrerlo entero tarda 95 ms | Se buscarán solo los elementos necesarios |
| Claude Code tiene los hooks `TaskCreated` y `TaskCompleted`. En Codex, `PostToolUse` cubre `update_plan` | Hay progreso contable real, sin adivinar |
| ChatGPT Desktop estaba cerrado | **Sin inspeccionar.** Es lo primero de su bloque |

## Decisiones

1. **Título de la tarea:** título de ventana o pestaña → resumen del prompt → carpeta. Se quitan símbolos de animación y el nombre de la app. En una ventana con varias conversaciones, el título solo se atribuye a la visible.
2. **Resumen del prompt.** Cambia la promesa actual de «nunca tus prompts»: la primera línea, hasta 36 caracteres, viajaría del relé a SwapSkreen por `127.0.0.1`.
   - Activado por defecto, como se pidió. Con la opción apagada, el relé ni siquiera lo envía.
   - Solo en memoria y solo en el HUD: no sale en registros, `status` ni `/v1/state`.
   - Se descarta si parece una clave o si el mensaje es automático (tareas programadas, subagentes).
   - README y especificación se actualizan en el mismo commit.
3. **Anillo de progreso** solo con dos tareas o más; en otro caso, ruedecita. Exige añadir dos hooks a Claude Code: el panel enseñará el cambio y lo aplicará el usuario.
4. **Animación** a 25 FPS solo con el HUD visible y algún agente `BUSY` o `WAITING_APPROVAL`. Quieta si Windows tiene las animaciones desactivadas o el agente no da señal.
5. **UIA desactivado por defecto**, por aplicación. Activa la accesibilidad de esa app, que puede gastar algo más; se mide y se muestra el dato en el panel.
6. **Terminado** significa que «Detener» desaparece durante 1,5 s con la app aún legible. Si no se reconoce lo que hay en pantalla, no se emite nada.
7. **Arranque con Windows:** desactivado por defecto; clave `Run` del usuario, sin permisos de administrador.
8. **Binarios sin rutas personales:** Rust incrusta la ruta del compilador. Se eliminará con `--remap-path-prefix` y se comprobará.

## Riesgo principal

**Con el juego delante, la ventana del agente queda tapada**, y una app basada en Chromium puede dejar de actualizarse. Si pasa, no se vería el final. Se prueba **antes de escribir el adaptador**. Alternativas: vigilar el título o consultar la app más despacio. Si ninguna sirve, esa app tendrá solo seguimiento cuando esté visible, y se dirá claramente.

### Resultado del ensayo

Una pregunta real en cada app, con la ventana tapada del todo mientras respondía.

| | Claude Desktop, Chat | ChatGPT Desktop |
|---|---|---|
| Inicio | «Detener respuesta» a los 0,2 s | Hook de Codex, en menos de 1,3 s |
| Final con la ventana tapada | Detectado a los 8,7 s; confirmado al destaparla | Hook, a los 32 s; coincide con la hora de su registro de sesión |
| Accesibilidad | 141 a 368 elementos, siempre legible | 12 elementos (solo el marco) hasta después de usar la ventana; luego 381 |
| Sección | Dirección interna: `/chat/…` y `/new` son Chat | Una sola: «Trabaja con Codex» |

**Decisiones**

- **Claude Chat:** adaptador UIA. La sección se decide por la dirección interna, sin depender del idioma.
- **ChatGPT Desktop:** hooks de Codex. No se añade un adaptador UIA: sería menos fiable y duplicaría agentes.
- **Agente fantasma:** al terminar, ChatGPT abre una sesión interna de unos 2 s que aparecía como un agente ocupado. No deja archivo de sesión; el relé descarta los hooks de Codex con `transcript_path` nulo. Comprobado con la app real: una sola sesión en 70 s, y antes aparecían dos.

**Con SwapSkreen completo y las apps reales:** Claude Chat pasó de reposo a trabajando y a listo con la ventana tapada, como un solo agente y sin mezclarse con una sesión de Code activa en la misma ventana.

**Fallo encontrado:** un agente ya en marcha al abrir SwapSkreen quedaba sin localizar si lo primero que llegaba era un prompt. Corregido y añadido a `phase3`.

**Sin medir:** cuánto gasta de más Claude Desktop con la accesibilidad activada.

## Hitos

Un commit y `push` por bloque verificado, en `fase-4-uia-pulido`.

- [x] **1. HUD: ruedecita, anillo, tick y aviso.** Pruebas de cuándo se anima y cuándo se para; CPU con un agente trabajando y en reposo.
- [x] **2. Títulos y progreso.** `swap-hook`, `swap-adapters`, `swap-core`, `swap-hud`, opción en el panel. Pruebas: el texto no aparece en registros, disco ni `/v1/state`; con la opción apagada no sale del relé.
- [x] **3. Ensayo de apps tapadas** en Claude Desktop y ChatGPT Desktop. Decide el diseño de 4 y 5.
- [x] **4. Claude Desktop, Chat.** Deduplicación estricta con Code.
- [x] **5. ChatGPT Desktop, por hooks.** Sesiones internas descartadas. Ventana flotante excluida; convivencia con su `codex.exe`.
- [x] **6. Respaldo genérico** por ventana: `Enter` y cambio visual, con multilínea, IME y campo vacío. Desactivado por defecto.
- [x] **7. Panel:** gestión real de `[[desktop_agents]]` y arranque con Windows.
- [x] **8. Estrés:** (sesión de 8 horas pendiente, con el uso real) 30 minutos acelerados con agentes mezclados, cierres forzados y bloqueo; después, la sesión de 8 horas de §12 mientras se usa el equipo.
- [x] **9. Empaquetado:** `dist` limpio desde un clon nuevo, con sumas SHA-256, y guía de instalación.
- [x] **10. Cierre:** regresión de las Fases 1 a 3 y 10 minutos en reposo.

## Lo que necesita al usuario

- Dejar abiertos ChatGPT Desktop y Claude Desktop (pestaña Chat) y permitir una pregunta de prueba en cada uno.
- Bloquear y suspender el equipo una vez, y aceptar el aviso de administrador para probar ventanas elevadas.
- Aplicar los dos hooks nuevos desde el panel.
