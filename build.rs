//! Incrusta el icono en el ejecutable.
fn main() {
    println!("cargo:rerun-if-changed=assets/icono.res");
    // Se enlaza una copia en OUT_DIR: la ruta del proyecto puede pasar del límite de Windows.
    let res = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("icono.res");
    std::fs::copy("assets/icono.res", &res).expect("falta assets/icono.res");
    println!("cargo:rustc-link-arg-bins={}", res.display());
}
