fn main() {
    println!("cargo:rerun-if-changed=src/player.c");
    cc::Build::new().file("src/player.c").compile("player");
    for lib in ["mpv", "EGL", "GL"] {
        println!("cargo:rustc-link-lib={lib}");
    }
}
