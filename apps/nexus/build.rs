//! The main thread runs the page's JavaScript realm; Boa needs more than the 1 MB Windows gives a program's first
//! thread (a debug build needs about 1.5 MB for the engine's own setup). Reserve 64 MB: it costs no memory until
//! used.

/// The program's icon and what Windows says about the file ("Lazuli" in the task manager and the file's properties),
/// written as a `.res` file, which the linker of MSVC takes as it is.
fn resources(ico: &[u8], version: &str) -> Vec<u8> {
    fn pad(out: &mut Vec<u8>) {
        out.resize(out.len().next_multiple_of(4), 0);
    }
    fn resource(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(32u32.to_le_bytes());
        for half in [0xffff, kind, 0xffff, id] {
            out.extend(half.to_le_bytes());
        }
        // Data version, then "moveable and pure", German, two versions of our own.
        out.extend([0; 4]);
        out.extend(0x0030u16.to_le_bytes());
        out.extend(0x0407u16.to_le_bytes());
        out.extend([0; 8]);
        out.extend(data);
        pad(out);
    }
    /// A block of the version information: its length, the length of its value, whether that is text, its name.
    fn block(name: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
        let value_len = if text { value.len() / 2 } else { value.len() };
        let mut out = vec![0, 0];
        out.extend((value_len as u16).to_le_bytes());
        out.extend(u16::from(text).to_le_bytes());
        out.extend(wide(name));
        pad(&mut out);
        out.extend(value);
        for child in children {
            pad(&mut out);
            out.extend(child);
        }
        let len = (out.len() as u16).to_le_bytes();
        out[..2].copy_from_slice(&len);
        out
    }
    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }

    // The empty resource every such file starts with.
    let mut out = vec![0, 0, 0, 0, 32, 0, 0, 0, 0xff, 0xff, 0, 0, 0xff, 0xff, 0, 0];
    out.resize(32, 0);
    let half = |at: usize| u16::from_le_bytes([ico[at], ico[at + 1]]);
    let word = |at: usize| u32::from_le_bytes([ico[at], ico[at + 1], ico[at + 2], ico[at + 3]]) as usize;
    // A group of icons is the directory of the `.ico` file, with a number in place of each picture's offset.
    let mut group = ico[..6].to_vec();
    for i in 0..half(4) {
        let entry = 6 + 16 * usize::from(i);
        let (len, at) = (word(entry + 8), word(entry + 12));
        resource(&mut out, 3, i + 1, &ico[at..at + len]);
        group.extend(&ico[entry..entry + 12]);
        group.extend((i + 1).to_le_bytes());
    }
    resource(&mut out, 14, 1, &group);

    let mut numbers = version.split('.').map(|n| n.parse().unwrap_or(0u32));
    let mut next = || numbers.next().unwrap_or(0);
    let (high, low) = ((next() << 16) | next(), next() << 16);
    // VS_FIXEDFILEINFO: signature, its version, file and product version, flags, "Windows NT", "a program".
    let fixed: Vec<u8> = [0xfeef_04bd, 0x0001_0000, high, low, high, low, 0x3f, 0, 0x0004_0004, 1, 0, 0, 0].iter().flat_map(|n: &u32| n.to_le_bytes()).collect();
    let strings: Vec<Vec<u8>> = [
        ("FileDescription", "Lazuli"),
        ("ProductName", "Lazuli"),
        ("InternalName", "lazuli"),
        ("OriginalFilename", "lazuli.exe"),
        ("FileVersion", version),
        ("ProductVersion", version),
    ]
    .iter()
    .map(|(name, value)| block(name, true, &wide(value), &[]))
    .collect();
    let table = block("040704b0", true, &[], &strings);
    let languages = block("Translation", false, &[0x07, 0x04, 0xb0, 0x04], &[]);
    let info = block("VS_VERSION_INFO", false, &fixed, &[block("StringFileInfo", true, &[], &[table]), block("VarFileInfo", true, &[], &[languages])]);
    resource(&mut out, 16, 1, &info);
    out
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // `NEXUS_VERSION=1.2.3` makes a build to be released under that version (see .github/workflows/release.yml).
    println!("cargo:rerun-if-env-changed=NEXUS_VERSION");
    println!("cargo:rustc-check-cfg=cfg(released)");
    if std::env::var_os("NEXUS_VERSION").is_some() {
        println!("cargo:rustc-cfg=released");
    }
    let on_msvc = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if on_msvc {
        println!("cargo:rustc-link-arg=/STACK:67108864");
        println!("cargo:rerun-if-changed=assets/lazuli.ico");
        let ico = std::fs::read("assets/lazuli.ico").expect("assets/lazuli.ico");
        let version = std::env::var("NEXUS_VERSION").or_else(|_| std::env::var("CARGO_PKG_VERSION")).unwrap_or_default();
        let res = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("lazuli.res");
        std::fs::write(&res, resources(&ico, &version)).expect("lazuli.res");
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
}
