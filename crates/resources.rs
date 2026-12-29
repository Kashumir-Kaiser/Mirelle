//! Shared Win32 metadata for the two executables. Called by Cargo build scripts.
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub fn compile(bin: &str, description: &str, manifest: &str, icon: Option<&Path>) {
    println!("cargo:rerun-if-changed=../resources.rs");
    println!("cargo:rerun-if-changed={manifest}");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let file = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("mirelle.rc");
    let source = env::current_dir().unwrap().join(manifest);
    let manifest = source.display().to_string().replace('\\', "/");
    let icon = icon
        .map(|file| {
            format!(
                "1 ICON \"{}\"\n",
                file.display().to_string().replace('\\', "/")
            )
        })
        .unwrap_or_default();
    let version = format!("{}.0", env::var("CARGO_PKG_VERSION").unwrap());
    let tuple = version.replace('.', ",");
    let data = format!(
        r#"{icon}1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {tuple}
PRODUCTVERSION {tuple}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "FileDescription", "{description}\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "InternalName", "{bin}\0"
   VALUE "OriginalFilename", "{bin}.exe\0"
   VALUE "ProductName", "Mirelle\0"
   VALUE "ProductVersion", "{version}\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#
    );
    fs::write(&file, data).unwrap();
    // The desktop unit-test host also creates real top-level windows. It
    // needs the very same PerMonitorV2 and common controls declarations.
    // Linking only the shipping binary makes a 200% display stretch a
    // 96 DPI test window to twice its size before either observer sees it.
    if bin == "Mirelle" {
        embed_resource::compile_for_everything(file, embed_resource::NONE)
    } else {
        embed_resource::compile_for(file, [bin], embed_resource::NONE)
    }
    .manifest_required()
    .unwrap();
}
