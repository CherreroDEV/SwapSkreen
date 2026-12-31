# Fase 2: resultados

Fecha: 2026-12-31 · Claude Code 2.1.358 · Codex CLI 0.180.0 · Windows Terminal 1.25

**Cerrada** por el usuario tras su prueba real.

## Prueba real del usuario

- Los hooks y el flujo con `Liftoff Micro Drones.exe` responden como se esperaba.
- El juego llegó a ejecutarse como administrador. Windows impide entonces controlarlo desde una app normal; la Fase 3 lo avisará en el HUD.
- **Queda para la Fase 3:** probar a fondo varios agentes a la vez, con el HUD visible. Tampoco hay constancia por separado de la parte Codex de ChatGPT Desktop.

Salvo donde se indica, lo de abajo usa agentes falsos que invocan el relé real. La última ejecución de `phase2.exe`, con los cambios para apps de escritorio, pasó 23 de 23. Antes falló tres veces mientras se usaba el equipo: necesita que nadie toque teclado ni ratón.

## Claude Desktop, pestaña Code (aplicación real)

- Los hooks instalados llegan de sesiones reales, sin reiniciar la app.
- Con la ventana y una sesión reales, un juego falso y sucesos enviados con el relé instalado: el permiso devuelve a Claude Desktop, al confirmarse salta solo al juego, y vuelve al terminar aunque la ventana estuviera minimizada. 9 de 9 comprobaciones.
- La prueba usó el Monitor 2 como objetivo, porque la ventana estaba allí.
- Corregido gracias a la app real: la ventana no se localizaba si había una carpeta del Explorador abierta, y un agente que ya trabajaba aparecía en reposo.

## Motor con reloj falso

67 escenarios en `crates/swap-core/tests/scenarios.rs`: gracia adaptativa, cancelación al escribir en el segundo agente, `Esc`, permisos, modos Todos e Inmediato, cola, lectura en paneles divididos, bloqueo de sesión, cambios manuales, ventanas compartidas, otro monitor y prioridad entre capas.

Se comprobó que detectan errores rompiendo el motor a propósito en 10 puntos. La primera ronda dejó pasar 4 de 8 roturas, entre ellas la del `BUSY` provisional; se añadieron los escenarios que faltaban.

## Prueba completa (`phase2.exe`, 23 comprobaciones)

Windows Terminal real con dos paneles en una pestaña y un tercer agente en otra: 23 de 23 en dos ejecuciones consecutivas.

- Salto tras la gracia, y regreso al panel y a la pestaña exactos.
- Escribir en B cancela el salto de A; ocurre cuando B también queda ocupado.
- Tras responder a un permiso, 6 s sin saltar; salta al confirmarlo `PostToolUse`.
- Un agente sin leer en una pestaña oculta bloquea hasta marcarlo como leído.
- `Esc` durante la cuenta atrás la cancela.
- Ninguna tecla de pausa llegó a una terminal.

La prueba de la Fase 1 sigue pasando (15 de 15 ciclos, 0 parpadeos, 0 fugas).

## Coste

| | Medido |
|---|---|
| Relé, SwapSkreen en marcha | 13 ms de mediana, 18 de máximo |
| Relé, SwapSkreen cerrado | 7 ms |
| Relé, SwapSkreen terminado a la fuerza | 138 ms, hasta que se vuelva a abrir |
| App en reposo | 3 MB privados, 17 MB de conjunto de trabajo, 0 ms de CPU en 15 s |
| App durante la prueba | 3,8 MB privados, 21 MB de conjunto de trabajo, 1,7 % de un núcleo |

## Errores encontrados y corregidos por las pruebas

1. Una terminal recién abierta se ignoraba, porque Windows avisa del foco antes de que tenga título.
2. Enfocar el panel por UI Automation trae la ventana al frente y se saltaba la última comprobación de la esclusa. Ahora elegir panel y entregar el foco son dos pasos.
3. El hook podía adelantar al `Enter` que lo provocó y ese `Enter` cancelaba la cuenta atrás.
4. Crear UI Automation desde dos hilos a la vez fallaba a veces al arrancar.

## Límites conocidos

- Con varias ventanas de Terminal abiertas, un agente aparece "sin localizar" hasta su primer prompt.
- `codex exec` lanzado a mano en una terminal cuenta como un agente más. `claude -p` debería ignorarse por su variable de entorno; se probó simulándola.
- En Codex no hay duración de herramienta: si rechazas una y sigue con otra, puede quedar en "sin confirmar" hasta el fin del turno.
- La pausa por suspensión del equipo no se ha probado.
- `config.toml` se lee al arrancar; los cambios exigen reiniciar.

## Uso

```powershell
swapskreen run --game "parte del título o juego.exe"
swapskreen status
```

`run --dev` de la Fase 1 ya no existe: la ventana la indican los hooks. Para repetir la prueba: `.\target\release\phase2.exe` (toma el foco alrededor de un minuto).
