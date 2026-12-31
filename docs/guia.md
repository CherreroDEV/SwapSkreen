# SwapSkreen: guía de uso

## Instalar

1. Descomprime el `.zip` y copia la carpeta a un sitio fijo, por ejemplo `%USERPROFILE%\Apps\SwapSkreen`. No necesita administrador.
2. Abre `swapskreenw.exe`. Aparecen el HUD, el icono de la bandeja y el selector de juegos.
3. Los programas no están firmados: Windows puede avisar la primera vez. Comprueba antes las sumas de `SHA256SUMS.txt`.

   ```powershell
   Get-FileHash .\*.exe -Algorithm SHA256
   ```

Necesita Windows 11. El panel de ajustes usa WebView2, que ya viene incluido.

## Conectar tus agentes

Abre **Ajustes** con el engranaje del HUD o desde la bandeja, y ve a **Agentes y hooks**.

| Agente | Qué hacer |
|---|---|
| **Claude Code** (terminal o Claude Desktop) | **Instalar…**, revisa el cambio y **Aplicar**. Vale para las sesiones nuevas |
| **Codex CLI** y **ChatGPT Desktop** («Trabaja con Codex») | **Instalar…** y **Aplicar**. Después abre Codex, escribe `/hooks` y aprueba los de SwapSkreen: hasta entonces los ignora |
| **Claude Desktop, pestaña Chat** | Marca **Seguir**. SwapSkreen lee en su ventana si está respondiendo |
| **ChatGPT Desktop, chat normal** | Marca **Seguir**. En «Trabaja con Codex» no hace nada: de eso se encargan los hooks |
| **Un chat en el navegador u otra aplicación** | **Otras ventanas → Añadir ventana…**, escribe parte de su título y marca **Vigilar**. Es el último recurso: supone que termina cuando la ventana deja de moverse 6 segundos |

Antes de tocar un archivo tuyo se guarda una copia en `%USERPROFILE%\.swapskreen\backups`.

## Elegir un juego

- Al abrir SwapSkreen, o con **Lanzar** en el HUD, elige un `.exe`, un acceso directo o un enlace de Steam o Epic.
- Usa el juego en **ventana sin bordes**.
- En **Ajustes → Juegos** se cambia la tecla de pausa y si se quita sola al volver.
- Si se enlaza una ventana equivocada, usa **Volver a enlazar…** en su perfil.

## Día a día

| Señal | Significado |
|---|---|
| Ruedecita azul | Trabajando |
| Anillo que se llena | Trabajando, con tareas contadas |
| **!** ámbar que late | Pide permiso o te pregunta algo |
| Círculo verde con ✓ | Ha terminado y no lo has leído |
| Círculo rojo con × | Ha terminado con un error |
| Punto gris | En reposo |

| Atajo | Acción |
|---|---|
| `Ctrl+Alt+G` | Ir al juego |
| `Ctrl+Alt+N` | Ir al siguiente agente listo |
| `Ctrl+Alt+L` | Marcar como leídos |
| `Ctrl+Alt+Z` | Posponer el regreso |
| `Ctrl+Alt+X` | Volver sin pausar |
| `Ctrl+Alt+P` | Pausar o activar SwapSkreen |

- El HUD se arrastra a cualquier monitor y se pega a sus bordes.
- **Abrir con Windows:** Ajustes → Flujo, atajos y sonido → **Abrir al iniciar sesión en Windows**.
- **Más privacidad:** Ajustes → Monitores y HUD → apaga **Mostrar en qué trabaja cada agente**.

## Si algo no va

- **El HUD muestra un escudo.** El juego o la terminal son de administrador y Windows no deja controlarlos. Mejor usa un perfil de terminal sin elevar.
- **Un agente dice «sin localizar».** Envíale un mensaje: se localiza con el siguiente `Enter`.
- **Codex no aparece.** Falta aprobar los hooks con `/hooks`.
- **Claude o ChatGPT no se siguen.** Abre su ventana y ejecuta `swapskreen.exe chats`: dice qué reconoce en cada una, sin mostrar tus textos.
- **Diagnóstico:** `swapskreen.exe status`, y el registro en `%USERPROFILE%\.swapskreen\logs`.

## Actualizar

Sal desde la bandeja, sustituye los programas en la misma carpeta y vuelve a abrir. Los ajustes se conservan y el relé de los hooks se actualiza solo.

## Desinstalar

Hazlo en este orden:

1. **Ajustes → Agentes y hooks → Desinstalar…** en Claude Code y en Codex. Solo quita lo de SwapSkreen.
2. **Ajustes → Flujo, atajos y sonido:** desmarca **Abrir al iniciar sesión en Windows**.
3. **Salir** desde la bandeja.
4. Borra la carpeta de los programas y `%USERPROFILE%\.swapskreen`.

Si ya borraste los programas, quita a mano las entradas con `swap-hook.exe` de `%USERPROFILE%\.claude\settings.json` y `%USERPROFILE%\.codex\hooks.json`. Mientras sigan ahí, los agentes intentarán ejecutar un programa que no existe.
