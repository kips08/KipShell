//! Embeds assets/logo/kipshell.ico as the exe's icon. The GNU toolchain here has no windres and no
//! C compiler, so this writes the COFF object windres would (one .rsrc section) and hands it to ld.

use std::{env, fs, path::PathBuf};

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const LANG: u32 = 0x0409;

fn u16le(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn u32le(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// RT_ICON images (ids 1..) and the RT_GROUP_ICON (id 1) that lists them, from an .ico file.
fn icon_resources(ico: &[u8]) -> Vec<(u32, u32, Vec<u8>)> {
    let rd16 = |o: usize| u16::from_le_bytes([ico[o], ico[o + 1]]);
    let rd32 = |o: usize| u32::from_le_bytes(ico[o..o + 4].try_into().unwrap());
    assert!(rd16(0) == 0 && rd16(2) == 1, "not an .ico file");
    let count = rd16(4);
    let mut group = Vec::new();
    for x in [0, 1, count] {
        u16le(&mut group, x);
    }
    let mut out = Vec::new();
    for i in 0..count as usize {
        let e = 6 + i * 16;
        let (size, offset) = (rd32(e + 8) as usize, rd32(e + 12) as usize);
        let id = i as u16 + 1;
        out.push((RT_ICON, id as u32, ico[offset..offset + size].to_vec()));
        group.extend_from_slice(&ico[e..e + 12]);
        u16le(&mut group, id);
    }
    out.push((RT_GROUP_ICON, 1, group));
    out
}

/// A COFF x86-64 object holding `res` (sorted by type, then id) as a resource directory tree.
fn coff(res: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
    let mut types: Vec<u32> = res.iter().map(|r| r.0).collect();
    types.dedup();
    let dir = |n: usize| 16 + 8 * n as u32;
    let header = |v: &mut Vec<u8>, n: usize| {
        v.extend_from_slice(&[0; 12]);
        u16le(v, 0);
        u16le(v, n as u16);
    };
    // Offsets: root, one dir per type, one language dir per resource, data entries, then the data.
    let mut at = dir(types.len());
    let type_at: Vec<u32> = types.iter().map(|t| { let o = at; at += dir(res.iter().filter(|r| r.0 == *t).count()); o }).collect();
    let lang_at: Vec<u32> = res.iter().map(|_| { let o = at; at += dir(1); o }).collect();
    let entry_at: Vec<u32> = res.iter().map(|_| { let o = at; at += 16; o }).collect();
    let data_at: Vec<u32> = res.iter().map(|r| { let o = (at + 7) & !7; at = o + r.2.len() as u32; o }).collect();

    let mut s = Vec::new();
    header(&mut s, types.len());
    for (t, o) in types.iter().zip(&type_at) {
        u32le(&mut s, *t);
        u32le(&mut s, o | 0x8000_0000);
    }
    for t in &types {
        header(&mut s, res.iter().filter(|r| r.0 == *t).count());
        for (i, r) in res.iter().enumerate().filter(|(_, r)| r.0 == *t) {
            u32le(&mut s, r.1);
            u32le(&mut s, lang_at[i] | 0x8000_0000);
        }
    }
    for e in &entry_at {
        header(&mut s, 1);
        u32le(&mut s, LANG);
        u32le(&mut s, *e);
    }
    for (r, d) in res.iter().zip(&data_at) {
        u32le(&mut s, *d); // section offset; the ADDR32NB relocation turns it into an RVA
        u32le(&mut s, r.2.len() as u32);
        u32le(&mut s, 0);
        u32le(&mut s, 0);
    }
    for (r, d) in res.iter().zip(&data_at) {
        s.resize(*d as usize, 0);
        s.extend_from_slice(&r.2);
    }
    s.resize((s.len() + 3) & !3, 0);

    let (raw_at, relocs_at) = (20 + 40, 20 + 40 + s.len() as u32);
    let symbols_at = relocs_at + 10 * res.len() as u32;
    let mut o = Vec::new();
    u16le(&mut o, 0x8664);
    u16le(&mut o, 1);
    u32le(&mut o, 0);
    u32le(&mut o, symbols_at);
    u32le(&mut o, 1);
    u16le(&mut o, 0);
    u16le(&mut o, 0);
    o.extend_from_slice(b".rsrc\0\0\0");
    for x in [0, 0, s.len() as u32, raw_at, relocs_at, 0] {
        u32le(&mut o, x);
    }
    u16le(&mut o, res.len() as u16);
    u16le(&mut o, 0);
    u32le(&mut o, 0x4030_0040); // initialized data, readable, 4-byte aligned
    o.extend_from_slice(&s);
    for e in &entry_at {
        u32le(&mut o, *e);
        u32le(&mut o, 0); // symbol 0: the section
        u16le(&mut o, 3); // IMAGE_REL_AMD64_ADDR32NB
    }
    o.extend_from_slice(b".rsrc\0\0\0");
    u32le(&mut o, 0);
    u16le(&mut o, 1);
    u16le(&mut o, 0);
    o.extend_from_slice(&[3, 0]); // static, no aux records
    u32le(&mut o, 4); // empty string table
    o
}

fn main() {
    let ico = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../../assets/logo/kipshell.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let obj = PathBuf::from(env::var("OUT_DIR").unwrap()).join("kipshell-icon.o");
    fs::write(&obj, coff(&icon_resources(&fs::read(&ico).unwrap()))).unwrap();
    println!("cargo:rustc-link-arg-bins={}", obj.display());
}
