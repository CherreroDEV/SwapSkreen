# Fase 1: núcleo Win32, plan de implementación

**Objetivo:** cambiar de forma fiable entre una ventana dev y un juego en el mismo monitor, con pausa y esclusa de foco.

**Arquitectura:** `swap-win32` contiene toda la interacción con Windows; un ejecutable de consola la usa; `fake-game` y `swap-bench` la prueban de extremo a extremo. La máquina de estados llega en la Fase 2.

**Stack:** Rust estable, edición 2024, crate `windows` 0.101.

**Especificación:** `docs/fase-0-arquitectura.md` (§8, §9.3, §12)

## Restricciones globales

- Sin inyección, sin leer memoria de otros procesos, sin red.
- Ventanas fuera del monitor objetivo: ninguna llamada de posición, foco u orden.
- `AttachThreadInput` nunca con juegos.
- No modificar ajustes globales de Windows.

## Puntos de revisión

1. El juego se cierra a mitad del retorno: error claro, ningún handle reutilizado.
2. El usuario cambia de ventana durante la secuencia: se cancela y no se envía ninguna tecla.
3. Modificador pulsado al pausar (`Ctrl+Esc` abriría Inicio): se espera; si no se suelta, se cancela.
4. Ventana elevada: se detecta antes de intentar enviar teclas.
5. Monitor secundario con coordenadas negativas: pertenencia correcta.

## Tareas

- [ ] **1. Monitores, procesos y ventanas** (`monitor.rs`, `process.rs`, `window.rs`)
  - `monitor::enumerate() -> Result<Vec<Monitor>>`, `monitor::of_window(hwnd) -> isize`
  - `WindowRef { hwnd, pid, started_at }`, `WindowRef::is_valid()`, `window::list()`
  - Pruebas: rectángulos con X negativa; referencia inválida tras cerrar el proceso.
- [ ] **2. Entrada** (`input.rs`)
  - `KeyCombo::parse(&str)`, `send_combo(&KeyCombo, hold)`, `any_key_down()`, `wait_modifiers_up(max)`
  - Pruebas: `Esc`, `P`, `Space`, `F9`, `Ctrl+Shift+P`; rechazo de texto inválido.
- [ ] **3. Foco y esclusa** (`focus.rs`, `airlock.rs`)
  - `bring_to_front(hwnd, allow_attach) -> Result<Rung, FocusError>`, `Airlock::new()`, `enter(monitor)`, `wait_calm(calm)`
- [ ] **4. Conmutador** (`switcher.rs`)
  - `Pair::new(dev, game, monitor)`, `to_game()`, `to_dev(&PauseStrategy, &Airlock)`
  - Pruebas: rechaza ventanas de monitores distintos, elevadas o iguales.
- [ ] **5. Ejecutable** (`apps/swapskreen`): `monitors`, `windows`, `run --dev --game`
- [ ] **6. Banco de pruebas** (`fake-game`, `fake-term`, `swap-bench`): 200 ciclos según §12
