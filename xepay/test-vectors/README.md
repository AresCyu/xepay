# `test-vectors/`

Known-answer files, in `src/`. They are written by a program in pure Python that shares no code with the Rust node (SHA3-256 comes from `hashlib`, Ed25519 is written out in the program), so the answers do not come from the code that they test.

| File | What it holds |
|---|---|
| `sha3_256.json` | Hashes |
| `keys.json` | Private keys and the public keys they give |
| `addresses.json` | Addresses of the networks |
| `networks.json` | Network constants |
| `transactions.json` | Signed transactions |
| `generate.py` | Writes the files; `--check` tells whether they are up to date (`make vectors-check`) |

Read by `tests/src/integration/vectors_test.rs` (the Rust code must give the same answers) and `tests/src/repo/test_vectors.py`. Never edit a `.json` file by hand: change `generate.py` and run it again.
