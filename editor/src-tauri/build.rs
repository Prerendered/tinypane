// Lets Tauri generate its context and embed the Windows manifest before the editor compiles.

fn main() {
    tauri_build::build();
}
