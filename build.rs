// Embeds the app icon (resource 1): used by Explorer, the Start menu shortcut and the windows.
fn main() {
    embed_resource::compile("assets/tube.rc", embed_resource::NONE).manifest_optional().unwrap();
}
