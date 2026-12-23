fn main() {
    // Sin esto, el .exe se queda con el icono anterior aunque cambien los archivos.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
