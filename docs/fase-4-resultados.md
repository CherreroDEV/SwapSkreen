# Fase 4: resultados

Fecha: 2026-12-31 · Rama `fase-4-uia-pulido` · Versión 1.0.0, **pendiente de fusionar**

HUD con señales animadas y títulos de tarea, apps de escritorio, respaldo genérico, arranque con Windows, estrés y empaquetado.

## Regresión con los programas del paquete

| Prueba | Resultado |
|---|---|
| Automáticas (`cargo test --workspace`) | 175 |
| `phase3live`: HUD entre monitores, ajustes en caliente, juego congelado | 25 de 25 |
| `phase3`, HUD oculto / aparcado | 19 de 19 / 20 de 20 |
| `phase2` | 23 de 23 |
| `generic`: respaldo con Edge y ventana tapada | 5 de 5 |
| `stress`: bloqueo, suspensión, cierres forzados y avalancha | 19 de 19 |
| `panel.mjs`: panel real | 31 de 31 |
| Banco de la Fase 1 | 15 de 15; 0 teclas en la terminal, 0 parpadeos |

En una pasada anterior, `phase3live` no consiguió arrastrar el HUD. No se repitió en 4 ejecuciones completas ni en 18 arranques en frío. Hipótesis sin confirmar: una notificación de Windows tapaba el HUD, que empieza en esa misma esquina. La prueba ahora lo detecta y lo dice.

## Aplicaciones reales

- **Claude Desktop, Chat:** inicio y final detectados con la ventana tapada, como un solo agente y sin mezclarse con Code.
- **ChatGPT Desktop, «Trabaja con Codex»:** por los hooks de Codex. Sus sesiones internas ya no aparecen como agentes.

- **ChatGPT Desktop, chat normal:** tres respuestas reales en chats temporales.
  - Inicio y final detectados con la ventana tapada, como un solo agente y sin duplicado de Codex.
  - Al pasar a un chat nuevo a media respuesta, vuelve a reposo: no dice que ha terminado.
  - Con el modo cambiado a Codex, el lector calla.
  - La primera respuesta corrigió la regla inicial: el cuadro de texto cambia de nombre durante el chat, así que decide el botón de modo.
  - Cada consulta tarda unos 33 ms.

## Consumo

| | Medido |
|---|---|
| Reposo, 10 minutos | 25,0 MB de máximo, 7,0 privados; 47 ms de CPU, 0,008 % de un núcleo |
| HUD con un agente trabajando | 0,2 % de un núcleo |
| HUD con todo terminado | 0 % |
| 30 minutos, 12 agentes y 115 187 sucesos | 13,6 → 14,9 MB privados; identificadores estables; 0 % al acabar |
| Claude Desktop mientras se le sigue | Sin diferencia apreciable: −0,3 puntos de un núcleo, dentro del ruido |

La medida de reposo es del paquete anterior a añadir el chat de ChatGPT, que está apagado por defecto. La de Claude es con su pestaña Code delante, que se consulta cada 3 s. Con Chat se consulta cada 1 a 1,5 s; consultando cada 0,5 s costaba 6 puntos. **No se ha medido** cuánta memoria añade activar su accesibilidad, porque ya estaba activa.

## Errores encontrados por estas pruebas

1. Un agente ya en marcha al abrir SwapSkreen podía quedar sin localizar.
2. Cada sesión nueva dejaba un hilo vigilando el mismo proceso.
3. Un mensaje justo después de salir del juego podía perder su salto.
4. La suspensión del equipo no se trataba.
5. La copia instalada del relé no se actualizaba.

## Empaquetado

- `tools\build.ps1` genera `dist` desde cero y se detiene si algún programa contiene rutas personales.
- Desde un clon nuevo de GitHub, `swapskreen.exe`, `swapskreenw.exe` y `swap-hook.exe` salen idénticos byte a byte. El panel (Tauri) cambia en cada compilación.
- Arranque con Windows: alta y baja comprobadas en el registro real, sin dejar restos.

## Sin comprobar

- Bloquear y suspender el equipo de verdad: se han simulado con los mismos mensajes que envía Windows.
- Ventanas elevadas reales y «Reiniciar como administrador»: necesitan aceptar el aviso de Windows.
- La sesión de 8 horas de uso real (§12 de la especificación).
- Métodos de escritura (IME) reales en el respaldo; la lógica tiene pruebas automáticas.
- Claude y ChatGPT Desktop en otros idiomas: se reconocen los textos en español y en inglés, pero solo se ha probado en español.
- Una respuesta de ChatGPT de varios minutos con la ventana tapada; las probadas duraron menos de 10 s.
