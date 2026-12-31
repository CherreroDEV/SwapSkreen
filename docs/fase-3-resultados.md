# Fase 3: resultados

Fecha: 2026-12-31 · Rama `fase-3-hud-ajustes`

HUD nativo, bandeja, lanzador, ajustes en caliente, pausa por suspensión y panel Tauri.

## Criterios de cierre

| Criterio | Objetivo | Medido en 601 s, 60 muestras |
|---|---|---|
| RAM, conjunto de trabajo | < 50 MB | 24,9 MB de máximo |
| RAM privada | | 7,1 MB de máximo, 6,8 al final |
| CPU | < 0,5 % | 16 ms en total: 0,003 % de un núcleo |
| Procesos del panel tras cerrarlo | 0 | 0 |

Un solo proceso reúne núcleo, HUD visible y bandeja. Medido en reposo, sin agentes ni juego, después de abrir y cerrar el panel.

## Pruebas con la versión final

| Prueba | Resultado |
|---|---|
| Automáticas (`cargo test --workspace`) | 149 |
| `phase3live`: HUD entre monitores, ajustes en caliente, juego congelado | 25 de 25, dos veces |
| `phase3` con HUD oculto / aparcado | 19 de 19 / 20 de 20 |
| `tools/panel-test/panel.mjs`: panel real | 25 de 25 |
| `phase2` | 23 de 23 |
| Banco de la Fase 1 | 15 de 15; 0 teclas en la terminal, 0 parpadeos |

Usan juego y terminal falsos, y configuración aislada. Se arrastra el HUD con el ratón hasta el Monitor 2 (X = −1920), se comprueba que se pega al borde y que sigue allí tras reiniciar.

**Prueba del usuario:** `swapskreenw.exe` probado a mano; Liftoff se abrió desde su acceso directo y se enlazó en 2 s.

## Errores encontrados por estas pruebas

1. Un juego descongelado no contaba como reanudado: si se volvía en menos de 3 s, ya no se congelaba.
2. Al activar a mano un juego congelado, Windows no declara ninguna ventana activa y el juego seguía parado. Ahora se detecta.
3. El selector podía abrirse sin teclado si la última pulsación fue de otro programa.
4. El panel seguía mostrando un valor rechazado.

## Fallo intermitente sin causa confirmada

Una ejecución de `phase2` dejó a SwapSkreen creyendo que el juego seguía delante. No se ha reproducido desde entonces. Se recupera solo de las dos causas posibles y lo anota en `logs\swapskreen.log`:

- `El observador de terminales no responde; lo reinicio.`
- `Cambio de ventana sin aviso de Windows; actualizo.`

## Sin comprobar

- Congelar un juego real, y juegos de Steam o Epic desde el lanzador. Un anti-cheat puede sancionar la suspensión: no debe probarse con GTA V ni con juegos online.
- Tiempos de fotograma de un juego real con y sin HUD en el otro monitor.
- Plutonium: la elección de ventana está probada con ventanas simuladas.
- Reiniciar como administrador.
- Monitores con escalas distintas.

## Límites

- El vigilante no protege si se cierran a la vez él y SwapSkreen; el juego se reanuda al volver a abrir SwapSkreen.
- Guardar desde el panel elimina los comentarios de `config.toml`; queda `config.toml.bak`.
- La detección de anti-cheat busca nombres conocidos junto al juego. No encontrar ninguno no garantiza nada.
- El panel usa WebView2, unos 355 MB repartidos en 7 procesos mientras está abierto y ninguno al cerrarlo.

## Uso

```powershell
.\tools\build.ps1      # compila todo en dist\
.\dist\swapskreenw.exe
```
