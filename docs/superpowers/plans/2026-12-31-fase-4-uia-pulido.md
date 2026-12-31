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

**Primer ensayo con Claude Desktop** (ventana cubierta del todo durante 14 s): el árbol sigue legible, 536 elementos, «Detener» se ve en 14 de 14 consultas y buscarlo cuesta 15 ms. **Falta lo decisivo:** ver desaparecer «Detener» con la ventana tapada. En ese ensayo el contenido no cambiaba ni a la vista.

## Hitos

Un commit y `push` por bloque verificado, en `fase-4-uia-pulido`.

- [x] **1. HUD: ruedecita, anillo, tick y aviso.** Pruebas de cuándo se anima y cuándo se para; CPU con un agente trabajando y en reposo.
- [x] **2. Títulos y progreso.** `swap-hook`, `swap-adapters`, `swap-core`, `swap-hud`, opción en el panel. Pruebas: el texto no aparece en registros, disco ni `/v1/state`; con la opción apagada no sale del relé.
- [ ] **3. Ensayo de apps tapadas** en Claude Desktop y ChatGPT Desktop. Decide el diseño de 4 y 5.
- [ ] **4. Claude Desktop, Chat.** Deduplicación estricta con Code.
- [ ] **5. ChatGPT Desktop.** Ventana flotante excluida; convivencia con su `codex.exe`.
- [ ] **6. Respaldo genérico** por ventana: `Enter` y cambio visual, con multilínea, IME y campo vacío. Desactivado por defecto.
- [ ] **7. Panel:** gestión real de `[[desktop_agents]]` y arranque con Windows.
- [ ] **8. Estrés:** 30 minutos acelerados con agentes mezclados, cierres forzados y bloqueo; después, la sesión de 8 horas de §12 mientras se usa el equipo.
- [ ] **9. Empaquetado:** `dist` limpio desde un clon nuevo, con sumas SHA-256, y guía de instalación.
- [ ] **10. Cierre:** regresión de las Fases 1 a 3 y 10 minutos en reposo.

## Lo que necesita al usuario

- Dejar abiertos ChatGPT Desktop y Claude Desktop (pestaña Chat) y permitir una pregunta de prueba en cada uno.
- Bloquear y suspender el equipo una vez, y aceptar el aviso de administrador para probar ventanas elevadas.
- Aplicar los dos hooks nuevos desde el panel.
