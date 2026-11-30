use std::{env, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=assets/database.ico");
    println!("cargo:rerun-if-env-changed=PATH");
    let mut resource = winres::WindowsResource::new();
    if let Some(path) = env::var_os("PATH") {
        if let Some(dir) =
            env::split_paths(&path).find(|dir| dir.is_absolute() && dir.join("rc.exe").is_file())
        {
            resource.set_toolkit_path(dir.to_str().expect("SDK path"));
        }
    }
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/database.ico");
    resource
        .set_icon(icon.to_str().expect("icon path"))
        .compile()
        .expect("embed database icon");
}
