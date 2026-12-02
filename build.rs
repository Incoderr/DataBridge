//! Build script, Windows only: a bigger main-thread stack and the app icon.
//!
//! Stack: GPUI lays out and paints the element tree recursively on the main
//! thread, and debug builds use large stack frames. Windows gives the main
//! thread only 1 MB (Linux / macOS: 8 MB), so a deep enough view — the SQL
//! tab's results pane with its chart header — overflowed it in debug
//! builds ("thread 'main' has overflowed its stack"). Reserve 8 MB like
//! the other platforms; only address space is reserved, pages are
//! committed on use.
//!
//! Icon: `assets/app.ico` becomes icon resource 1 — the one Explorer shows
//! for the exe and the one GPUI loads for the window (`LoadImageW(module,
//! 1, IMAGE_ICON, …)` in gpui's Windows platform). The `.res` file is
//! written here by hand (an RT_ICON per image plus one RT_GROUP_ICON) and
//! handed to MSVC's `link.exe`, which accepts `.res` inputs directly — no
//! resource compiler or extra crate needed. GNU targets keep the default
//! icon (their linker wants a COFF object instead).

use std::path::PathBuf;

const ICON: &str = "assets/app.ico";

fn main() {
    const STACK: u32 = 8 * 1024 * 1024;
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os == "windows" {
        if env == "msvc" {
            println!("cargo:rustc-link-arg-bins=/STACK:{STACK}");
            let ico = std::fs::read(ICON).expect("read assets/app.ico");
            let res = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.res");
            std::fs::write(&res, ico_to_res(&ico)).expect("write app.res");
            println!("cargo:rustc-link-arg-bins={}", res.display());
        } else {
            println!("cargo:rustc-link-arg-bins=-Wl,--stack,{STACK}");
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
}

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

/// A `.ico` file as a 32-bit `.res`: every image becomes RT_ICON `i + 1`,
/// and RT_GROUP_ICON 1 lists them (the ICO directory with each file
/// offset replaced by the resource id).
fn ico_to_res(ico: &[u8]) -> Vec<u8> {
    let u16_at = |o: usize| u16::from_le_bytes([ico[o], ico[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes(ico[o..o + 4].try_into().unwrap());
    assert!(ico.len() >= 6 && u16_at(0) == 0 && u16_at(2) == 1, "{ICON} is not an icon file");
    let count = u16_at(4) as usize;

    let mut res = Vec::new();
    entry(&mut res, 0, 0, 0, &[]); // the empty header entry every .res starts with
    let mut group = Vec::new();
    group.extend_from_slice(&[0, 0, 1, 0]);
    group.extend_from_slice(&(count as u16).to_le_bytes());
    for i in 0..count {
        let e = 6 + 16 * i;
        let (size, offset) = (u32_at(e + 8) as usize, u32_at(e + 12) as usize);
        let id = (i + 1) as u16;
        entry(&mut res, RT_ICON, id, 0x1010, &ico[offset..offset + size]);
        // GRPICONDIRENTRY: width, height, colors, reserved, planes, bit
        // count, bytes in resource — copied — then the id.
        group.extend_from_slice(&ico[e..e + 12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    entry(&mut res, RT_GROUP_ICON, 1, 0x1030, &group);
    res
}

/// One resource: a 32-byte header with numeric type and name, the data,
/// padding to a 4-byte boundary.
fn entry(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    res.extend_from_slice(&[0xFF, 0xFF]);
    res.extend_from_slice(&kind.to_le_bytes());
    res.extend_from_slice(&[0xFF, 0xFF]);
    res.extend_from_slice(&name.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // data version
    res.extend_from_slice(&flags.to_le_bytes());
    res.extend_from_slice(&0u16.to_le_bytes()); // language: neutral
    res.extend_from_slice(&0u32.to_le_bytes()); // version
    res.extend_from_slice(&0u32.to_le_bytes()); // characteristics
    res.extend_from_slice(data);
    while res.len() % 4 != 0 {
        res.push(0);
    }
}
