# share.riseup.net client code (test fixtures)

Pinned copies of the web client that share.riseup.net serves, used by `../interop.rs` to
check that Blether's Up1 crypto matches Riseup's byte for byte. Downloaded 2026-12-08:

| File | Source | Licence |
|---|---|---|
| `encryption.js` | https://share.riseup.net/js/encryption.js | MIT (Up1, https://github.com/Upload/Up1) |
| `loadencryption.js` | https://share.riseup.net/js/loadencryption.js | MIT (Up1) |
| `config.js` | https://share.riseup.net/config.js (holds the public upload API key) | MIT (Up1) |
| `sjcl.min.js` | https://share.riseup.net/deps/sjcl.min.js (SJCL 1.0.3, per Up1's README) | BSD-2-Clause or GPL-2.0, see `SJCL-LICENSE.txt` |

`loadencryption.js` and `config.js` are not executed; they document how the plaintext is
built and which API key the web client uses. `riseup.mjs` runs `encryption.js` (a Web
Worker) in a node `vm` context.

To refresh: download the files again and run `cargo test -p up1 --test interop`.
