# Fase 3: resultados parciales

Fecha: 2026-12-31 · Estado: **en curso**. Hechos el HUD, la bandeja, el lanzador, la reanudación con `Esc` y `swapskreenw.exe`.

**Pendiente:** pausa por suspensión, `GET/PUT /v1/config` y cambios en caliente, panel Tauri, reposo de 10 minutos, tiempos de fotograma con y sin HUD, y prueba con un juego real.

## Pruebas

| Prueba | Resultado |
|---|---|
| Automáticas (`cargo test --workspace`) | 139 de 139 |
| `phase3.exe now`, HUD oculto | 19 de 19 |
| `phase3.exe secondary now`, HUD en el Monitor 2 | 20 de 20 |
| `phase2.exe` | 23 de 23, dos veces seguidas con la versión final |
| Banco de la Fase 1, 15 ciclos | 15 de 15; 0 teclas en la terminal, 0 parpadeos |
| Reposo de 45 s, HUD visible | 25,5 MB de conjunto de trabajo, 7 MB privados, 0 ms de CPU |

`phase3` usa juego y terminal falsos. Comprueba el selector, un `.lnk` real, el clic en el HUD sin perder el foco, el aviso en el Monitor 1, y que `Esc` se envía solo cuando SwapSkreen había pausado.

Sin comprobar en real: abrir un juego de Steam o Epic, menú de la bandeja, diálogo "Elegir juego", arrastrar el HUD y reiniciar como administrador.

## Fallo intermitente sin causa confirmada

En la primera ejecución de `phase2.exe` con el HUD, SwapSkreen siguió creyendo que el juego estaba delante y no hizo ningún cambio (15 fallos). No se ha podido reproducir: 24 secuencias de juego, aplicación y terminal, 65 arranques y otra ejecución completa pasaron bien.

El registro solo deja dos explicaciones: se perdió el aviso de Windows o se colgó el hilo que consulta UI Automation. Ahora se recupera de ambas y lo anota:

- `El observador de terminales no responde; lo reinicio.`
- `Cambio de ventana sin aviso de Windows; actualizo.`

Se comprobó provocando cada fallo (`SWAPSKREEN_FAULT=observador|avisos`, solo en compilaciones de depuración). **Si alguna de esas líneas aparece en `logs\swapskreen.log`, dirá cuál fue la causa.**

## Notas

- `config.toml` gana campos. Tras guardarse con esta versión, la de la Fase 2 ya no puede leerlo.
- Un juego sin carpeta propia (por ejemplo, un `.exe` suelto en el Escritorio) se reconoce por suposición, y el HUD lo avisa.
