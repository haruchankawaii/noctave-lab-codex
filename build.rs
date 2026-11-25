use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/branding/noctave-lab.ico");
    println!("cargo:rerun-if-env-changed=RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Missing Cargo output directory"));
    let script = output.join("noctave-lab.rc");
    let version = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
        "0",
    ];
    let file_version = version.join(",");
    let display_version = env!("CARGO_PKG_VERSION");
    fs::write(
        &script,
        format!(
            r#"
1 ICON "assets\\branding\\noctave-lab.ico"
1 VERSIONINFO
FILEVERSION {file_version}
PRODUCTVERSION {file_version}
FILEOS 0x00040004L
FILETYPE 0x00000001L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "FileDescription", "Noctave Lab\0"
            VALUE "FileVersion", "{display_version}\0"
            VALUE "OriginalFilename", "Noctave Lab.exe\0"
            VALUE "ProductName", "Noctave Lab\0"
            VALUE "ProductVersion", "{display_version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
        ),
    )
    .expect("Cannot write the Noctave Lab resource script");

    let compiler_override = env::var_os("RC");
    let target = env::var("TARGET").expect("Missing Cargo target");
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let resource = output.join(if msvc {
        "noctave-lab.res"
    } else {
        "noctave-lab.o"
    });
    let status = if msvc {
        let mut compiler = compiler_override.map(Command::new).unwrap_or_else(|| {
            find_msvc_tools::find_tool(&target, "rc.exe")
                .map(|tool| tool.to_command())
                .unwrap_or_else(|| Command::new("rc.exe"))
        });
        compiler
            .arg("/nologo")
            .arg("/fo")
            .arg(&resource)
            .arg(&script)
            .status()
    } else {
        let mut compiler = compiler_override.map_or_else(|| Command::new("windres"), Command::new);
        compiler
            .arg("-i")
            .arg(&script)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&resource)
            .status()
    }
    .expect("Cannot run the Windows resource compiler for the Noctave Lab icon");
    assert!(
        status.success(),
        "Cannot compile the Noctave Lab Windows resources"
    );
    println!(
        "cargo:rustc-link-arg-bin=noctave-lab={}",
        resource.display()
    );
}
