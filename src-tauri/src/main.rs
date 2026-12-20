#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[tauri::command]
fn greet(name: &str) -> String {
    let name = name.trim();
    let name = if name.is_empty() { "Tauris" } else { name };
    format!("Hello, {name}!")
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![greet])
        .run(tauri::generate_context!())
        .expect("failed to start Tauris");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_name_uses_default() {
        assert_eq!(greet("   "), "Hello, Tauris!");
    }

    #[test]
    fn trims_name_and_preserves_unicode() {
        assert_eq!(greet("  Zoë Lee "), "Hello, Zoë Lee!");
    }
}
