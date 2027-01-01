//! Windows: the exe's icon and its version information (what Explorer's Properties shows, and what the installer reads). Nothing
//! happens on other systems. `ORBITERM_RELEASE` (the real app, not the trial beside the installed one) picks the names.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../packaging/orbiterm.ico");
    println!("cargo:rerun-if-env-changed=ORBITERM_RELEASE");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let mut parts = version.split(['.', '-']).map(|p| p.parse::<u16>().unwrap_or(0));
    let (major, minor, patch) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    let release = std::env::var_os("ORBITERM_RELEASE").is_some();
    let name = if release { "Orbiterm" } else { "Orbiterm Rust" };
    let icon = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default()).join("../../packaging/orbiterm.ico");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());
    let icon_line = if icon.is_file() { format!("1 ICON \"{}\"\n", icon.display().to_string().replace('\\', "/")) } else { println!("cargo:warning=no packaging/orbiterm.ico: the exe has no icon"); String::new() };
    let rc = format!(
        "{icon_line}1 VERSIONINFO\nFILEVERSION {major},{minor},{patch},0\nPRODUCTVERSION {major},{minor},{patch},0\nFILEOS 0x40004\nFILETYPE 1\n{{\n\
         BLOCK \"StringFileInfo\"\n{{\nBLOCK \"040904b0\"\n{{\n\
         VALUE \"CompanyName\", \"Atalay Karahan\"\n\
         VALUE \"FileDescription\", \"{name}\"\n\
         VALUE \"FileVersion\", \"{version}\"\n\
         VALUE \"InternalName\", \"orbiterm\"\n\
         VALUE \"OriginalFilename\", \"orbiterm.exe\"\n\
         VALUE \"ProductName\", \"{name}\"\n\
         VALUE \"ProductVersion\", \"{version}\"\n\
         VALUE \"LegalCopyright\", \"All rights reserved.\"\n\
         }}\n}}\nBLOCK \"VarFileInfo\"\n{{\nVALUE \"Translation\", 0x0409, 1200\n}}\n}}\n"
    );
    let file = out.join("orbiterm.rc");
    std::fs::write(&file, rc).expect("cannot write the resource file");
    embed_resource::compile(&file, embed_resource::NONE).manifest_optional().unwrap();
}
