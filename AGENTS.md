# AGENTS.md

Working rules for anyone (human or AI agent) changing tokmeter. `CLAUDE.md` points here.

## What it is
A Rust CLI that samples the account's real Claude limit % (5-hour, weekly) every N minutes next
to the tokens this machine's Claude Code sessions spent, and reports "1% ≈ N tokens".
Read `README.md` first: what it reads, where data lives, the caveats.

## Layout
| Path | Holds |
|---|---|
| `src/main.rs` | clap CLI + dispatch only |
| `src/commands.rs`, `src/commands_scheduler.rs` | command bodies (printing, exit codes) |
| `src/transcripts/` | find, parse, dedupe, incrementally read `~/.claude/projects/**/*.jsonl` |
| `src/limits/` | limit %: `usage_api` (oauth/usage), `stored_login` (read-only token), `statusline_tap` |
| `src/sample.rs`, `src/store.rs` | one sample = limit % + tokens since last; files in the data dir |
| `src/report.rs`, `src/report_print.rs` | pair samples → 1% ≈ N tokens per account/tier/window |
| `src/scheduler/` | `install`: pure job builders (`job_files`) + per-OS activation (`os_activate`) |
| `tests/*.rs` | story tests, one file per area |

## Rules
- **Check before commit**: `scripts/check.sh` (fmt, clippy `-D warnings`, tests) — same as CI.
- **Format**: `rustfmt.toml` (140 columns). Lints: `[lints]` in `Cargo.toml`.
- **Files under ~200 lines**; split by concern, descriptive snake_case names.
- **Tests read as stories**: test names are sentences, plumbing lives in small helpers at the top
  of the test file, the body is helper calls + plain asserts. No network in tests; fixtures are
  shaped like real data with made-up ids.
- **RED-proof** every rule a test guards: re-introduce that regression, see the test fail, revert.
- **Token channels stay separate**: input, output, cache_read, cache_write_5m, cache_write_1h.
  Never sum them into one number in stored data.
- **Credentials are read-only**: never refresh, write or print the OAuth token (refresh tokens are
  single-use; refreshing would log the user's Claude Code out). Never log token values.
- **Be gentle with the usage endpoint**: it 429s frequent polling; keep the 60 s backoff floor and
  the 5-minute minimum interval.
- **Every sample carries account + plan + tier**; reports must never mix them.
- **Commits**: conventional (`feat:`, `fix:`, `docs:`, `ci:`, `build:`, `test:`), no AI
  references, author `anhttok <anhttok@users.noreply.github.com>` (set in repo-local git config).
- **Release**: bump `version` in `Cargo.toml`, commit, tag `vX.Y.Z`, push the tag; cargo-dist
  (`.github/workflows/release.yml`, `dist-workspace.toml`) builds installers. Regenerate the
  workflow with `dist generate` after changing `dist-workspace.toml`, never edit it by hand.

## Verified facts (don't re-derive)
- Transcript lines repeat per content block; same `message.id` → merge with per-channel MAX.
- Statusline input may carry one window, both or none; idle sessions repeat stale %.
- Keychain read via `/usr/bin/security` works from launchd on macOS without a prompt.
