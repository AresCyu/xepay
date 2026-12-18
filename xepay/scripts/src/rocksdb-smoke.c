/* Copyright (c) 2026 Aldianokto
 * Distributed under the Apache License, see the accompanying
 * file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
 *
 * A small program against the RocksDB C API, with the options of storage/src/kv/rocksdb.rs. It is
 * built and run by scripts/src/check-rocksdb-build.sh (no cargo). It prints the error messages that
 * RocksDB gives, because block_index.rs recognises a lock and a corruption by their text.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "rocksdb/c.h"

#define CHECK(cond, what) do { if (!(cond)) { printf("FAILED: %s\n", what); return 1; } } while (0)

static rocksdb_options_t *make_options(void) {
  rocksdb_options_t *o = rocksdb_options_create();
  rocksdb_options_set_create_if_missing(o, 1);
  rocksdb_options_set_paranoid_checks(o, 1);
  rocksdb_options_set_compression(o, 0);
  rocksdb_options_set_write_buffer_size(o, 16 * 1024 * 1024);
  rocksdb_options_set_max_background_jobs(o, 2);
  rocksdb_options_set_keep_log_file_num(o, 4);
  rocksdb_options_set_max_log_file_size(o, 1024 * 1024);
  return o;
}

/* "read <db>": open, read every entry with checksum verification, print the first error. */
static int read_all(const char *dir) {
  char *err = NULL;
  rocksdb_options_t *o = make_options();
  rocksdb_t *db = rocksdb_open(o, dir, &err);
  if (err != NULL || db == NULL) { printf("OPEN-ERROR: %s\n", err ? err : "(none)"); return 3; }
  rocksdb_readoptions_t *ro = rocksdb_readoptions_create();
  rocksdb_readoptions_set_verify_checksums(ro, 1);
  rocksdb_iterator_t *it = rocksdb_create_iterator(db, ro);
  for (rocksdb_iter_seek_to_first(it); rocksdb_iter_valid(it); rocksdb_iter_next(it)) {}
  rocksdb_iter_get_error(it, &err);
  if (err != NULL) { printf("READ-ERROR: %s\n", err); return 3; }
  printf("read ok\n");
  return 0;
}

int main(int argc, char **argv) {
  if (argc == 3 && strcmp(argv[1], "read") == 0) return read_all(argv[2]);
  if (argc < 3) { printf("usage: smoke <db dir> <plain file> | read <db dir>\n"); return 2; }
  char *err = NULL;
  rocksdb_options_t *o = make_options();
  rocksdb_t *db = rocksdb_open(o, argv[1], &err);
  CHECK(err == NULL && db != NULL, "open");

  rocksdb_readoptions_t *ro = rocksdb_readoptions_create();
  rocksdb_readoptions_set_verify_checksums(ro, 1);
  rocksdb_writeoptions_t *ws = rocksdb_writeoptions_create();
  rocksdb_writeoptions_set_sync(ws, 1);

  /* a batch with puts and a delete, synced */
  rocksdb_writebatch_t *b = rocksdb_writebatch_create();
  rocksdb_writebatch_put(b, "b", 1, "2", 1);
  rocksdb_writebatch_put(b, "a", 1, "1", 1);
  rocksdb_writebatch_put(b, "c", 1, "3", 1);
  rocksdb_writebatch_delete(b, "c", 1);
  rocksdb_write(db, ws, b, &err);
  rocksdb_writebatch_destroy(b);
  CHECK(err == NULL, "synced batch write");

  size_t n = 0;
  char *v = rocksdb_get(db, ro, "a", 1, &n, &err);
  CHECK(err == NULL && v != NULL && n == 1 && v[0] == '1', "read back");
  rocksdb_free(v);

  v = rocksdb_get(db, ro, "missing", 7, &n, &err);
  CHECK(err == NULL && v == NULL, "a missing key is NULL with no error");

  v = rocksdb_get(db, ro, "c", 1, &n, &err);
  CHECK(err == NULL && v == NULL, "a deleted key is gone");

  /* iterator: key order, deleted key absent, no error at the end */
  rocksdb_iterator_t *it = rocksdb_create_iterator(db, ro);
  rocksdb_iter_seek_to_first(it);
  char order[8] = {0};
  int count = 0;
  while (rocksdb_iter_valid(it)) {
    size_t kl = 0, vl = 0;
    const char *k = rocksdb_iter_key(it, &kl);
    rocksdb_iter_value(it, &vl);
    CHECK(kl == 1 && vl == 1, "entry sizes");
    order[count++] = k[0];
    rocksdb_iter_next(it);
  }
  rocksdb_iter_get_error(it, &err);
  CHECK(err == NULL, "iterator ends without an error");
  rocksdb_iter_destroy(it);
  CHECK(count == 2 && strcmp(order, "ab") == 0, "iteration order");

  /* a value of 0 bytes, to see what the engine does with it (the store refuses it anyway) */
  rocksdb_put(db, ws, "z", 1, "", 0, &err);
  CHECK(err == NULL, "empty value write");
  v = rocksdb_get(db, ro, "z", 1, &n, &err);
  printf("empty value reads back as: %s (len %zu)\n", v ? "non-NULL" : "NULL", n);
  if (v) rocksdb_free(v);

  rocksdb_flush_wal(db, 1, &err);
  CHECK(err == NULL, "flush_wal(sync)");

  /* write the memtable out as a table file, so that a test can damage it */
  rocksdb_flushoptions_t *fo = rocksdb_flushoptions_create();
  rocksdb_flushoptions_set_wait(fo, 1);
  rocksdb_flush(db, fo, &err);
  rocksdb_flushoptions_destroy(fo);
  CHECK(err == NULL, "flush to a table file");

  /* the same directory opened a second time in this process: the lock message */
  rocksdb_t *second = rocksdb_open(o, argv[1], &err);
  CHECK(second == NULL && err != NULL, "a second open of a held directory fails");
  printf("LOCK-ERROR: %s\n", err);
  rocksdb_free(err);
  err = NULL;

  rocksdb_close(db);

  /* reopen: the data is there */
  db = rocksdb_open(o, argv[1], &err);
  CHECK(err == NULL && db != NULL, "reopen");
  v = rocksdb_get(db, ro, "b", 1, &n, &err);
  CHECK(err == NULL && v != NULL && n == 1 && v[0] == '2', "data survived the reopen");
  rocksdb_free(v);
  rocksdb_close(db);

  /* a path that is a plain file */
  rocksdb_t *bad = rocksdb_open(o, argv[2], &err);
  CHECK(bad == NULL && err != NULL, "a plain file does not open");
  printf("PLAIN-FILE-ERROR: %s\n", err);
  rocksdb_free(err);

  rocksdb_readoptions_destroy(ro);
  rocksdb_writeoptions_destroy(ws);
  rocksdb_options_destroy(o);
  printf("rocksdb C API ok\n");
  return 0;
}
