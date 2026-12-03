use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=probe_lib.c");
    let out = PathBuf::from(env::var("OUT_DIR")?);
    // build.rs itself runs on the host; TARGET describes the target.
    let info = format!(
        "host={} target={} target_arch={}",
        env::var("HOST")?,
        env::var("TARGET")?,
        env::var("CARGO_CFG_TARGET_ARCH")?,
    );
    fs::write(out.join("info.txt"), info)?;
    // Compiled with the target C compiler (CC_<target>); archive is not linked
    // into the binary because no Rust code references it.
    cc::Build::new().file("probe_lib.c").compile("probe_lib");
    Ok(())
}
