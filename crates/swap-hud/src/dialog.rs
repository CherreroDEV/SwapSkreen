use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::core::w;

/// Diálogo de Windows abierto en el Escritorio. `None` si se cancela.
/// No sigue los accesos directos: interesa el propio `.lnk` o `.url`.
pub fn pick_game(owner: HWND) -> Option<String> {
    unsafe {
        // Quien llama puede no haber preparado COM en su hilo.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_NODEREFERENCELINKS | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
        let _ = d.SetTitle(w!("Elige el juego o su acceso directo"));
        let _ = d.SetFileTypes(&[
            COMDLG_FILTERSPEC { pszName: w!("Juegos y accesos directos"), pszSpec: w!("*.lnk;*.url;*.exe") },
        ]);
        if let Ok(desktop) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) {
            let _ = d.SetFolder(&desktop);
        }
        d.Show(Some(owner)).ok()?;
        let path = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as *const _));
        text
    }
}
