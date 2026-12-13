fn main() {
    // Icône de l'exe (ressource n°1, aussi utilisée par GPUI pour la fenêtre) et infos de version.
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/brand/clickr.ico");
    embed_resource::compile("assets/app.rc", embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}
