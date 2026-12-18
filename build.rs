// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Build script. It builds the copy of RocksDB in `db/src/rocksdb/` (tag v11.13.2, Apache License
//! 2.0, see `db/src/rocksdb/LICENSE.Apache`) with CMake and the system C++ compiler (C++20) and
//! links it statically, so the node needs no installed library and no build crate. It is the
//! database of the node: there is no other engine. See `docs/NATIVE_ROCKSDB.md`.
//!
//! The CMake options below are the ones that `scripts/src/check-rocksdb-build.sh` uses, and
//! `tests/src/repo/test_kv.py` keeps the two in step.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Options of the RocksDB CMake build: the static library only, no tools, no tests, no
/// compression libraries, no optional packages, and nothing tuned to the machine that builds it
/// (`PORTABLE`), so that the binary runs on every CPU of its architecture.
const CMAKE_OPTIONS: &[&str] = &[
    "-DCMAKE_BUILD_TYPE=Release",
    "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
    "-DROCKSDB_BUILD_SHARED=OFF",
    "-DPORTABLE=1",
    "-DFAIL_ON_WARNINGS=OFF",
    "-DWITH_TESTS=OFF",
    "-DWITH_ALL_TESTS=OFF",
    "-DWITH_TOOLS=OFF",
    "-DWITH_CORE_TOOLS=OFF",
    "-DWITH_BENCHMARK_TOOLS=OFF",
    "-DWITH_TRACE_TOOLS=OFF",
    "-DWITH_GFLAGS=OFF",
    "-DWITH_LIBURING=OFF",
    "-DWITH_SNAPPY=OFF",
    "-DWITH_LZ4=OFF",
    "-DWITH_ZLIB=OFF",
    "-DWITH_ZSTD=OFF",
    "-DWITH_JEMALLOC=OFF",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CXX");
    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rerun-if-env-changed=CMAKE");
    println!("cargo:rerun-if-env-changed=XEPAY_ROCKSDB_JOBS");
    println!("cargo:rerun-if-changed=db/src/rocksdb");
    build_rocksdb();
}

fn build_rocksdb() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        panic!("this build is not supported on Windows: the POSIX build of RocksDB is used (docs/NATIVE_ROCKSDB.md)");
    }
    let target = env::var("TARGET").unwrap_or_default();
    let host = env::var("HOST").unwrap_or_default();
    if !target.is_empty() && target != host {
        panic!(
            "cross-compiling the node ({} from {}) is not supported, because it builds RocksDB: build on the target machine",
            target, host
        );
    }
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by cargo"));
    let source_dir = root.join("db").join("src").join("rocksdb");
    if !source_dir.join("CMakeLists.txt").is_file() {
        panic!("{} has no CMakeLists.txt: the RocksDB source is missing", source_dir.display());
    }
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let build_dir = out.join("rocksdb-build");
    std::fs::create_dir_all(&build_dir).expect("create the RocksDB build directory in OUT_DIR");

    let cmake = env::var("CMAKE").ok().filter(|c| !c.is_empty()).unwrap_or_else(|| "cmake".to_string());

    // Configure.
    let mut configure = Command::new(&cmake);
    configure.arg("-S").arg(&source_dir).arg("-B").arg(&build_dir).args(CMAKE_OPTIONS);
    if let Some(cxx) = env::var("CXX").ok().filter(|v| !v.is_empty()) {
        configure.arg(format!("-DCMAKE_CXX_COMPILER={}", cxx));
    }
    if let Some(cc) = env::var("CC").ok().filter(|v| !v.is_empty()) {
        configure.arg(format!("-DCMAKE_C_COMPILER={}", cc));
    }
    run(configure, "configure RocksDB (is cmake 3.12 or newer installed? set CMAKE to its path)");

    // Build the static library only. XEPAY_ROCKSDB_JOBS, when set, is the number of compilers that
    // run at once, with no cap (`make build` sets it to the number of CPUs). Otherwise NUM_JOBS,
    // which cargo sets, is used and capped at 8, because every RocksDB compiler process needs
    // about a GB of RAM.
    let explicit = env::var("XEPAY_ROCKSDB_JOBS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n >= 1);
    let jobs = match explicit {
        Some(n) => n.min(256),
        None => env::var("NUM_JOBS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(2)
            .clamp(1, 8),
    };
    let mut build = Command::new(&cmake);
    build
        .arg("--build")
        .arg(&build_dir)
        .args(["--target", "rocksdb"])
        .args(["--config", "Release"])
        .arg("--parallel")
        .arg(jobs.to_string());
    // Cargo shows nothing of a build script until it ends, so the output of the compilers goes to a
    // file that can be followed from another terminal:
    //   tail -f target/release/rocksdb-build.log      (target/debug/... for a debug build)
    let log = log_path();
    run_logged(
        build,
        &log,
        "build RocksDB (it needs a C++20 compiler: g++ 11 or newer, or clang++ 14 or newer)",
    );

    let library = build_dir.join("librocksdb.a");
    if !library.is_file() {
        panic!("RocksDB was built but {} does not exist", library.display());
    }
    emit_link(&build_dir, &target_os);
}

/// `<target>/<profile>/rocksdb-build.log`, or a file in `OUT_DIR` when the layout is unexpected.
fn log_path() -> PathBuf {
    let out = PathBuf::from(env::var("OUT_DIR").unwrap_or_else(|_| ".".to_string()));
    let profile_dir = out.ancestors().nth(3).map(Path::to_path_buf).unwrap_or_else(|| out.clone());
    profile_dir.join("rocksdb-build.log")
}

/// Run `command` with its output in `log`; when it fails, the end of the log is in the message.
fn run_logged(mut command: Command, log: &Path, what: &str) {
    let file = std::fs::File::create(log)
        .unwrap_or_else(|e| panic!("cannot create {}: {}", log.display(), e));
    let err = file
        .try_clone()
        .unwrap_or_else(|e| panic!("cannot use {}: {}", log.display(), e));
    command.stdout(file).stderr(err);
    let status = command
        .status()
        .unwrap_or_else(|e| panic!("cannot start the program to {}: {}", what, e));
    if !status.success() {
        let text = std::fs::read_to_string(log).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let tail = lines[lines.len().saturating_sub(40)..].join("\n");
        panic!("failed to {}: {}\nthe end of {}:\n{}", what, status, log.display(), tail);
    }
}

fn run(mut command: Command, what: &str) {
    let status = command
        .status()
        .unwrap_or_else(|e| panic!("cannot start the program to {}: {}", what, e));
    if !status.success() {
        panic!("failed to {}: {}", what, status);
    }
}

/// The path of the static C++ runtime of the C++ compiler, when it has one (`libstdc++.a`).
fn static_cxx_runtime() -> Option<PathBuf> {
    let cxx = env::var("CXX").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "c++".to_string());
    let output = Command::new(cxx).arg("-print-file-name=libstdc++.a").output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let path = PathBuf::from(text.trim());
    // The compiler prints the bare name when it does not know the file.
    if path.is_absolute() && path.is_file() {
        Some(path)
    } else {
        None
    }
}

fn emit_link(build_dir: &Path, target_os: &str) {
    println!("cargo:rustc-link-search=native={}", build_dir.display());
    println!("cargo:rustc-link-lib=static=rocksdb");
    if matches!(target_os, "macos" | "ios" | "freebsd" | "openbsd") {
        println!("cargo:rustc-link-lib=c++");
        return;
    }
    // Where the compiler has a static libstdc++, the node carries it, so that it does not need
    // libstdc++.so on the machine that runs it. Otherwise the shared one is used, and say so.
    match static_cxx_runtime() {
        Some(path) => {
            if let Some(dir) = path.parent() {
                println!("cargo:rustc-link-search=native={}", dir.display());
            }
            println!("cargo:rustc-link-lib=static=stdc++");
        }
        None => {
            println!("cargo:warning=no static libstdc++ found: the node needs libstdc++.so at run time");
            println!("cargo:rustc-link-lib=stdc++");
        }
    }
}
