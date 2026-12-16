// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Build script. It does nothing unless the `native-leveldb` feature is on. With the feature it
//! compiles the copy of Google's LevelDB in `leveldb/` (BSD 3-clause, see `leveldb/LICENSE`) with
//! the system C++ compiler and links it statically, so the node needs no installed library and
//! no build crate. See `docs/NATIVE_LEVELDB.md`.
//!
//! The list of sources is the one of `leveldb/CMakeLists.txt` (library target, no tests, no
//! benchmarks, POSIX environment); `tests/repo/test_kv.py` keeps the two in step.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SOURCES: &[&str] = &[
    "db/builder.cc",
    "db/c.cc",
    "db/db_impl.cc",
    "db/db_iter.cc",
    "db/dbformat.cc",
    "db/dumpfile.cc",
    "db/filename.cc",
    "db/log_reader.cc",
    "db/log_writer.cc",
    "db/memtable.cc",
    "db/repair.cc",
    "db/table_cache.cc",
    "db/version_edit.cc",
    "db/version_set.cc",
    "db/write_batch.cc",
    "table/block_builder.cc",
    "table/block.cc",
    "table/filter_block.cc",
    "table/format.cc",
    "table/iterator.cc",
    "table/merger.cc",
    "table/table_builder.cc",
    "table/table.cc",
    "table/two_level_iterator.cc",
    "util/arena.cc",
    "util/bloom.cc",
    "util/cache.cc",
    "util/coding.cc",
    "util/comparator.cc",
    "util/crc32c.cc",
    "util/env.cc",
    "util/filter_policy.cc",
    "util/hash.cc",
    "util/logging.cc",
    "util/options.cc",
    "util/status.cc",
    "util/env_posix.cc",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var_os("CARGO_FEATURE_NATIVE_LEVELDB").is_none() {
        return;
    }
    println!("cargo:rerun-if-changed=leveldb");
    build_leveldb();
}

fn build_leveldb() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        panic!("the native-leveldb feature is not supported on Windows (LevelDB's POSIX environment is used)");
    }
    let big_endian = env::var("CARGO_CFG_TARGET_ENDIAN").map(|e| e == "big").unwrap_or(false);
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by cargo"));
    let source_dir = root.join("leveldb");
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));

    // The header that LevelDB's CMake build would generate from port/port_config.h.in.
    let apple = matches!(target_os.as_str(), "macos" | "ios");
    let port_dir = out.join("port");
    fs::create_dir_all(&port_dir).expect("create the port directory in OUT_DIR");
    let config = format!(
        "#ifndef STORAGE_LEVELDB_PORT_PORT_CONFIG_H_\n\
         #define STORAGE_LEVELDB_PORT_PORT_CONFIG_H_\n\
         #define HAVE_FDATASYNC {}\n\
         #define HAVE_FULLFSYNC {}\n\
         #define HAVE_O_CLOEXEC 1\n\
         #define HAVE_CRC32C 0\n\
         #define HAVE_SNAPPY 0\n\
         #define HAVE_ZSTD 0\n\
         #endif\n",
        if apple { 0 } else { 1 },
        if apple { 1 } else { 0 },
    );
    fs::write(port_dir.join("port_config.h"), config).expect("write port_config.h");

    let cxx = env::var("CXX").unwrap_or_else(|_| "c++".to_string());
    let ar = env::var("AR").unwrap_or_else(|_| "ar".to_string());

    // Compile in groups, so that the machine is used without starting 37 compilers at once.
    let jobs = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 8);
    let mut objects: Vec<PathBuf> = Vec::new();
    for group in SOURCES.chunks(jobs) {
        let mut running = Vec::new();
        for file in group {
            let object = out.join(file.replace('/', "_")).with_extension("o");
            let child = Command::new(&cxx)
                .args(["-std=c++17", "-O2", "-fPIC", "-DNDEBUG", "-DLEVELDB_PLATFORM_POSIX=1"])
                .arg(format!("-DLEVELDB_IS_BIG_ENDIAN={}", if big_endian { 1 } else { 0 }))
                .arg("-I")
                .arg(&source_dir)
                .arg("-I")
                .arg(source_dir.join("include"))
                .arg("-I")
                .arg(&out)
                .arg("-c")
                .arg(source_dir.join(file))
                .arg("-o")
                .arg(&object)
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .spawn()
                .unwrap_or_else(|e| panic!("cannot start the C++ compiler `{}`: {} (install g++ or clang++, or set CXX)", cxx, e));
            running.push((file, child));
            objects.push(object);
        }
        for (file, mut child) in running {
            let status = child.wait().expect("wait for the C++ compiler");
            if !status.success() {
                panic!("compiling leveldb/{} failed: {}", file, status);
            }
        }
    }

    let archive = out.join("libleveldb.a");
    let _ = fs::remove_file(&archive);
    let status = Command::new(&ar)
        .arg("crs")
        .arg(&archive)
        .args(&objects)
        .status()
        .unwrap_or_else(|e| panic!("cannot start `{}`: {}", ar, e));
    if !status.success() {
        panic!("creating {} failed: {}", archive.display(), status);
    }

    emit_link(&out, &target_os);
}

fn emit_link(out: &Path, target_os: &str) {
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=leveldb");
    let cxx_runtime = if matches!(target_os, "macos" | "ios" | "freebsd" | "openbsd") {
        "c++"
    } else {
        "stdc++"
    };
    println!("cargo:rustc-link-lib={}", cxx_runtime);
}
