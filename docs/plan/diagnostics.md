# Diagnostics, privacy and support

[Plan](README.md) · [Broker and worker](processing.md) · [Installation](installation.md) · [Measurement](benchmarks.md)

**Default to local, session-only error codes.** No account, analytics, background upload, persistent debug log, automatic crash report or remote switch. The shell should be able to tell a person what went wrong without leaving a record of the document they used. Use synthetic runs for performance and reliability trends.

## What a user sees

If a source changes, the bubble can say **report.pdf changed. Review the new page count.** Show **Review again** and a short code such as `SOURCE_CHANGED`. The name comes from the active draft in memory. It must never enter the event object. Use plain language first. Never paste a worker message, OS path or command into the bubble.

The tray’s **Diagnostics…** opens an accessible list of current-session codes with **Detailed diagnostics for this session**, **Export…**, **Clear** and **Close**. Explain the fields before turning on detail. Enabling it starts a new empty detail buffer. Turning it off discards detailed entries. Closing the panel keeps the current choice for this process only. Confirm Clear, erase both buffers and reset their counters. Quitting clears everything in memory. The user manages any exports they chose to save.

| Channel | Contents and retention | Failure behavior |
| --- | --- | --- |
| Default session | Last 32 error or actionable warning codes, in order. Consecutive equal codes coalesce with a saturating count. No operation name, clock, per-file entry or success history. | Fixed storage. Replace oldest on overflow. Do not wake the process to expire events. |
| Optional detail | Up to 256 events or 64 KiB, whichever comes first, in a separate in-memory ring. Only future events while enabled. | Keep a dropped counter, evict oldest, collapse repeated identical warnings. Never block the UI or wait for a consumer. |
| Explicit export | Preview an immutable snapshot, including the product build, schema, enabled mode, dropped count and the exact rows. UTF-8 JSON Lines, at most 96 KiB, suggested `Mirelle-diagnostics.jsonl`. | Native local chooser, no recent-list addition, no overwrite, private temporary file and broker rename. Cancel leaves no artifact. Report write failure inline, avoid recursive logging. No auto-open or automatic sending. |
| Lab traces | On-demand ETW provider for fixed phase markers and numeric counters on instrumented synthetic runs. External WPR can include system paths and process names. | Restricted QA storage. Keep raw traces and optional synthetic dumps 14 days, sanitized summaries with the release record. Stop and invalidate a trace with missing events. Never include these in user exports. |

### Typed event contract

Use a single vetted constructor. Map failures to enums at the adapter boundary **before** formatting. No arbitrary strings or free-form key/value bags. An unrecognized value becomes `INTERNAL` with no attached payload. Truncate by dropping events, never by cutting a serialized line. Keep UI text and localization in a different layer.

| Field in detailed mode | Allowed values |
| --- | --- |
| `v`, `seq`, `attempt` | Schema 1, monotonic session sequence and a session-local ordinal. Zero attempt for shell events. Never use a file-derived ID, account ID, persistent session ID or absolute time. |
| `event` | `shell.ready`, `intake.end`, `inspect.end`, `plan.confirm`, `worker.end`, `validate.end`, `compare.end`, `cancel.end`, `publish.end`, `cleanup.end`, `shell.fault` |
| `op` | `none`, `merge`, `split`, `extract`, `pdf_compress`, `image`. Keep exact settings out. |
| `result`, `code` | `ok`, `skip`, `cancelled`, `warn` or `error` plus a code from the catalog. Use `OK` only for a verified successful phase. |
| `elapsed` | Monotonic phase duration bucket `lt100ms`, `100ms-1s`, `1s-10s`, `10s-plus` or `na`. Lower bounds inclusive except for the first bucket. No human review time. |

An example of one detailed event follows.

```json
{"v":1,"seq":8,"attempt":2,"event":"publish.end","op":"merge","result":"warn","code":"NAME_TAKEN","elapsed":"lt100ms"}
```

Exclude names, paths, URLs, usernames, machine identifiers, hashes of user data, paths embedded in errors, command lines, raw qpdf output, imaging metadata, text, thumbnails, precise bytes, page selections, clipboard data and credentials. Do not format exceptions or panic payloads into release logs. Discard child stderr through a bounded drain. Avoid generating dumps in product code. [Windows Error Reporting](https://learn.microsoft.com/en-us/windows/win32/wer/collecting-user-mode-dumps), security tools and Explorer can have their own policies. Never disable OS protections or promise erasure of OS records.

## Failure catalog and response

| Code family | Who detects it | User recovery |
| --- | --- | --- |
| `UNSUPPORTED`, `PDF_PROTECTED`, `PDF_COMPLEX` | Intake or inspector | Show skipped rows and reasons. Choose a plain local export or remove the row. |
| `SOURCE_BUSY`, `SOURCE_CHANGED` | Broker | Close the writer or refresh, then review again. Never reuse an old approval. |
| `LIMIT`, `NO_SPACE`, `ACCESS` | Planner or broker | Show the applicable limit or folder issue in the bubble. Reduce the set, free space or choose another folder. |
| `PDF_WARNING`, `CODEC_FAILED`, `INVALID_OUTPUT` | Worker or validator | Withhold the group. Explain that verification failed. Retry with an intact source or remove it. |
| `ISOLATION`, `PROTOCOL`, `WORKER_EXIT`, `TIMEOUT` | Broker | Stop descendants and preserve edits. Retry safely. On persistent setup failure suggest Repair or reinstall. No fallback to parsing in the shell. |
| `NAME_TAKEN`, `DEST_CHANGED` | Final save | Ask for another name or location. Recheck approval. |
| `NO_SAVINGS`, `CANCELLED` | Comparison or broker | Ordinary outcomes shown in context, detail only. Never count as failed processing or saved copies. |
| `CLEANUP_PENDING`, `RESULT_UNKNOWN` | Recovery | Protect uncertain paths. Ask the user to inspect the chosen folder before retry. Never call a confirmed save failed because temporary cleanup failed. |
| `TRAY`, `ART`, `PREFS`, `INTERNAL` | Shell | Keep an accessible route to controls, fall back to a still or safe preferences, offer retry or quit. |

**Storage boundaries.** Persist only versioned user choices for topmost and reduced motion in package-local settings, with validated types and safe defaults on corruption. Keep the bounded recovery index in protected non-roaming cache. It is operational state needed to identify abandoned stages, excluded from diagnostics and cleared as soon as safe. Details are in [publication and recovery](processing.md). Never keep a list of completed jobs.

## Logging acceptance tests

| ID | Exercise | Required result |
| --- | --- | --- |
| D01 | Fresh launch, success, repeated errors, Cancel, 10 min idle, quit and relaunch | Default view has codes and counts only. No disk log, periodic flush, successful job history or surviving session state. |
| D02 | Enable detail halfway through a job, perform another, disable and re-enable | Only future allowed events appear. Ordinals correlate a retry without crossing launches. Old detailed events disappear on opt-out. |
| D03 | Inject path, Unicode, CR/LF, JSON, username, EXIF GPS, text, stderr and panic canaries | Scan memory-ring serialization, export, application-managed traces and preferences in UTF-8 and UTF-16. Zero canaries or extra fields. Exactly one JSON object per line. |
| D04 | Generate 10,000 repeats, burst distinct events and simulate a blocked consumer | Both buffers stay bounded, coalescing and dropped counts are accurate. No deadlock, additional thread at rest or lost job outcome. |
| D05 | Preview export, trigger another event, save, cancel, race a collision, deny writes and fill disk | Saved rows equal the frozen preview. No replacement, unapproved write, recursive failure or effect on file processing. |
| D06 | Clear and cancel Clear by keyboard and Narrator, then close, reopen, quit and relaunch | Confirmation protects against accidental loss. Clear resets rows and counters. Relaunch resets detail. Only an explicitly saved export persists. |
| D07 | Feed unknown field, event, enum, diagnostic schema and malformed or stale worker response | No untrusted string reaches display logs. Active protocol fails closed, stale messages cannot change results. |
| D08 | Compare connected and disconnected installation, activation, file jobs, diagnostics and crash | No Mirelle network requests, background uploader or product-created dump. Attribute Windows activity separately. |
| D09 | Crash before and after publish, corrupt preferences and recovery index, then restart | No document history restored. Valid settings migrate, invalid fields default, uncertain stages are protected and never included in export. |
| D10 | Run matching benchmark sets with diagnostics off and detailed mode on, then separately collect ETW | No idle wakeup change. Meet responsiveness gates in both modes. Confirm exact phase counts, no missing trace markers and no paths in provider payloads. |

## Operational use

- **Support** starts with the build and error code. Offer local steps first. Ask for a user-reviewed export only when needed, never the document. Reproduce with generated inputs. Use separate deployment diagnostics for installation failures.
- **QA** reconciles every synthetic confirmed job with one terminal outcome, independent file checks and cleanup. Track failures by phase, retry success, cancellations, skipped rows, abandoned stages and zero-worker checks per build. Record the denominator and platform. Do not extrapolate field crash rates from lab runs.
- **Release lead** halts distribution on any data leak, overwrite, unauthorized publication or isolation failure. Preserve restricted synthetic evidence, identify affected versions, fix and add a regression case. Ship a higher-version recovery build through the same qualification process. Keep incident summaries free of file data.

Use the [OWASP logging guidance](https://cheatsheetseries.owasp.org/cheatsheets/Logging_Cheat_Sheet.html) for data exclusion, untrusted events and failure tests. Microsoft documents [dynamic ETW sessions](https://learn.microsoft.com/en-us/windows/win32/etw/about-event-tracing) and [TraceLogging](https://learn.microsoft.com/en-us/windows/win32/tracelogging/trace-logging-portal). Keep measurement instrumentation separate from the user-facing buffers.
