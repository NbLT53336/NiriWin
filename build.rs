fn main() {
    let out = std::env::var("OUT_DIR").unwrap();
    let obj = format!("{}/res.o", out);
    let st = std::process::Command::new("x86_64-w64-mingw32-windres")
        .args(["niriwin.rc", "-O", "coff", "-o", &obj]).status().unwrap();
    assert!(st.success());
    println!("cargo:rustc-link-arg-bins={}", obj);
    println!("cargo:rerun-if-changed=niriwin.rc");
}
