//! Builds the CELT layer of libopus 1.5.2 from `vendor/libopus-1.5.2` with clang, for the
//! glasses or for this desk, and hands cargo the archive. Nothing is fetched: the sources are
//! in the repository. `IO_LOCAL_CLANG` and `IO_LOCAL_AR` name other tools than `clang`/`llvm-ar`.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The files of libopus's `celt/` that an encoder and a decoder need.
const SOURCES: [&str; 18] = [
    "bands", "celt", "celt_encoder", "celt_decoder", "cwrs", "entcode", "entenc", "entdec", "kiss_fft", "laplace",
    "mathops", "mdct", "modes", "pitch", "celt_lpc", "quant_bands", "rate", "vq",
];

fn run(mut command: Command) {
    let said = format!("{command:?}");
    let status = command.status().unwrap_or_else(|err| panic!("could not run {said}: {err}"));
    assert!(status.success(), "{said} failed");
}

fn main() {
    let here = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let opus = here.join("../../vendor/libopus-1.5.2");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let target = env::var("TARGET").unwrap();
    let clang = env::var("IO_LOCAL_CLANG").unwrap_or_else(|_| "clang".into());
    let ar = env::var("IO_LOCAL_AR").unwrap_or_else(|_| "llvm-ar".into());
    for name in ["IO_LOCAL_CLANG", "IO_LOCAL_AR", "IO_LOCAL_CELT_OPT"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    println!("cargo:rerun-if-changed={}", here.join("c").display());
    println!("cargo:rerun-if-changed={}", opus.display());

    let glasses = target.starts_with("thumb");
    let mut flags: Vec<String> = Vec::new();
    if glasses {
        // The processor the rest of io-local is built for (`target-cpu=cortex-m55`), no C library.
        // For size: at -O2 the encoder is half as large again and no faster.
        let opt = env::var("IO_LOCAL_CELT_OPT").unwrap_or_else(|_| "-Os".into());
        for flag in [
            "--target=thumbv8.1m.main-none-eabihf",
            "-mcpu=cortex-m55",
            "-mfloat-abi=hard",
            "-mthumb",
            opt.as_str(),
            "-ffreestanding",
            "-fno-common",
            "-nostdlibinc",
        ] {
            flags.push(flag.into());
        }
        flags.push("-isystem".into());
        flags.push(here.join("c/libc").display().to_string());
    } else {
        flags.push(format!("--target={target}"));
        flags.push("-O2".into());
        // Windows code is always relocatable, and clang refuses the flag there.
        if !target.contains("windows") {
            flags.push("-fPIC".into());
        }
    }
    for flag in ["-g0", "-ffunction-sections", "-fdata-sections", "-w", "-DHAVE_CONFIG_H"] {
        flags.push(flag.into());
    }
    for dir in [here.join("c"), opus.join("celt"), opus.join("include")] {
        flags.push(format!("-I{}", dir.display()));
    }

    let mut objects = Vec::new();
    let mut compile = |source: &Path, name: &str| {
        let object = out.join(format!("{name}.o"));
        let mut command = Command::new(&clang);
        command.args(&flags).arg("-c").arg(source).arg("-o").arg(&object);
        run(command);
        objects.push(object);
    };
    for name in SOURCES {
        compile(&opus.join("celt").join(format!("{name}.c")), name);
    }
    compile(&here.join("c/shim.c"), "io_local_shim");

    let archive = out.join("libio_local_celt_c.a");
    let _ = std::fs::remove_file(&archive);
    let mut command = Command::new(&ar);
    command.arg("crs").arg(&archive).args(&objects);
    run(command);
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=io_local_celt_c");
}
