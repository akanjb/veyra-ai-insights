# Connector: Google Antigravity

| | |
|---|---|
| **Connector id** | `antigravity` |
| **Covers** | Google Antigravity: desktop app, terminal (`agy`), editor, and inside other editors (ACP) |
| **Format** | One SQLite database in WAL mode per conversation, holding protobuf messages, **undocumented** |
| **Parser version** | 1 |
| **Verified against** | **Not verified on real conversations.** The field numbers come from open-source readers (see [Where the format comes from](#where-the-format-comes-from)) |
| **Accuracy** | Tokens, cache, reasoning, requests: **Partial** until verified. Cost: **Estimated** |
| **Code** | [`crates/veyra-connectors/src/antigravity`](../../crates/veyra-connectors/src/antigravity) |
| **Fixtures** | Made-up conversations written by [`veyra-testkit`](../../crates/veyra-testkit/src/antigravity.rs) |

## Where it reads

Roots: `~/.gemini/<app>/conversations`, each a source of its own on the Sources page.

| `<app>` | Interface |
|---|---|
| `antigravity` | Desktop |
| `antigravity-cli` | CLI |
| `antigravity-ide` | IDE |
| `antigravity-acp` | IDE |

| File | Read? |
|---|---|
| `<conversation>.db` | Yes, through a snapshot |
| `<conversation>.pb` (older versions) | No; only Antigravity itself can open them |
| `~/.gemini/<app>/brain/` (transcripts), `implicit/`, settings and sign-in files | **Never**; they are outside the roots |

Antigravity's local server and Google's private services are never called, and no sign-in data is read.

## How it reads (ADR-015, ADR-025)

Each database is copied into a private temporary snapshot, queried and the copy deleted. A conversation that is not open leaves no file behind in Antigravity's folder. The messages hold prompts and replies beside the counts, so the queries take single fields by number (`proto_int`, `proto_text`) and never a whole message.

## Tables and fields used

Field numbers from the outermost message inwards.

| Table | Field | Meaning |
|---|---|---|
| `gen_metadata.data` (one row per request) | `1.4.2` | Input without cache reads |
| | `1.4.3` | All output |
| | `1.4.4`, `1.4.5` | Cache writes, cache reads |
| | `1.4.9`, `1.4.10` | Thinking, visible reply (together `1.4.3`) |
| | `1.4.11` | Response id |
| | `1.19`, `1.21` | Model id, display name (either can be missing) |
| | `1.9.4` | Time (seconds, nanoseconds); newer versions leave it out |
| `steps.metadata` (`step_type` 15) | `9.11`, `20.3` | Response id and number of the request it belongs to |
| | `1` | Time |
| `trajectory_metadata_blob.data` | `1.1`, else `1.2`, else `7` | Project folder, as a `file://` address |
| | `2` | When the conversation began |
| | `5` | The conversation it was started from |

`1.4.1` is the number of the model and not a count.

## Mapping rules

| Rule | Detail |
|---|---|
| Requests | Keyed `antigravity:<response id>`, else `antigravity:<conversation>:<row>`. A request without any count (it failed) is left out |
| Copies | A copied conversation repeats the response ids of the original, so each counts once, in the conversation that was not started from another |
| Tokens | Input excludes the cache. Output includes thinking; without `1.4.3` it is thinking plus reply |
| Time | The request's own, else that of its step (by response id, then by number), else when the conversation began. Times before 2025 or after 2100 are ignored. A request without any time is reported as a problem |
| Model | The display name without the thinking level: `Gemini 3.1 Pro (High)` is `gemini-3.1-pro`. Without one, the id as stored, also without the thinking level: `gemini-4-neon-xhigh` is `gemini-4-neon`. Ids such as `gemini-pro-default` are routes that Google points to other models over time, so they are not guessed: such requests have no price, and are an unknown model in totals and named by the id in their session |
| Cost | Veyra prices the tokens itself; a Google plan is not billed per token |

## Models

The models of [Antigravity's selector](https://antigravity.google/docs/models), read on 2026-12-30, as Veyra shows them:

| Model | Price |
|---|---|
| Gemini Neon, Carbon, Helium, Hydrogen, 4 Argon | Yes |
| Gemini 3.8, 3.7, 3.6 and 3.5 Flash; Gemini 3.1 Pro | Yes |
| Claude Sonnet 5.5, Claude Opus 5.5 | Yes |
| Orchestrator, a preset that divides the work between two models | No: when a request names only the preset, nothing says which model replied |
| Nano Banana Pro (images) | No: images cost more per token than text, and the counts do not separate them. Whether Antigravity records these requests at all is not known |

A model that Google adds later is shown as an unknown model until it is added to [`registry/models.toml`](../../registry/models.toml); stored usage is then named and priced by itself.

## Where the format comes from

Google publishes none of this. The table above is what these readers agree on, looked at on 2026-12-30: [tokscale](https://github.com/junhoyeo/tokscale), [codeburn](https://github.com/getagentseal/codeburn/blob/main/docs/providers/antigravity.md), [Toki](https://github.com/choi138/toki) and [Recall](https://github.com/samzong/Recall). Exceptions: only codeburn describes field `5` of `trajectory_metadata_blob`, which here decides nothing but the conversation a copied request is shown in.

Codeburn also publishes 12 recorded requests of the terminal and the desktop app (2.19.1), with ids and text removed. In all of them thinking and reply add up to the output, and none holds a time, which is why the time of the step matters. They contain no conversation or step data.

## To verify on real conversations

Until this is done, every count stays **Partial**:

1. The counts of a terminal session against the figures of Antigravity's own status line.
2. That input excludes cache reads, for Gemini and for Claude models.
3. The time and project folder in current versions of all four apps.
4. That copies, helper agents and resumed conversations are not counted twice.

## Known gaps

Not counted: retried requests, history compression, conversations in `.pb` files and in `implicit/`. A copied request without a response id would count twice. Helper agents appear as sessions of their own, not linked to the conversation that started them. Tool calls are not reported. The project of an ACP conversation is known only if the database holds it.
