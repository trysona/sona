fn main() {
    // Les composants fournis (champ de recherche, liste) en version sombre.
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/main.slint", config).unwrap();
}
