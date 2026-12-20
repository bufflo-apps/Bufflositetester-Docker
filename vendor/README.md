# Vendored oha 1.16.0

`oha-1.16.0/` is the complete source of oha 1.16.0
(https://docs.rs/crate/oha/1.16.0/source/src/), MIT licensed (see
`oha-1.16.0/LICENSE`, Copyright (c) 2020 hatoo).

BuffloSiteTester depends on it as a path dependency
(`oha = { path = "../vendor/oha-1.16.0" }` in `server/Cargo.toml`),
so building BuffloSiteTester compiles the oha library from this source
and links it into the app. No separate oha installation is needed.

Only packaging files were left out of the vendored copy: the demo GIF,
GitHub workflow files, and the upstream test suite (including its test
certificate/key). The library and binary sources under `src/` are
unchanged. `[dev-dependencies]` was removed from the vendored
`Cargo.toml` because the upstream tests are not vendored.
