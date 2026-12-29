# Connector: OpenCode

| | |
|---|---|
| **Connector id** | `opencode` |
| **Covers** | OpenCode (terminal app) |
| **Format** | SQLite database in WAL mode, owned and written live by OpenCode, **undocumented** |
| **Parser version** | 3 |
| **Verified against** | The OpenCode source code (`anomalyco/opencode`, formerly `sst/opencode`, commit `73c95ab`, 2026-11-09; release 2.2.x), including the exact table definitions |
| **Accuracy** | Tokens, cache, reasoning, requests: **Exact** (**Partial** for sessions created before 1.0.100). Cost: **Estimated** |
| **Code** | [`crates/veyra-connectors/src/opencode`](../../crates/veyra-connectors/src/opencode) |
| **Fixtures** | [`tests/fixtures/opencode/v2.2/opencode.sql`](../../tests/fixtures/opencode/v2.2/opencode.sql) (synthetic, loaded into a WAL database by the tests) |

## Where it reads

Root: `$XDG_DATA_HOME/opencode`, else `~/.local/share/opencode` on **every** operating system (on Windows, `%USERPROFILE%\.local\share\opencode`). An absolute `OPENCODE_DB` moves the root to that file's folder; a file name alone is looked for in the root above.

| File | Read? |
|---|---|
| `opencode.db`, `opencode-<channel>.db`, the file name in `OPENCODE_DB` | Yes, through a snapshot |
| `opencode-next.db` | No (an import source merged into `opencode.db`) |
| `storage/` (JSON files before 1.2) | No; OpenCode moves them into the database |

## How it reads (ADR-015)

The database is opened read-only and copied in one step with SQLite's backup API into a private temporary file, which is deleted right after the queries. In WAL mode this never makes OpenCode's writers wait longer than an instant; a test keeps writing with a busy timeout of 100 ms, a fiftieth of the 5 seconds OpenCode uses, while Veyra reads. The snapshot holds everything OpenCode stores, including prompts, so the queries select **only** metadata columns and JSON fields with `json_extract`, never a whole `data` column. The database is re-read when its file, or a non-empty write-ahead log, changes.

## Tables and fields used

| Tables | Generation | Fields |
|---|---|---|
| `session_v2`, `session_message` (`type` `assistant` or `compaction`) | 2.0 and later | `id`, `session_id`, `parent_id`, `fork_session_id`, `directory`, `version`, `model.id`, `model.providerID`, `tokens.*`, `time.*` |
| `session_message.content[]`, `session_part` (`type` `tool`) | 2.0 and later | Tool `id`/`call_id`, `name`, `state.status` |
| `session`, `message` (`role` `assistant`) | 1.2 to 1.x | `id`, `session_id`, `parent_id`, `directory`, `path.cwd`, `version`, `modelID`, `providerID`, `tokens.*`, `time.*` |
| `part` (`type` `tool`) | 1.2 to 1.x | `callID`, `tool`, `state.status` |

## Mapping rules

| Rule | Detail |
|---|---|
| Both generations | 2.0 imports 1.x sessions with the same message ids and keeps the old rows. Each message is keyed `opencode:<message>` and counts once; the 2.0 copy wins |
| Tokens | `input` excludes cache reads and writes. Reasoning is counted apart from `output` in 2.0 and in sessions created by 1.4 or later, and within it before 1.4 (from the session's `version`). More reasoning than output can only be counted apart, as in an old session continued by a newer version |
| Unfinished replies | A reply is stored before it is complete. It counts nothing while its tokens are zero, is marked Partial until it is complete, and a later reading replaces it. Its time is when it was started, which does not change |
| Forks | Messages a fork copied from its parent (created before the fork) are left to the parent. 1.x gives the copies new ids and does not mark the session as a fork, but keeps the time each message was created (checked in the source of 1.0.100, 1.2.0 and 1.3.0) |
| Tool calls | Keyed `opencode:<message>:<call>`. OpenCode keeps the call ids of the model, and some models number them anew in every session (`functions.bash:0`) |
| Gateways | Provider `github-copilot`, `openrouter` or `opencode` (Zen) is recorded as the gateway; the vendor comes from the model |
| Cost | OpenCode's own `cost` is mostly its estimate from a public price list, so Veyra prices the tokens itself |
| Subagents | `parent_id` links a session to its parent |

## Known gaps

Sessions older than OpenCode 1.2 that were never opened by a newer version stay in JSON files and are not read. Messages of 0.x versions that spanned several steps may show only their last step. A 1.x fork that parser version 2 or older already counted stays counted twice for the messages it copied, since stored usage is kept when a parser changes.
