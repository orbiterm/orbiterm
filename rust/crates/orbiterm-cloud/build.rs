// Released builds sign their API calls with a key the repository never has (ClientKey.swift, build-app.sh): the key is
// read from the file named by ORBITERM_CLIENT_KEY_FILE ("<id>:<hex secret>", with decoys of the same shape in
// "<file>.decoys") and written masked into the program, the real one among the decoys in a random order. A staging build
// that talks to the shared staging API also holds its access key (ORBITERM_ACCESS_KEY_FILE), masked the same way.
// Without these files the build holds neither: it can't sign, and the API serves it nothing but what is open.
use std::fmt::Write;
use std::path::PathBuf;

fn random(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).expect("the system has no randomness");
    b
}

fn nums(b: &[u8]) -> String {
    b.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", ")
}

fn file_env(name: &str) -> Option<PathBuf> {
    println!("cargo:rerun-if-env-changed={name}");
    let path = PathBuf::from(std::env::var_os(name).filter(|v| !v.is_empty())?);
    println!("cargo:rerun-if-changed={}", path.display());
    Some(path)
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let mut code = String::new();

    let mut keys: Vec<(String, Vec<u8>)> = Vec::new();
    let mut slot = 0usize;
    if let Some(file) = file_env("ORBITERM_CLIENT_KEY_FILE") {
        let parse = |line: &str| -> Option<(String, Vec<u8>)> {
            let (id, secret) = line.trim().split_once(':')?;
            if id.is_empty() || secret.len() % 2 != 0 || !secret.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            let bytes = (0..secret.len()).step_by(2).map(|i| u8::from_str_radix(&secret[i..i + 2], 16)).collect::<Result<Vec<_>, _>>().ok()?;
            Some((id.to_owned(), bytes))
        };
        let real = std::fs::read_to_string(&file).ok().and_then(|t| parse(&t)).expect("ORBITERM_CLIENT_KEY_FILE is not '<id>:<hex>'");
        let mut all = vec![real.clone()];
        let decoys = PathBuf::from(format!("{}.decoys", file.display()));
        if let Ok(text) = std::fs::read_to_string(&decoys) {
            all.extend(text.lines().filter(|l| !l.trim().is_empty()).filter_map(parse));
        }
        // Shuffled (Fisher-Yates), so `slot` is the only thing that says which one is the key.
        for i in (1..all.len()).rev() {
            let j = random(4).iter().fold(0usize, |a, b| (a << 8) | *b as usize) % (i + 1);
            all.swap(i, j);
        }
        slot = all.iter().position(|k| *k == real).unwrap_or(0);
        keys = all;
    }
    let _ = writeln!(code, "pub(crate) static EMBEDDED: &[(&str, &[u8], &[u8])] = &[");
    for (id, secret) in &keys {
        let mask = random(secret.len());
        let data: Vec<u8> = secret.iter().zip(&mask).map(|(a, b)| a ^ b).collect();
        let _ = writeln!(code, "    ({id:?}, &[{}], &[{}]),", nums(&mask), nums(&data));
    }
    let _ = writeln!(code, "];\npub(crate) const SLOT: usize = {slot};");

    let (mut amask, mut adata) = (Vec::new(), Vec::new());
    if let Some(file) = file_env("ORBITERM_ACCESS_KEY_FILE") {
        let key = std::fs::read_to_string(&file).expect("ORBITERM_ACCESS_KEY_FILE is unreadable");
        let key = key.trim().as_bytes();
        amask = random(key.len());
        adata = key.iter().zip(&amask).map(|(a, b)| a ^ b).collect();
    }
    let _ = writeln!(code, "pub(crate) static ACCESS_MASK: &[u8] = &[{}];\npub(crate) static ACCESS_DATA: &[u8] = &[{}];", nums(&amask), nums(&adata));
    std::fs::write(out.join("embedded.rs"), code).expect("cannot write embedded.rs");
}
