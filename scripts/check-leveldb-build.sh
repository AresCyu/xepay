#!/usr/bin/env bash
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
#
# Compile the copy of LevelDB in leveldb/ with the same flags as build.rs and run a small C
# program against its C API. No cargo, no network. Usage: scripts/check-leveldb-build.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cxx="${CXX:-c++}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/port"
cat > "$work/port/port_config.h" <<'EOF'
#define HAVE_FDATASYNC 1
#define HAVE_FULLFSYNC 0
#define HAVE_O_CLOEXEC 1
#define HAVE_CRC32C 0
#define HAVE_SNAPPY 0
#define HAVE_ZSTD 0
EOF

# The source list is the one in build.rs.
sources="$(sed -n '/^const SOURCES/,/^];/p' "$root/build.rs" | grep -o '"[^"]*\.cc"' | tr -d '"')"
count=0
for f in $sources; do
    "$cxx" -std=c++17 -O2 -fPIC -DNDEBUG -DLEVELDB_PLATFORM_POSIX=1 -DLEVELDB_IS_BIG_ENDIAN=0 \
        -I "$root/leveldb" -I "$root/leveldb/include" -I "$work" \
        -c "$root/leveldb/$f" -o "$work/$(echo "$f" | tr / _).o" &
    count=$((count + 1))
    if [ $((count % 8)) -eq 0 ]; then wait; fi
done
wait
ar crs "$work/libleveldb.a" "$work"/*.o

cat > "$work/smoke.c" <<'EOF'
#include <stdio.h>
#include <stdlib.h>
#include "leveldb/c.h"
int main(int argc, char **argv) {
  char *err = NULL;
  leveldb_options_t *o = leveldb_options_create();
  leveldb_options_set_create_if_missing(o, 1);
  leveldb_t *db = leveldb_open(o, argv[1], &err);
  if (err) { printf("open failed: %s\n", err); return 1; }
  leveldb_readoptions_t *ro = leveldb_readoptions_create();
  leveldb_writeoptions_t *ws = leveldb_writeoptions_create();
  leveldb_writeoptions_set_sync(ws, 1);
  leveldb_writebatch_t *b = leveldb_writebatch_create();
  leveldb_writebatch_put(b, "k", 1, "v", 1);
  leveldb_write(db, ws, b, &err);
  if (err) { printf("write failed: %s\n", err); return 1; }
  size_t n = 0;
  char *v = leveldb_get(db, ro, "k", 1, &n, &err);
  if (err || !v || n != 1 || v[0] != 'v') { printf("read back failed\n"); return 1; }
  leveldb_free(v);
  leveldb_close(db);
  printf("leveldb C API ok\n");
  return 0;
}
EOF
gcc -std=c11 -I "$root/leveldb/include" "$work/smoke.c" "$work/libleveldb.a" -lstdc++ -lpthread -o "$work/smoke"
"$work/smoke" "$work/db"
