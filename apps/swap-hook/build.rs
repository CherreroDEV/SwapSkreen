//! Icono y nombre que Windows muestra en el Explorador y en las aplicaciones de inicio.
fn main() {
    println!("cargo:rerun-if-changed=../settings/src-tauri/icons/icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../settings/src-tauri/icons/icon.ico");
    r.set("FileDescription", "SwapSkreen: relé de los hooks").set("ProductName", "SwapSkreen");
    r.compile().expect("no se pudieron incrustar los datos del programa");
}
