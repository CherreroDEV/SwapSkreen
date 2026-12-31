use std::path::PathBuf;
use swap_adapters::{Source, install};
use windows::Win32::System::SystemInformation::GetLocalTime;

/// `None` si los argumentos no se entienden.
pub fn command(args: &[&str]) -> Option<Result<(), String>> {
    let (action, name, yes) = match *args {
        [a, n] => (a, n, false),
        [a, n, "--yes"] => (a, n, true),
        _ => return None,
    };
    let source = Source::parse(name)?;
    let relay = swap_config::home().join("bin").join("swap-hook.exe");
    match action {
        "diff" => Some(change(source, Some(relay), false)),
        "install" => Some(change(source, Some(relay), yes)),
        "uninstall" => Some(change(source, None, yes)),
        _ => None,
    }
}

fn change(source: Source, relay: Option<PathBuf>, write: bool) -> Result<(), String> {
    let plan = install::plan(source, &install::target(source), relay.as_deref())?;
    if plan.is_empty() {
        println!("{}: nada que cambiar", plan.path.display());
    } else {
        print!("{}", plan.diff());
    }
    if !write {
        if !plan.is_empty() {
            println!("\nNo se ha modificado nada. Repite la orden con `install … --yes` para aplicarlo.");
        }
        return Ok(());
    }
    if let Some(relay) = &relay {
        // Copia estable: los hooks no deben apuntar a una carpeta de compilación.
        let built = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("swap-hook.exe");
        std::fs::create_dir_all(relay.parent().expect("tiene carpeta")).map_err(|e| e.to_string())?;
        std::fs::copy(&built, relay).map_err(|e| format!("no se pudo copiar {}: {e}", built.display()))?;
        println!("Relé: {}", relay.display());
    }
    if plan.is_empty() {
        return Ok(());
    }
    let t = unsafe { GetLocalTime() };
    let stamp = format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    match plan.apply(&swap_config::home().join("backups"), &stamp)? {
        Some(b) => println!("Copia de seguridad: {}", b.display()),
        None => println!("El archivo no existía; se ha creado."),
    }
    println!("Modificado: {}", plan.path.display());
    if source == Source::Codex && relay.is_some() {
        println!("\nFalta un paso: abre Codex, escribe /hooks y aprueba los de SwapSkreen. Hasta entonces los ignora.");
    }
    Ok(())
}
