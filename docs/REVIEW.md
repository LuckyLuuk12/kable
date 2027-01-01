# Rust review: Kable backend (`src-tauri`, `kable-macros`, `api-types`)

Kable's backend is the Rust side of a Tauri 2 Minecraft launcher: accounts, profiles, projects, launching, caching and logging, plus an internal proc-macro crate and a crate of shared DTOs. I reviewed it as **application code** (both helper crates are internal and unpublished), so `Result<T, String>` at the command boundary is accepted. All findings of the first two reviews are fixed, except the unused code that is kept on purpose (#34). #48, which came up while fixing, is fixed as well.

**Checks:** `cargo fmt --check` and clippy (default lints) are clean for all three crates. All tests pass: 56 in `src-tauri`, 2 in `kable-macros`, 1 in `api-types`.

**Evidence:** The fixes are covered by tests where that was practical. The app itself was not run, so sign-in, updating, Discord, shortcut launches and real modpack imports are only checked by reading and compiling.

## About this file

This is a living document that lists only open findings. Each review updates it in place:

- Fixed findings are removed. Git keeps the history.
- Finding numbers are permanent and never reused. New findings get the next free number (now 49), whatever section they are in.
- Re-check open findings, correct their line numbers, and add a row below.
- Paths are relative to `src-tauri/src/` unless they start with a crate name.

| Date | Commit | Scope | Result |
|---|---|---|---|
| 2027-01-01 | `8604b49` | All three crates | 10 must fix, 19 should fix, 10 consider |
| 2027-01-01 | `8604b49` + uncommitted changes | Fixes, then a second review of all three crates | #1-10, #14, #16, #20 fixed and removed; #41-47 added; #13 and #17 now must fix; 4 must fix, 20 should fix, 10 consider open |
| 2027-01-01 | `8604b49` + uncommitted changes | Fixes only, no new review | All open findings fixed and removed, except #34, which is kept on purpose; #48 added and fixed; only #34 is left |

## Must fix

Nothing open.

## Should fix

Nothing open.

## Consider

### 34. Unused and placeholder code (several files)
**Status:** kept on purpose. It may be needed later, for example to migrate between versions of Kable. Don't report it again
**Rule:** `dead_code`; Google Rust Style Guide
**What it covers:**
- `system/migration/*`, `system/kv_cache.rs`, `features/profiles/advanced.rs`, `ensure_profile_projects` in `features/projects/management.rs`, `system/cache/storage.rs`, and large commented blocks.
- `#[log]` in `kable-macros`, which expands to `crate::logging`. That doesn't exist, so it needs work before use. The crate's `README.md` describes other logging macros that are commented out.
- Unused DTO modules in `api-types`.
- Dependencies without uses. `src-tauri`: `anyhow`, `async-trait`, `fastanvil`, `lazy_static`, `modrinth-api`, `percent-encoding`, `rayon`, `resource_merger`, `serde_yaml`, `strum`, `thiserror`, `tiny_http`, `urlencoding`. `api-types`: `facet-typescript`, `modrinth-api`, `serde_json`, `serde_with`, `specta-serde`. This was checked by search only.

`ensure_profile_projects` needs care when it is used again: it installs the first search result for a filename, which can be a different project.

## What's already good

- **Project downloads** are staged, hash-checked and rolled back on failure. The `.mrpack` import checks paths, URLs, hashes and symlinks before it writes anything.
- **The symlink manager** refuses to overwrite or delete anything that isn't a symlink with the registered target.
- **The log store** is bounded and indexed incrementally, and no standard lock is held across an `.await` (`clippy::await_holding_lock` is clean).
- **Error messages** nearly always name the path or item that failed, which makes the `String` errors workable.

## Suggested lints

None of the crates has a `[lints]` table. The [BeautifulRust](https://github.com/morganlinton/BeautifulRust) config (`lints/lints.toml` and `lints/clippy.toml`) would keep the fixed findings from coming back, such as `unsafe` blocks without a `// SAFETY:` comment, `#[allow]`s without a reason and `unwrap()` calls. Turn lints on a few at a time: enabling everything at once gives several hundred warnings.
