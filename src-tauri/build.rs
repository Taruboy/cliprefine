fn main() {
    // Tauri does not watch them, and would keep the old icon in the app.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
