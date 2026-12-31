# Prueba desechable: pestañas y paneles de Windows Terminal

Fecha: 2026-12-31 · Windows Terminal 1.25.3551 · Windows 11 26200 · ventana sin elevar

Montaje: una ventana con tres pestañas, la primera dividida en dos paneles.

| Pregunta | Resultado |
|---|---|
| ¿Se puede activar una pestaña por UI Automation? | Sí, con `SelectionItemPattern.Select()` |
| ¿Y enfocar un panel concreto? | Sí, con `SetFocus()` sobre su `TermControl` |
| ¿Se puede saber qué panel es de cada agente? | Sí, pero **no por su nombre**: el `TermControl` muestra el nombre del perfil. El título de la **pestaña** sigue al panel activo, así que se enfoca cada panel y se lee la pestaña |
| Fiabilidad de pestaña + panel | 40 de 40; mediana 54 ms, máximo 254 ms |
| ¿Se puede marcar el título sin hooks? | Sí: `AttachConsole` + `SetConsoleTitle`. Visible en UIA en unos 12 ms. Sirve para Codex |
| ¿Son estables los identificadores? | Sí al cambiar de pestaña y al cerrar otra pestaña |

## Consecuencias para la Fase 2

- Guardar por agente el identificador de pestaña y de panel. El sondeo por título solo hace falta al vincular o si caducan.
- Con paneles divididos, el sondeo mueve el foco entre paneles: hacerlo **solo durante un retorno**, nunca mientras el usuario escribe.
- Restaurar el título original tras usar la marca.

## Sin probar

- Arrastrar una pestaña a otra ventana o reordenarla.
- Si Claude Code o Codex sobrescriben la marca antes de leerla.
- Pestañas con título fijo (`suppressApplicationTitle`).
- Ventanas elevadas.
