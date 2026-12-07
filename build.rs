use std::env;

fn main() {
    println!("cargo:rerun-if-env-changed=APP_VERSION");
    if let Some(version) = env::var_os("APP_VERSION") {
        println!("cargo:rustc-env=APP_VERSION={}", version.to_string_lossy());
    }
}
