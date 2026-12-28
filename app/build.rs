// Puts the icon inside the .exe
fn main() {
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_optional().unwrap();
}
