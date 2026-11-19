# Context Manager: handoff for a rebuild

Exported 2026-11-09 from the `hacktoberfest` repo (`context-manager/` plus the `brain/` notes). This file is meant to stand on its own: someone starting a new project to rebuild or expand the Context Manager should not need the old repo. Where the old repo has something worth copying, section 12 says where to find it.

Evidence labels used throughout:
- **Verified**: seen in a real Claude Code run, with request bodies captured by a logging proxy.
- **Documented**: stated in the mod type declarations or docs, but never exercised.
- **Unverified**: neither.

Everything below was tested on **Claude Code 2.1.311** (benchmarks on 2.1.312), headless `claude -p` with stream-json, using `--model haiku`. Other versions are untested.

---

## 1. What it is and why

**Context Manager** is a Claude Code mod (plugin) that takes over compaction. When Claude Code compacts a conversation, the mod:

1. saves every message to an archive on disk,
2. replaces the active history with a **task-state manifest** (a summary of the task) plus the most relevant recent turns, kept word for word,
3. registers two tools, `search_archive` and `get_archived`, so Claude can find and re-read archived messages later.

**Core principle:** information can leave active context without being permanently lost.

**Problem it solves:** a long Claude Code session fills up with requirements, file contents, tool output, debugging attempts and decisions. Built-in compaction replaces all of it with one generic summary, which can drop details that turn out to matter later. Context Manager keeps the originals and lets the model get them back.

**What makes it different:** it is not a memory file or a better summarizer. It decides *which original messages stay* at compaction time, and the archive is the source of truth.

**Measure of success:** reliable control over the active context, not a clever summarizer. Never losing data comes before shrinking the context.

### Goals (from the PRD)
1. Keep less conversation history in active context.
2. Keep the original history in an external archive, as complete as the integration allows.
3. Keep requirements, decisions, task state and anything unfinished work needs.
4. Let Claude search and retrieve archived information.
5. Apply compaction in a running session without a restart. The mod still has to be loaded when the session starts.
6. Measure the real reduction and prove that omitted facts can be recovered.
7. Fail safely if archiving, optimizing or replacing fails.

### Non-goals for the MVP
A new coding agent; changing every model request; multiple agents or model providers; cloud sync; a graphical dashboard; vector or embedding search; guaranteed better results than built-in compaction; rewriting Claude Code's on-disk transcript.

---

## 2. Status of the first build (where the old repo stopped)

- MVP fully implemented: specs 00-08 and work packages WP1-WP6.
- `npm test`: **293/293** passing (Node 22, no dependencies). `claude plugin validate plugin` passes.
- Real headless runs: scenarios **S1-S7** and all six **S6 fallback variants** pass, so the release gate is met.
- A safety review was done and fixes applied (section 9).
- Nothing was ever committed to git.
- **Never tested:** the interactive terminal UI (only a manual procedure exists), parallel tool calls in real runs, thinking blocks in real runs, repeated benchmark runs (each pair ran once), compaction triggered naturally rather than forced, prompt-cache effects, and other Claude Code versions.

---

## 3. Platform facts: Claude Code mods (the most reusable part)

This is the hard-won ground truth. Rebuild on these facts, and check them again on whatever Claude Code version you target.

### 3.1 Loading and sandbox
| Fact | Status |
|---|---|
| Mods load only if the plugin has `hooks/hooks.json` listing `modules`. Load with `claude --plugin-dir <dir>`. Load failures show only on stderr, in text mode. | Verified |
| The hooks module may import only its own files by relative path and `"claude-code"`. `node:*` modules, npm packages and dynamic `import()` stop the module from loading. A vendored plain-ESM file imported by relative path works. | Verified |
| Available globals: `crypto.subtle` (SHA-256 works), `TextEncoder`, `structuredClone`, `JSON`, `Date`. Not available: `fetch`, `eval`, `process` (referencing `process` fails at load time). Use `$.clock` for time. | Verified |
| `$` may only be passed to **top-level** functions in the hooks module. Reading `$.fs` as a value, or passing `$` deeper, is rejected by `claude plugin validate`. Write `$.fs...` at each call site, or use small top-level `io*` helpers that take `$`. | Verified |
| `$.fs` has `read`, `write` (creates parent dirs), `list`, `exists`, `stat`, `ancestors`. It has **no append, delete, mkdir or move**. Max **4 MiB per read or write**. Relative paths resolve against the session cwd. `~` is **not** expanded. Reading a file right after writing it in the same hook works. A 1 MB JSON file takes about 7 ms to write or read. | Verified |
| `$.plugin.root` is the plugin directory. `userConfig` arrives as the second argument to `register`. | Verified |
| `$.store` (per-plugin JSON, 4 MiB total) works. `$.state`, `$.env`, `$.model.complete` and `$.ui.log` exist. | Store verified, rest documented |
| `$.http.fetch` to 127.0.0.1 works from `session.start`, `tool.call` and `session.compact` (3-31 ms, no prompt). `$.process.run(argv)` works in `-p` mode. Neither was used by the MVP. | Verified |
| Hook budget is **10 s** (`next.budget.ms`). Only the hook's own compute and `$.clock` waits count; `$` I/O and `next()` are free. **If a `session.compact` hook goes over budget, its messages are discarded and built-in compaction runs.** | Verified |
| `$.session.usage()` returns context tokens, window and percent. | Verified |
| Reloading a `--plugin-dir` mod resets in-memory state, so keep state on disk. | Documented |
| Mods can be switched off by `--bare`, `--safe-mode`, `disableAllHooks`, `allowManagedModsOnly`, or a remote rollout switch. | Documented |

### 3.2 The `session.compact` hook
| Fact | Status |
|---|---|
| `e = {trigger, messages}`, with `instructions` only on a manual `/compact <text>`. Each message is `{role, text, toolUses, toolResults?, handle}`. | Verified |
| Returning `{messages: [...]}` **without calling `next()`** replaces the conversation for later requests in the same process, and Claude Code's summarizer **is skipped** (no summarizer API call is made). | Verified |
| Returning original messages **unchanged with their `handle`** keeps them intact, including tool_use/tool_result pairs. A copy that went through JSON and back works the same. If you change the text of a message that has a handle, the changed text is sent. | Verified |
| `handle` is a UUID string and **is not stable**: kept messages get new handles at the next compaction (0 of 15 matched). Never use it as an identity. | Verified |
| Assistant `toolUses[]` items look like `{tool_use_id, tool, input, result:{raw}, text}`, with the result embedded. The user message that follows has `text:""` and `toolResults:[{tool_use_id, text, isError, result}]`. A thinking-only assistant turn shows up as `text:""` with no `toolUses`. | Verified |
| The hook sees only this reduced view. **Thinking blocks, images and other raw content blocks are not included.** Only Claude Code's internal transcript file has everything, and its format changes between versions. | Verified |
| Claude Code **silently repairs invalid lists**. It strips an orphan tool_result, merges consecutive user messages, and adds fake `"[Tool result missing due to internal error]"` results. These repairs insert junk, so never depend on them. | Verified |
| A replacement that ends with a user message gets merged into the next user turn. | Verified |
| `next({...e, messages: trimmed})` makes built-in compaction summarize only the trimmed list. `next(e)` unchanged is pure built-in compaction. | Verified |
| `next()` with only 2 messages fails ("Not enough messages to compact") and the conversation stays unchanged. A 2-message list returned **directly** from the hook is accepted. | Verified |
| `{skip: reason}` leaves the conversation unchanged and makes no summarizer call. The stream shows `compact_result:"failed"` and `compact_error:"skipped: <reason>"`. | Verified |
| A hook that **throws is silently ignored and built-in compaction runs**. Anything not yet written to disk is lost, so archive first. | Verified |
| Returning without `next()` also skips any later `session.compact` hooks, including built-in ones such as the AGENTS.md plugin. The effect of that was never examined. | Documented |
| On a 2nd compaction, `e.messages` contains our manifest (now with a handle), our ack, the kept originals (with new handles), the previous `/compact` messages (`<command-name>/compact`, `<local-command-stdout>Compacted`), then the new turns. The manifest text comes back unchanged, so a marker line can identify our own messages. | Verified |
| The on-disk transcript **keeps the original messages** after a replacement. It is not what the model sees. | Verified |

### 3.3 Triggers and lifecycle
| Fact | Status |
|---|---|
| Triggers are `manual`, `auto`, `plugin` and `precompute`. | Documented |
| `auto` fires before the API request of the turn that crosses the threshold. You can force it in a child process with `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=<pct>` plus `CLAUDE_CODE_AUTO_COMPACT_WINDOW=100000`. The threshold appears to be `min(window*pct/100, window-13000)` (read from strings in the binary). | Verified |
| **On `auto`, `e.messages` ends with the pending user prompt.** If the replacement drops it, the prompt is lost and the model answers as if there was no request. Always keep the last user message as the last message. | Verified |
| `precompute` **never fired** in about 12 runs (it is gated by a remote flag). Return `{skip}` with no side effects. | Unverified |
| `--resume <id>` and `--continue` resume the **replacement** history with the same session id. Mod memory resets and `session.start` fires again, so persist counters to disk. | Verified |
| After `--resume`, assistant messages can appear **twice** in `e.messages` (for example `ready, ready`), and `thinking:""` blocks appear. | Verified |
| The session id can change without a `session.start` (after `/clear`). Read it fresh on every hook call and never cache "the current session". | Design rule |
| `$.session.compact()` is **refused inside `command.run`** and **not available in headless `-p`/SDK** sessions. In headless mode, sending the user message `/compact` over stream-json triggers the hook with `trigger: manual`. | Verified |
| The stream for any compaction shows `system/status "compacting"`, then `compact_result:"success"`, then `system/compact_boundary` with `compact_metadata {trigger, pre_tokens, post_tokens, duration_ms}`. Built-in compaction adds `preserved_segment`. Nothing explicitly marks a hook replacement apart from a small `duration_ms`. | Verified |

### 3.4 Tools, permissions and config
| Fact | Status |
|---|---|
| Register tools with `$.tool.register` at `session.start` and handle them in `tool.call`. The model sees them as `mcp__<plugin>__<name>`. | Verified |
| Tool arguments are **spread onto the event** (`e.query`, `e.limit`). **`e.tool` is reserved** for the full tool name, so never name an argument `tool` (hence `tool_filter`). | Verified |
| A `tool.check` hook returning `{decision:'allow'}` lets the mod's tools run **without `--allowedTools`**, in headless mode too. | Verified |
| **`userConfig` defaults override `config.json`**: Claude Code fills in every default declared in the manifest. Fix: declare no `default` in `plugin.json` userConfig entries. An unset key then arrives as `""`, so drop empty strings before merging. `claude plugin validate` rejects a field that has `options` but no default, so declare neither. | Verified |
| `request.messages` (as the proxy sees it) contains `role:"system"` entries, including an environment block of about 25k chars. The mod never sees them. | Verified |
| About **75k characters of every request body are fixed overhead** (system prompt, tool definitions, and roughly 20k chars of context blocks re-attached to the first user message). Size reductions only matter, and should only be reported, for large conversations. | Verified |

### 3.5 Windows and dev-environment gotchas
- Git Bash rewrites a leading `/` argument into a path. Send `/compact` over stdin/stream-json, or set `MSYS_NO_PATHCONV=1`.
- When `claude` is spawned with `shell: true`, `child.kill()` kills only the shell and leaves `claude.exe` running. Kill the whole process tree with `taskkill /T /F`.
- A usage-limit response looks like a normal `result` with "You've hit your session limit" and `is_error`. Real runs are impossible until the limit resets.
- Sonnet subagents stalled under a 600 s no-progress watchdog during long e2e and benchmark commands. Keep each command under about 8 minutes and run one scenario or mode per command.
- In this setup, subagents were refused when they tried to write report files. Have them return findings as text.

---

## 4. Architecture decisions (D1-D10)

**D1. Everything runs inside the mod: no service process, no frontend.** The sandbox can do all the MVP work: JSON files via `$.fs`, hashing via `crypto.subtle`, keyword search in JS. A local FastAPI/SQLite service is reachable through `$.http.fetch`, but it adds a process to keep alive and a failure point on every compaction, and the MVP gained nothing from it. *Revisit if* the archive outgrows in-memory search or semantic search is added. **If the rebuild adds a service, design for the service being down: archive locally first.**

**D2. Pure core plus a thin adapter.** `core/*.js` is plain ESM with no `$`, no I/O, no Node built-ins and only relative imports. It takes data, returns data, and returns planned writes as `{path, text}`. Only `register.js` touches `$`. The same core runs under plain Node for the CLI and the tests. This was the best structural choice in the first build: 293 tests run without Claude Code.

**D3. Keep originals by handle; only the manifest is new.** The replacement is `[manifest (user, no handle), ack (assistant, no handle), ...kept originals unchanged with their handles, pending prompt if any]`. Kept messages are never edited, not even to trim oversized tool output.

**D4. Turn groups are the unit of retention.** A group starts at a user message that has non-empty text and is not just carrying tool results, and runs until the next such message. Tool pairs never cross a group boundary, so keeping or dropping whole groups can never orphan a tool_use or tool_result.

**D5. Identity is a sequence number plus a content hash, never the handle.** Archive ids are `m<seq>` from a per-session counter stored on disk. Messages seen again (kept originals, our own manifest and ack, `/compact` messages) are recognized and not archived twice.

**D6. Archive location** defaults to `.ctx-manager/` relative to the session cwd. `--resume` is scoped to the project directory, so the archive is found again. On first use the mod writes `<archiveDir>/.gitignore` containing `*`.

**D7. Fallback policy depends on the trigger.** Each trigger falls back to either `skip` (conversation unchanged) or `native` (`next(e)`). Defaults: manual = skip, auto = native, plugin = skip. **Archive failure is not configurable**: skip on manual and plugin, native on auto, because skipping on auto lets the context overflow (and Claude Code's transcript still has the originals). `precompute` always skips. Never throw on purpose.

**D8. All triggers take the same path.** If the last input message is a user message, it stays last in the replacement.

**D9. Retrieval is two tools**, `search_archive` and `get_archived`, scoped to the current session.

**D10. Every measurement names its method**: proxy bytes, `messages` JSON chars, chars/4 estimate, `$.session.usage()` tokens, or `compact_metadata`. Never mix methods.

---

## 5. The pipeline (one `session.compact` call)

```
normalize(e.messages) → groups → planArchive → write chunks, read back, verify → COMMIT session.json
→ audit → plan → reconcile task state → renderManifest → buildReplacement → validateReplacement
→ persist plan/state/run → commit lastRun → return {messages}
```

Order of checks inside `onCompact`:
1. `precompute` → `{skip}`, no I/O.
2. `enabled:false` → `next(e)`.
3. `e.agentId` set (a subagent) → `next(e)`. Subagent transcripts are not managed.
4. Fewer than 3 messages → `{skip}`.
5. Read the session id fresh, then load, create or rebuild the session.
6. Normalize, plan the archive, **commit the archive**. Any failure up to here is an *archive failure* (F5).
7. `passthrough` mode → `next(e)` and record the run.
8. Check `aborted()`. Optimize; on error use the fallback. Validate; on failure use the fallback.
9. `dry-run` mode → persist plan, state and run, then `{skip}`.
10. Persist, check `aborted()` again, then return the replacement.

`next()` (built-in compaction) is called **at most once** per compaction: the promise is memoized. Bookkeeping failures after it are logged and ignored.

### Fallback table
| # | Condition | Returns | Run status |
|---|---|---|---|
| F1 | `precompute` | `{skip}` | none |
| F2 | disabled | `next(e)` | none |
| F3 | subagent | `next(e)` | none |
| F4 | fewer than 3 messages | `{skip}` | none |
| F5 | archive failure | manual/plugin: `{skip}`; auto: `next(e)` | failed / native, `archive:<code>` |
| F6 | optimize error | `fallback[trigger]` | skipped/native, `optimize:<code>` |
| F7 | validation failed | as F6 | `validation:<rule>` |
| F8 | no reduction | as F6 | `no-reduction` |
| F9 | passthrough mode | `next(e)` | native, `mode-passthrough` |
| F10 | dry-run mode | `{skip}` | dry-run |
| F11 | persist failure after the commit | as F6 | `persist:<code>` |
| F12 | over the time budget (aborted) | `{skip}` | skipped, `aborted` |
| F13 | unexpected throw after the commit | as F6 | `unexpected:<name>` |
| F14 | success | `{messages}` | replaced |

---

## 6. Core algorithms (what is worth keeping)

### 6.1 Normalize and group
- Message kinds: `derived` (the manifest or ack, matched **exactly**: the manifest's first line must be exactly `[ctx-manager manifest v1 | session <id> | run r<n>]` and the ack must equal `ACK_TEXT`; a prefix match is not enough, because a user could paste the marker), `artifact` (user text starting with `<command-name>`, `<local-command-stdout>` or `<local-command-caveat>`), and `original`.
- `isPendingPrompt`: the last message is a user message with non-empty text, no tool results, and is not derived. **Artifacts are not excluded**: on `auto` the pending prompt can be an expanded slash command.
- Grouping, in one pass: a derived message closes the current group. The pending prompt always starts its own last group. An artifact goes to `ungrouped`. A user message with real text starts a new group. Anything else joins the current group, or `ungrouped` if no group is open.
- Proof that the result is valid: a group that doesn't end on a user message ends on an assistant message, so joining whole groups always gives assistant → user. The manifest/ack prefix also joins as assistant → user. Messages inside a group keep their input order. This was tested on 500 random transcripts.

### 6.2 Archive planning and carry detection
- Hash = SHA-256 of canonical JSON (sorted keys) of `{role, text, toolUses, toolResults}`.
- **Carry detection** tells kept originals (seen again at the next compaction) apart from new messages. It walks the candidates in order against `lastRun.keptHashes`, allowing up to 8 entries to be skipped (`CARRY_LOOKAHEAD = 8`). **A skip-ahead match is refused if a skipped kept hash appears again later**, which fixes the duplicate replay after `--resume`. A kept message that fails to match is archived again (a duplicate, which is accepted).
- New messages get `seq = nextSeq + n` and id `m<seq>`. Records are packed into chunk files of at most 3 MiB. Records over 1 MiB are split into 262,144-char parts.

### 6.3 Deterministic auditor (rules R1-R8)
| Rule | Applies to | Category |
|---|---|---|
| R1 | First group (objective). Only if no derived message comes before it. | critical (priority 1000) |
| R2 | User message with requirement wording (`must`, `should`, `never`, `always`, `require`, `constraint`, `need to`, `don't`, `do not`) | critical (priority 100 + 5 × sentences, up to 20) |
| R3 | Assistant message with decision wording (`decided`, `we'll`, `going with`, `chose`, `plan:`) | useful |
| R4 | Tool error. Stale if a later identical call (same tool and input) succeeded, otherwise useful. | stale / useful |
| R5 | Repeated identical tool calls: every one except the last | redundant |
| R6 | Tool result longer than `oversizeChars` (8000) | recoverable |
| R7 | The last K groups | useful, keep |
| R8 | `/compact` messages | redundant |

### 6.4 Optimizer (retention plan)
1. K = `min(keepRecentGroups, N)`. Reduce K while the last K groups exceed `maxKeptChars`, but never below 1.
2. Always keep the last K groups, except "dangling" ones (a non-last group that ends on a user message would break alternation). The pending prompt group is always kept.
3. Fill the remaining budget with **critical** groups by priority (then newest first). Critical groups with oversize output are dropped, but their requirement text goes into the manifest.
4. Drop everything else. The validator, not the planner, decides "no reduction".

### 6.5 Task state (`reconcile`) and manifest
Task state sections: objective, requirements, decisions, outstanding, errors, completed, files, archiveRefs. Each item carries refs like `[m3]`. Merge rules:
- **objective**: keep the previous one, but switch when new user text signals a change (`new task`, `instead`, `switch to`, `change of plan`, `forget that`).
- **requirements / decisions**: merge with earlier items, dropping duplicates by normalized text. Capped at 20 items each.
- **completed**: for each dropped group, a line like `Q: <user text> -> A: <last assistant text> [tools: Readx2]`.
- **outstanding**: latest wins. Sentences with to-do wording from the last 3 groups.
- **errors**: useful R4 errors, removed once the same call later succeeds.
- **files**: paths from tool inputs and user text. The 50 most recent are kept.
- **Messages "new to the state"** are those with seq greater than the seq the last state covered. This is not the same as "archived this run", because a skipped run archives messages without updating the state.

The manifest text is deterministic: no timestamps, no randomness. Layout: marker line → intro → fixed retrieval instructions (never shortened) → optional "Compaction focus: <instructions>" → `## Objective`, `## Requirements and constraints`, `## Outstanding`, `## Decisions`, `## Errors and blockers`, `## Completed`, `## Files`, `## Archive index` → "Archived so far: N messages in R runs". When it's too long, sections are shortened lowest priority first (Archive index, then Files, Completed, Errors, Decisions, Outstanding, Requirements, Objective), oldest items first, leaving `- (N omitted; search the archive)`. Default cap 6000 chars.

The ack message is: `[ctx-manager ack] Understood. Earlier context is archived on disk and summarized above. I will call mcp__context-manager__search_archive or mcp__context-manager__get_archived when I need details that are not in this context.`

**Lesson from the proof of concept:** the manifest must name the tools and the archive ids. Before the manifest was in context, Claude guessed an id from the tool description.

### 6.6 Validator rules
`empty`, `too-short` (at least 2 messages), `first-role` (must be user), `alternation` (two same-role messages in a row are allowed only if both have handles and were already next to each other in the input), `original-unknown` (every message with a handle must exactly equal the input message with that handle), `tool-pair` (tool_use ids and the next message's tool_result ids must match as sets, in both directions), `derived-shape`, `pending-prompt` (the replacement must end with the input's pending prompt), `no-reduction`.

### 6.7 Search
- Tokenizer: lowercase. Path-like tokens are kept whole and also split into parts of 2+ chars. Common stopwords are dropped.
- Scoring is BM25-like: `sum (1+ln tf) * idf`, with a 1.5× boost when a query of 2+ words appears as an exact phrase. Ties go to the newest message.
- Excerpts show ±300 chars around the best-matching word. Messages that only carry tool results are excluded (their content duplicates the assistant's `resultText`). Defaults: limit 5 (max 20), 4000 chars (max 40000).
- `get_archived` takes ids (max 20) **or** a seq range (max 50), max_chars 12000 by default, and an `offset` for paging through one long message.

---

## 7. On-disk data model

```
<archiveDir>/
  .gitignore                         "*", written automatically
  sessions/<sid>/
    session.json                     small, rewritten whole; THE commit point
    session.json.corrupt-<ms>        copy of a corrupt file, made during recovery
    runs/r<n>/
      messages-1.json ... messages-<k>.json   arrays of ArchivedMessage or PartRecord, each 3 MiB or less
      chunks.json                    {runId, count, hashes[]}: SHA-256 per chunk
      plan.json                      RetentionPlan
      state.json                     TaskState, capped at 3 MiB
      run.json                       CompactionRun: status, sizes, timings, fallbackReason
```

`session.json` holds: `schema, sessionId, createdAt, updatedAt, pluginVersion, claudeCodeVersion, cwd, nextSeq, nextRunNo, runs[], stateRunId, lastRun{runId, keptIds, keptHashes}`.

**Commit protocol.** `$.fs` has no delete, append or move, so files are only created or rewritten whole, and a run counts only if `session.json` says so:
1. Plan the chunks.
2. Write each chunk, read it back, and compare it to what was written.
3. Run `verifyChunks`: rehash every record and check ids and seqs against the plan.
4. Write `chunks.json` and read it back.
5. **Commit point:** write `session.json` with the new `nextSeq`, `nextRunNo` and the run entry, then read it back.
6. Optimize and validate.
7. Write `plan.json`, `state.json` and `run.json`, each read back.
8. Write `lastRun` into `session.json` and read it back.
9. Return the replacement.

**What `lastRun` holds after each outcome:**
- replaced: the kept messages
- skipped or dry-run: every input message
- native: `null`, since the preserved messages get archived again as duplicates, which is accepted

**Recovery at `session.start`:**
- Run dirs with `n >= nextRunNo` are uncommitted and ignored.
- A corrupt `session.json` is copied aside, then rebuilt from the run directories. Only chunks listed in `chunks.json` with matching hashes count. `nextSeq` is set past the highest seq **in any chunk file on disk**, so ids are never reused.
- Records are loaded lazily on the first tool call and cached until `nextRunNo:updatedAt` changes.

**Invariants (checked by `ctxm verify`):**
- I1: seqs are unique with no gaps.
- I2: every hash matches its content.
- I3: the `runs[]` entries match the chunk files.
- I4: no derived message is ever archived.
- I5: every `lastRun` id exists and its hash matches.
- I6: uncommitted runs are never referenced.
- I7: records are never modified.

One Claude Code process per session is assumed. Two writers on one session are not supported.

---

## 8. Config

Merge order: built-in defaults → `plugin/config.json` → `userConfig`, with later values winning. `fallback` and `debug` merge one level deep. Invalid values fall back to the default with a warning.

| Key | Default | Range / values |
|---|---|---|
| `enabled` | true | |
| `mode` | manage | manage / dry-run / passthrough |
| `archiveDir` | `.ctx-manager` | relative to cwd, or absolute |
| `keepRecentGroups` | 2 | 1-20 |
| `maxKeptChars` | 40000 | 2000-2000000 |
| `oversizeChars` | 8000 | 1000-1000000 |
| `maxManifestChars` | 6000 | 1500-50000 |
| `fallback.{manual,auto,plugin}` | skip / native / skip | skip or native (a bare string applies to all three) |
| `autoAllowTools` | true | |
| `logLevel` | info | off / error / info / debug |
| `debug.simulateFailure` | none | none / archive / optimize / validate (for tests) |

**Logging rule:** logs contain ids, counts, codes, durations and archive paths only. They never contain message text, tool inputs or results, or credentials. Error message text is logged only at debug level.

---

## 9. Safety hardening already applied (keep in the rebuild)
- `chunks.json` per run. The rebuild ignores stale chunks and never reuses a seq or run number.
- Our own messages are detected by an **exact** match on the manifest's first line and the ack text, not by prefix.
- `state.json` is capped at 3 MiB (oldest items are dropped section by section). `lastRun` is set to null if `session.json` would exceed 3 MiB.
- `next()` is called at most once.
- `.gitignore` with `*` is written into the archive dir automatically.
- Error logs contain only the code and path.
- Every hook body is wrapped in try/catch. A throw means built-in compaction runs, which is exactly what the mod is trying to control.

---

## 10. Test strategy and harness

**Unit and integration tests** (`node --test`, no dependencies) cover the core modules, the adapter driven through `register()` with a fake `$` (which throws if used after its hook has finished), the CLI and the offline harness. Core inputs are deep-frozen to prove nothing is mutated. Golden files cover the manifest.

**Real-run harness** (Node 22, `node:*` allowed):
- `proxy.mjs`: a logging reverse proxy on `127.0.0.1:8899`, pointed at with `ANTHROPIC_BASE_URL`. It logs one JSON line per `/v1/messages` request: message count, tool names, sizes and the full messages. **It never logs headers.** The logs contain full conversations, so they stay in gitignored `runs/` folders.
- `driver.mjs`: runs one scenario in one mode (`native` = plugin not loaded). It copies the plugin into the run folder with a config overlay, and supports env knobs, `--resume` and the allowed-tools list.
- `assert.mjs`: checks K1-K15 on a run folder:
  - K1-K3: number of compactions, outcome, and manifest shape
  - K4-K6: fact planted, **fact absent from later requests until retrieved**, fact recovered through a tool
  - K7-K8: tool pairs and alternation in **every** request
  - K9: turn results
  - K10: size ratio
  - K11: archive verifies
  - K12: plan rules fired and messages carried over
  - K13: conversation unchanged after a skip
  - K14: same session across `--resume` phases
- `bench.mjs` runs every scenario in every mode and writes `RESULTS.md`. `e2e.mjs` runs the full release gate.

**Scenarios:**
- S1: facts recall
- S2: tool-heavy
- S3: three compaction cycles
- S4: auto trigger
- S5: resume
- S6: fallback variants (archive; optimize-skip; optimize-native; validate-skip; validate-native; auto-archive)
- S7: dry-run

Facts are unique marker strings planted early in the conversation.

**How a compaction is classified:** a `compact_boundary` with `preserved_segment` is built-in compaction. One without it, where the next request starts with the manifest, is a replacement. A `skipped:` status containing `ctx-manager:` is a skip.

---

## 11. Benchmark results (one run per pair, haiku)

| Scenario | Mode | messages chars | CC tokens pre→post | Compaction ms | Facts recovered |
|---|---|---|---|---|---|
| S1 | native | 92,670 → 35,104 | 49,471 → 6,407 | 9,752 | answered from the summary (2/2) |
| S1 | manage | 86,326 → 52,069 | 50,059 → 12,189 | 439 | 2/2 via tool, 0 leaked |
| S2 | native | 93,614 → 36,919 | 46,689 → 6,858 | 12,569 | answered from the summary (1/1) |
| S2 | manage | 88,992 → 41,534 | 47,380 → 9,229 | 217 | 1/1 via tool (5 calls, 29k chars) |
| S3 ×3 | native | ~50-54k → ~35k | ~33k → ~6.4k | ~6,000 | |
| S3 ×3 | manage | 44-54k → ~40k | 33-36k → 2-9k | 53-89 | 1/1 |

**What the numbers say, honestly:**
- On these small conversations, **built-in compaction ends up smaller** (one summary of about 6k tokens). The manager keeps the manifest plus the recent turns.
- The manager is **20-100× faster** (53-439 ms vs 6-12 s), makes no extra model call, never leaks archived facts into the next request, and recovered every archived fact through its tools.
- With built-in compaction, the model answered the recall question directly from the summary. With the manager, it first answered "UNKNOWN", then searched and recovered the facts. **Retrieval works, but costs extra turns** (up to 5 tool calls and 29k chars in S2).
- Neither approach is claimed to be better overall.

---

## 12. Reusable assets in the old repo (`hacktoberfest/context-manager/`)

| Path | What it is | Reuse? |
|---|---|---|
| `vendor-types/claude-code.d.ts` | The installed mod type declarations (2.1.311). These can differ from the GitHub copy. In interactive sessions, `--plugin-dir` writes them to `.claude-plugin/types/`. | Yes. Refresh for your target version. |
| `specs/00-08` | Full implementation spec (about 2,300 lines) | Yes, as a reference |
| `plugin/hooks/core/*.js` | Pure core: normalize, canonical, archive, audit, optimizer, state, manifest, replacement, search, session, loader, config, errors | Yes, almost as is |
| `plugin/hooks/register.js` + `adapter/{flow,store,tools}.js` | Adapter | Yes |
| `cli/ctxm.mjs` | Inspection CLI (sessions, runs, show, search, verify) | Optional |
| `harness/` | Proxy, driver, assertions, benchmark, scenarios, `MANUAL-TUI-TEST.md`, `RESULTS.md` | Yes. The proxy approach is how you prove what the model actually received. |
| `poc/` | The original proof of concept (frozen) | Reference only |
| `test/` | 293 tests, golden files, helpers including the fake `$` | Yes |

---

## 13. Open questions and next steps carried over

1. **Interactive TUI** has never been tested. Run `harness/MANUAL-TUI-TEST.md` with two terminals: the proxy, then `claude --plugin-dir`, then type turns, `/compact`, and check the requests.
2. **Parallel tool calls** in one assistant message, and **text plus tool_use in the same turn**, have not been covered by real runs.
3. **Thinking blocks**: what happens when the messages next to them are dropped.
4. **Repeat the benchmarks.** Each pair ran once, so costs and token counts are noisy.
5. **Naturally triggered auto-compaction.** S4 and S6 forced it with environment overrides.
6. **Prompt-cache effects** of replacing the history.
7. **Other Claude Code versions.** Mods are recent; check the facts in section 3 again.
8. In interactive mode, does a `tool.check` allow remove the permission prompt? It is only verified in headless mode.
9. The effect of skipping downstream `session.compact` hooks, such as the built-in AGENTS.md hook.

## 14. Ideas the first build pointed at (not decided)

These come from the PRD's "revisit if" notes and from the results. Treat them as options, not commitments.
- **Close the size gap with built-in compaction.** Make the manifest richer, so the recall answer comes from the manifest instead of a tool call, or shrink the kept turns. Or combine both approaches: keep the archive and retrieval, but let built-in compaction summarize the dropped groups (`next({...e, messages: dropped})`). Note that `next()` needs more than 2 messages.
- **Reduce retrieval overhead.** In S2, recovery took 5 tool calls. Better excerpts or a "get the whole turn" option could cut that.
- **Semantic search, or an archive shared across sessions.** This is the trigger to revisit D1. `$.http.fetch` to a local service works (3-31 ms), but archive locally first so a dead service never loses data.
- **An optional LLM auditor** (the PRD listed it as "should have", behind a setting). `$.model.complete` exists but is undocumented in practice, and has to fit inside the 10 s budget. It should only propose a plan and never edit history directly.
- **Changing individual requests** instead of only acting at compaction time. This was out of scope for the MVP.

## 15. Rules for whoever implements the rebuild
1. Keep verified, documented and unverified behavior separate. Never invent APIs or guarantees.
2. Run `claude plugin validate` after every change. It catches the `$`-passing rule and invalid events.
3. Archive integrity and a correct replacement come before saving tokens.
4. If you are not sure something is safe to drop, keep it.
5. Never claim a replacement worked unless the next captured request body shows it.
6. No dependencies unless a real need comes up.
7. Never log request headers, credentials or message text in routine logs.
