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
| libsqlite3-sys (transitive) | 0.41.0 | MIT | crates.io | PR #27 (P6-D1-01). Contains and builds the SQLite source below |
| SQLite (bundled by libsqlite3-sys) | 3.55.0 | Public domain | sqlite.org | PR #27 (P6-D1-01) |
| vite (npm, dev) | 8.4.4 | MIT | npm | PR #21 (`P1-D2-01`) |
| vitest (npm, dev) | 5.1.2 | MIT | npm | PR #21 (`P1-D2-01`) |
| react (npm) | 19.3.1 | MIT | npm | #53 (`P1-D2-03`). Checked with `npm view` in `P0-D2-03` |
| react-dom (npm) | 19.3.1 | MIT | npm | #53 (`P1-D2-03`). Peer `react ^19.3.1` |
| @vitejs/plugin-react (npm, dev) | 6.3.1 | MIT | npm | #53 (`P1-D2-03`). Vite plugin for React |
| jsdom (npm, dev) | 31.3.0 | MIT | npm | #53 (`P1-D2-03`). DOM environment for component tests |
| @testing-library/react (npm, dev) | 16.3.3 | MIT | npm | #53 (`P1-D2-03`). Peer `react ^18 or ^19` and `@testing-library/dom` |
| @testing-library/dom (npm, dev) | 10.4.2 | MIT | npm | #53 (`P1-D2-03`). Required peer of `@testing-library/react` |
| @types/react (npm, dev) | 19.3.4 | MIT | npm | #53 (`P1-D2-03`). Types for React 19 |
| @types/react-dom (npm, dev) | 19.3.0 | MIT | npm | #53 (`P1-D2-03`). Types for React DOM 19 |
| axe-core (npm, dev) | 4.14.1 | MPL-2.0 | npm | #53 (`P1-D2-03`). Dev-only accessibility checks, used unmodified. MPL-2.0 is file-level copyleft and is never shipped in the app bundle |
| oxlint (npm, dev) | 1.98.0 | MIT | npm | #62 (R15). Linter for `apps/desktop` (TypeScript, react, jsx-a11y and import rules). Chosen over ESLint because typescript-eslint does not support TypeScript 7.1.2. Dev only, never shipped |
| react-aria-components (npm) | 1.23.0 | Apache-2.0 | npm | #56 (`P2-D2-03`). Dialog, trigger and modal for the revoke confirmation. Licence checked in `P0-D2-03` |
| tauri | 2.13.1 | Apache-2.0 OR MIT | crates.io | #69 (`P3-D1-03`). Desktop shell `apps/desktop/src-tauri`, no plugins. Pinned with `=` |
| tauri-build | 2.8.1 | Apache-2.0 OR MIT | crates.io | #69 (`P3-D1-03`). Build script and app-command permissions. Pinned with `=` |
| objc2, objc2-app-kit | 0.6.5, 0.3.2 | MIT; Zlib OR Apache-2.0 OR MIT | crates.io | #104 (`P8-D1-03`). The macOS folder picker. Built on macOS only. Pinned with `=` |
| @tauri-apps/api (npm) | 2.13.0 | Apache-2.0 OR MIT | npm | #69 (`P3-D1-03`). `invoke` for the Tauri transport only |
| @tauri-apps/cli (npm, dev) | 2.13.1 | Apache-2.0 OR MIT | npm | #69 (`P3-D1-03`). `tauri dev` and `tauri build`. Dev only |
| keyring | 3.6.3 | MIT OR Apache-2.0 | crates.io | `P6-D1-04`. Cloud API keys in the macOS keychain and Windows Credential Manager. Not built on Linux |
| ureq | 3.6.0 | MIT OR Apache-2.0 | crates.io | `P6-D1-04`. HTTPS requests to a cloud provider the user turned on |
| rustls, rustls-native-certs | 0.23.49, 0.8.5 | Apache-2.0 OR ISC OR MIT | crates.io | `P6-D1-04`. TLS with the system's certificates. Brings `aws-lc-rs` and `aws-lc-sys` (ISC, Apache-2.0, MIT, BSD-3-Clause) |
| zeroize | 1.9.2 | Apache-2.0 OR MIT | crates.io | `P6-D1-04`. Clears an API key from memory after use |

## Verified candidates (`P0-D1-03`, not used)

Checked on 2026-12-20 with a throwaway spike outside the repository: rustc and cargo 1.99.1, Node 26.13.1, npm 11.20.0, macOS (aarch64). The spike ran Cedar (empty policy set denies, a permit allows, a forbid overrides a permit), a bundled-SQLite round trip and an rmcp `ServerHandler` under Tokio. `cargo run` and `cargo clippy -- -D warnings` passed. A minimal Tauri 2 app passed `cargo check` only; it was not run. A candidate moves to the table above only in the PR that adds it.

| Name | Version checked | Licence | MSRV | Notes |
|------|-----------------|---------|------|-------|
| rmcp (official MCP Rust SDK) | 3.16.0 | Apache-2.0 | 1.88 | stdio needs features `server` and `transport-io` |
| tokio | 1.54.2 | MIT | 1.85 | |
| @modelcontextprotocol/sdk (npm) | 1.32.3 | MIT | - | Checked with `npm view` only. Node >= 18 |
| @xyflow/react (React Flow, npm) | 13.1.0 | MIT | - | `P0-D2-03`. Stretch only: Blast Radius is a list view (R8) |
| recharts (npm) | 3.11.3 | MIT | - | `P0-D2-03`. Stretch only: Live Lens is a summary table (R8) |
| tailwindcss (npm, dev) | 4.3.5 | MIT | - | `P0-D2-03` |
| @tailwindcss/vite (npm, dev) | 4.3.5 | MIT | - | `P0-D2-03`. Tailwind 4 Vite plugin |

These were checked but are not direct dependencies. Tokio still comes in through Tauri.

## Transitive dependencies

npm packages that ship in the app (`react`, `react-dom`, `react-aria-components`, `@tauri-apps/api` and everything they depend on, 17 packages, checked by script on 2026-12-23): MIT, Apache-2.0 and 0BSD only.

Rust crates (from `cargo metadata`, checked by script and by hand; CI also runs `cargo deny` against [deny.toml](deny.toml)): no GPL or AGPL packages. Outside the plain permissive set: `ar_archive_writer` 0.5.5 and `target-lexicon` 0.13.5 (Apache-2.0 WITH LLVM-exception), MPL-2.0 in the Tauri tree (`cssparser`, `cssparser-macros`, `dtoa-short`, `option-ext`, `selectors`), and `r-efi` (LGPL-2.1-or-later only as one option in an OR expression that also offers MIT and Apache-2.0).

## Disclosure

**Pre-existing work: none.** The repository started 2026-12-20, after the building period began.
