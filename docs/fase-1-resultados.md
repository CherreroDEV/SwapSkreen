# Fase 1: resultados

Fecha: 2026-12-31 · Windows 11 26200 · dos monitores 1920×1080 · Rust 1.101

## Prueba de aceptación: 200 ciclos

`Terminal → Juego → Esc → Esclusa → Terminal`, con Windows Terminal real sin elevar y un juego falso sin bordes.

| Criterio | Objetivo | Resultado |
|---|---|---|
| Ciclos con los tres saltos verificados | ≥ 99 % | **200 / 200** |
| Pausa recibida antes de perder el foco | 100 % | **200 / 200** |
| Teclas inyectadas que llegan a la terminal | 0 | **0** de 200 |
| Ventana ajena en primer plano | 0 | **0** en 600 cambios |
| Puntos de parpadeo | 0 | **0** en 1501 fotogramas, ninguno sin leer |
| Ventanas fuera del monitor objetivo | idénticas | **idénticas** (2 ventanas) |

- Ida: 6 ms de mediana, 13 ms de máximo.
- Vuelta: 568 ms de mediana, 720 ms de máximo. Casi todo son esperas elegidas: 170 ms de pausa y 300 ms de calma en la esclusa.
- El segundo peldaño de la escalera (entrada neutra) hizo falta en 99 de las 200 idas. `AttachThreadInput` no se usó nunca.
- Sin tecla de pausa (estrategia nativa): 25 / 25, 358 ms de mediana.

**Control negativo:** sin esclusa y con una ventana intrusa provocada, el banco detecta 4 teclas filtradas en 4 ciclos y 96 puntos ajenos. Los ceros de arriba no se deben a que no mire.

## Casos de fallo (4 pruebas con ventanas reales)

- Juego cerrado: error claro y sin tocar el handle.
- El usuario ya está en otra ventana: se cancela y no se envía ninguna tecla.
- `Shift` mantenido: se cancela antes de enviar la pausa.
- El usuario sale de la esclusa: se respeta su ventana.

## Consumo de `swapskreen run`

1,8 MB de memoria privada, 12,6 MB de conjunto de trabajo, 0 ms de CPU en 20 s de reposo, 234 KB de ejecutable. Todavía sin HUD, servidor local ni UI Automation.

## Límites de esta validación

- El juego es falso. Falta probar juegos reales, sobre todo los que leen el teclado por otras vías o usan pantalla completa exclusiva.
- La entrada de las pruebas es sintética. Falta el uso con teclado físico, aunque se simuló entrada de otro proceso.
- El detector de parpadeo mira 24 puntos por fotograma; no cubre la zona de la esclusa, la barra de título ni la de tareas.
- Las ventanas elevadas se rechazan antes de actuar. Está probado con datos simulados, no con una terminal elevada real.

## Repetir las pruebas

```powershell
cargo test
cargo test -p fake-game --test live -- --ignored --test-threads=1
cargo build --release
.\target\release\swap-bench.exe 200
```

La segunda y la última toman el foco del monitor principal. `swap-bench` usa el perfil "Git Bash" de Windows Terminal, que debe existir y no estar elevado.
