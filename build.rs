fn main() {
    embed_resource::compile("numpad.rc", embed_resource::NONE).manifest_required().unwrap();
}
