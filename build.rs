//! Choose which languages to build in. On Windows also give the program its icon, name and version.

#[path = "src/translation/offered.rs"]
mod offered;

use std::{env, fmt::Write, fs, io, path::PathBuf, process::Command};

const ICON: &str = "packaging/io.github.viell_dev.MediaOrganizer.svg";

/// The sizes that Windows shows icons in, at the usual scales. The last one is the largest there is.
const SIZES: [u16; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn main() -> io::Result<()> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={ICON}");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets it"));
    languages(&out)?;
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return Ok(());
    }
    fs::write(out.join("app.ico"), icon()?)?;
    fs::write(out.join("app.rc"), description())?;
    let mut compiler = Command::new("windres");
    run(compiler.args(["app.rc", "app.o"]).current_dir(&out))?;
    println!("cargo::rustc-link-arg-bins={}", out.join("app.o").display());
    Ok(())
}

/// Keep the languages that this version does not offer out of the binary, even if somebody asks for
/// one in settings.ini.
fn languages(out: &std::path::Path) -> io::Result<()> {
    println!("cargo::rerun-if-changed=po/languages");
    println!("cargo::rerun-if-changed=po/drafts");
    println!("cargo::rerun-if-env-changed=ALLOW_UNCHECKED_LANGUAGES");
    let version = env::var("CARGO_PKG_VERSION").expect("Cargo sets it");
    let allowed = env::var("ALLOW_UNCHECKED_LANGUAGES").ok();
    let (languages, drafts) = (include_str!("po/languages"), include_str!("po/drafts"));
    let mut list = String::from("&[Language::ENGLISH,\n");
    for (key, name, checked) in offered::offered(languages, drafts, &version, allowed.as_deref()) {
        writeln!(
            list,
            "Language {{ key: {key:?}, name: {name:?}, checked: {checked}, \
             messages: include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/po/{key}.po\")) }},"
        )
        .expect("writing to a string");
    }
    list.push(']');
    fs::write(out.join("languages.rs"), list)
}

/// The icon in all sizes, as a file for Windows: a list of the pictures, and then the pictures.
fn icon() -> io::Result<Vec<u8>> {
    let mut list = [0, 1, 8_u16].map(u16::to_le_bytes).concat();
    let mut pictures = Vec::new();
    for size in SIZES {
        let pixels = size.to_string();
        let mut draw = Command::new("rsvg-convert");
        let picture = run(draw.args(["-w", &pixels, "-h", &pixels, ICON]))?;
        // 0 stands for 256, and the four numbers after the size are the colors, nothing, the planes
        // and the bits for each pixel.
        let [side, _] = size.to_le_bytes();
        list.extend([side, side, 0, 0, 1, 0, 32, 0]);
        let start = 6 + 16 * SIZES.len() + pictures.len();
        for number in [picture.len(), start] {
            let number = u32::try_from(number).expect("the icon is small");
            list.extend(number.to_le_bytes());
        }
        pictures.extend(picture);
    }
    list.extend(pictures);
    Ok(list)
}

/// What the Explorer and the Task Manager show of the program.
fn description() -> String {
    let [version, major, minor, patch] = ["", "_MAJOR", "_MINOR", "_PATCH"]
        .map(|part| env::var(format!("CARGO_PKG_VERSION{part}")).expect("Cargo sets it"));
    format!(
        r#"1 ICON "app.ico"
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "Media Organizer"
            VALUE "FileVersion", "{version}"
            VALUE "ProductName", "Media Organizer"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    )
}

/// Run a program of MSYS2, and return what it prints.
fn run(command: &mut Command) -> io::Result<Vec<u8>> {
    let name = command.get_program().to_owned();
    let output = command
        .output()
        .map_err(|error| io::Error::other(format!("{}: {error}", name.display())))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(io::Error::other(format!("{}: {said}", name.display())))
}
