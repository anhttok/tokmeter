# tokmeter

How many tokens is 1% of your Claude Code limit? `tokmeter` samples your real
5-hour and weekly limit percentage every 5 minutes, next to the tokens your local Claude Code
sessions spent, and tells you the exchange rate.

Unofficial; not affiliated with Anthropic. Works with Claude Code subscriptions (Pro/Max).

## Install
```sh
# macOS / Linux
curl -LsSf https://github.com/anhttok/tokmeter/releases/latest/download/tokmeter-installer.sh | sh
# Windows (PowerShell)
powershell -c "irm https://github.com/anhttok/tokmeter/releases/latest/download/tokmeter-installer.ps1 | iex"
# or, with Rust installed
cargo install --git https://github.com/anhttok/tokmeter
```

## Use
```sh
tokmeter install                 # run `sample` every 5 min (launchd / systemd --user / Task Scheduler)
tokmeter install --interval 10m  # your own interval: 5m–60m, default 5m (re-run to change it)
tokmeter status                  # installed? last sample, last error, last statusline tap
tokmeter now                     # limit % right now + tokens since the last sample
tokmeter report                  # 1% ≈ N tokens of the 5-hour limit, per account and plan
tokmeter report --window 7d      # same for the weekly limit (--since 2d, --account, --tier, --json)
tokmeter tokens --since 5h       # tokens your local sessions spent, per model
tokmeter limits                  # limit % from the usage API (plan, tier, account)
tokmeter uninstall               # stop the job; samples are kept
```

## Recommended: feed it from your statusline
Claude Code passes the limit % to your statusline command on every refresh. Add one line to
your statusline script so tokmeter can use it instead of calling the usage API (which answers
429 when other tools poll it too):

```bash
input=$(cat)                                                   # your script probably does this already
{ printf '%s' "$input" | tokmeter tap >/dev/null 2>&1 & }      # add this line
```

`tokmeter tap` is silent, always exits 0 and never changes your statusline output. A refresh
may carry one window, both or none, and idle sessions repeat the numbers of their last turn,
so each window is kept separately and, within one reset window, the highest reading wins.
When the tap lacks a window, `sample` asks the usage API for it. The tap assumes one Claude
account per machine.

## How it reads data
- **Limit %**: from your statusline (`tokmeter tap`, readings younger than 10 minutes), else
  `GET api.anthropic.com/api/oauth/usage` with the token Claude Code already stores
  (macOS Keychain `Claude Code-credentials`, else `~/.claude/.credentials.json`). Read-only: it never
  refreshes or writes your credentials. Uses `utilization_precise` when available.
- **Tokens**: Claude Code transcripts `~/.claude/projects/**/*.jsonl` (incl. subagents), read
  incrementally. Each API message counted once (`message.id` + `requestId`), taking the maximum of each
  token type across repeated lines. Token types kept separate: input, output, cache read,
  cache write 5m, cache write 1h.
- **Data**: `samples.jsonl` in your data dir (macOS `~/Library/Application Support/tokmeter`,
  Linux `~/.local/share/tokmeter`, Windows `%APPDATA%\tokmeter`, or `TOKMETER_DATA_DIR`). Every
  sample is tagged with account, plan and rate-limit tier (account id from the stored login, else
  `oauthAccount.accountUuid` in Claude Code's `.claude.json`; email and name are never read), and `report` groups by them, so switching
  accounts or plans never mixes rates. Nothing leaves your machine except the usage request.
- **Report**: pairs consecutive samples of the same account, tier and reset window; a rise in %
  with no local tokens is set aside as "used elsewhere".

## Caveats
- The % is account-wide; tokens are counted on this machine only. Usage from other machines or
  claude.ai is detected (Δ% with no local tokens) and left out of the ratio.
- The usage endpoint is undocumented and may change, and it answers 429 to frequent polling;
  tokmeter backs off as long as the server asks (at least 60 s).
- Windows: the task is registered to run whether or not you are logged on (S4U, no stored
  password); if Windows refuses that (non-admin account), it runs while you are logged on.
- Linux: the timer runs while you are logged in; `loginctl enable-linger $USER` keeps it running
  after logout.

## Credits
Logic studied from (re-implemented, not copied): ccusage (dedupe keys, 1h cache split, blocks),
t3code (per-channel max merge), burnrate / CodexBar / clauth (usage endpoint, credentials,
backoff). MIT.
