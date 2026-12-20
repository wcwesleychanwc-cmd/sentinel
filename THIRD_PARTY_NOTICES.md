# Third-party notices

Every dependency is listed here before it is added. Licences are verified before a dependency is added to any manifest. Verification is recorded in the PR that adds the dependency.

| Name | Version | Licence | Source | Added in PR |
|------|---------|---------|--------|-------------|
| serde | 1.0.230 | MIT OR Apache-2.0 | crates.io | #3 |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | crates.io | #3 |
| ts-rs | 12.0.1 | MIT | crates.io | #3 |
| unicode-normalization | 0.1.26 | MIT OR Apache-2.0 | crates.io | PR #23 |
| tinyvec (transitive) | 1.13.3 | Zlib OR Apache-2.0 OR MIT | crates.io | PR #23 |
| typescript (npm, dev) | 7.1.2 | Apache-2.0 | npm | #3 |
| rusqlite (feature `bundled`) | 0.44.0 | MIT | crates.io | PR #27 (P6-D1-01) |
| vite (npm, dev) | 8.4.4 | MIT | npm | PR #21 (`P1-D2-01`) |
| vitest (npm, dev) | 5.1.2 | MIT | npm | PR #21 (`P1-D2-01`) |

## Verified candidates (`P0-D1-03`, not yet added)

Checked on 2026-12-20 with a throwaway spike outside the repository: rustc and cargo 1.99.1, Node 26.13.1, npm 11.20.0, macOS (aarch64). The spike ran Cedar (empty policy set denies, a permit allows, a forbid overrides a permit), a bundled-SQLite round trip and an rmcp `ServerHandler` under Tokio. `cargo run` and `cargo clippy -- -D warnings` passed. A minimal Tauri 2 app passed `cargo check` only; it was not run. A candidate moves to the table above only in the PR that adds it.

| Name | Version checked | Licence | MSRV | Notes |
|------|-----------------|---------|------|-------|
| rmcp (official MCP Rust SDK) | 3.16.0 | Apache-2.0 | 1.88 | stdio needs features `server` and `transport-io` |
| tokio | 1.54.2 | MIT | 1.85 | |
| serde | 1.0.230 | MIT OR Apache-2.0 | 1.71 | |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | 1.71 | |
| tauri | 2.13.1 | Apache-2.0 OR MIT | 1.92 | `cargo check` needs `tauri.conf.json`, the `frontendDist` directory and an RGBA icon |
| tauri-build | 2.8.1 | Apache-2.0 OR MIT | 1.92 | |
| @tauri-apps/api (npm) | 2.13.0 | Apache-2.0 OR MIT | - | Checked with `npm view` only |
| @tauri-apps/cli (npm) | 2.13.1 | Apache-2.0 OR MIT | - | Checked with `npm view` only |
| @modelcontextprotocol/sdk (npm) | 1.32.3 | MIT | - | Checked with `npm view` only. Node >= 18 |

Transitive licence review (from `cargo metadata`, checked by script and by hand): no GPL or AGPL packages. Outside the plain permissive set: `ar_archive_writer` 0.5.5 and `target-lexicon` 0.13.5 (Apache-2.0 WITH LLVM-exception), MPL-2.0 in the Tauri tree (`cssparser`, `cssparser-macros`, `dtoa-short`, `option-ext`, `selectors`), and `r-efi` (LGPL-2.1-or-later only as one option in an OR expression that also offers MIT and Apache-2.0).

## Disclosure

**Pre-existing work: none.** The repository started 2026-12-20, after the building period began.
