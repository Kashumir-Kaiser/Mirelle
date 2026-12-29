# Verification plan

[Plan index](README.md) · [Processing rules](processing.md) · [Interaction](interaction.md) · [Installation](installation.md) · [Diagnostics](diagnostics.md) · [Benchmarks](benchmarks.md)

**Release rule.** A successful job must publish exactly what the user approved, once, under a new name. A failed or cancelled job must leave every original and existing destination intact. Test both claims independently of the success message. A plausible-looking PDF with a missing repeated page is a failure.

This chapter defines the intended coverage. The [implementation record](../verification.md) distinguishes application tests, tool probes and outstanding Windows release checks. A tool probe alone cannot establish application correctness.

## What the current tools can establish

From the repository root, with the configured tool directories active, run `bash scripts/cloud/env.sh python3 scripts/cloud/file_smoke.py`. Expect PDF order B/A/B/C and split 3+1, transparent PNG samples and note intact, and decoded JPEG samples and comment intact. Use `bash scripts/cloud/check.sh --quick` for tool availability only.

An additional Linux probe during planning used qpdf 12.4.4 and the existing Python helpers. To repeat it, create nine pages with `make_page`, widths 10 through 90 in steps of 10. Assemble them in ascending order with `--empty --pages`, then extract with `qpdf packet.pdf --pages . RANGE -- out.pdf`. Call `verify_pdf` with the expected original streams in order.

| Input | Observed with the local tool | Product test this informs |
| --- | --- | --- |
| `8-9,1,8` | Pages 8, 9, 1, 8 | Preserve typed order and explicitly confirm the repeat. |
| `1-3,3-5` | Pages 1, 2, 3, 3, 4, 5 | Detect overlaps across spans. |
| `4-4` | Page 4 once | Accept a singleton interval. |
| Replace the decimal offset after `startxref` in the first source with `0` | `--check` returned 3 | Stop for review even if qpdf can reconstruct a file. |
| A file containing only the bytes `not a PDF` | `--check` returned 2 | Report the failure and withhold output. |

These comparisons used qpdf both to transform and to inspect. Its [check and exit status rules](https://qpdf.readthedocs.io/en/stable/cli.html) motivate a second, independent reader for release tests.

## Fixture library and evidence

Create a versioned synthetic corpus under `tests/fixtures`. Store compact generators, expected values written independently of the planner, seed, generator and decoder versions, input SHA-256 digests and usage rights in a manifest. Build large files on demand with fixed metadata and timestamps. For variable binary encodings, pin the generated input artifact for comparisons. Keep all digests and filenames in the private test harness. Never use customer documents.

| Set | Construction | Independent check |
| --- | --- | --- |
| Packet | Cover C, report R1–R6, appendix A1–A2. Give every page a printed ID, asymmetric corner markers and a distinct bar width. Include embedded fonts, mixed media boxes, cropping and rotation in variants. | With pinned [PDFium bindings](https://pypdfium2.readthedocs.io/en/stable/), read labels, rotation and boxes. Render each expected source page and corresponding output with identical settings at 144 dpi on one host. Compare all pixels for assembly and structural compression. |
| Documents | Text-only, a scan with known resolution and fine detail, two same-name files in different directories, a valid encrypted file with an empty user password, signed and form fixtures, interactive actions, warnings, truncation and a zero-page file. | Record expected disposition before testing. Use signed test documents with synthetic identities. Include signatures on later revisions and ordinary text mentioning “signature” as a negative control. |
| Pixels | 8-bit RGB and RGBA PNG ramps, zero-alpha colored pixels, partial transparency, odd widths, interlacing and metadata. JPEG fiducial arrows, color patches, gradients and fine lines with EXIF orientation 1–8, ICC and synthetic GPS fields. Include unsupported formats and malformed metadata. | Use libpng with color conversion disabled and straight alpha, libjpeg-turbo for JPEG, and an independent metadata reader. Compare decoded samples, displayed orientation, dimensions and required metadata values. Verify ICC bytes separately. |
| Boundaries | Build small header and descriptor fixtures just below, at and above each cap. Use an isolated quota-limited volume for real space failures and a real near-limit corpus for release. | Count actual rows, unique bytes, selected pages, outputs and pixel dimensions separately. Prove early rejection with spies around allocation, worker spawn and publish. |
| File system | Disposable local NTFS directories with distinct owner accounts, existing destination sentinels, deep names, non-Latin scripts, emoji, case variants, read-only originals and controlled sharing locks. | Snapshot original bytes, identity, length, last-write time, permissions and relevant directory listings before every run. Check after success, denial, cancel, crash and restart. Exclude intentional edits made by the test itself. |

For lossy scans and JPEG, compare against the original and an approved reference at that quality on the same decoder. Use a fixed color transform, normalize orientation once and compare the same crop at 1:1. Require intact markers, readable fine text, correct colors and geometry, no new clipping, and the applicable [quality criteria](benchmarks.md). Compare reviewed staged bytes with final bytes. Never require equality with the uncompressed pixels for lossy output.

**Validate the tests.** Swap two equal-sized pages, remove one repeated page, change hidden RGB only, rotate a JPEG twice and replace a reviewed preview with a different valid encode. Each mutation must trip the intended assertion. Reject a baseline refresh unless a reviewer inspects the old result, new result and difference.

## Unit tests

Use pure Rust with a fake clock, deterministic IDs, fake filesystem, scripted worker, and an observer recording effects. Every invalid action must assert the absence of downstream effects as well as the error. Exercise each guard both ways.

| ID | Input or action | Required observation |
| --- | --- | --- |
| U01 | One PDF, two PDFs, one of each image type, image batch, mixed groups, unknown only, valid plus skipped | Route by inspected type and count. Acknowledge skipped items first. No implicit operation or discarded group. |
| U02 | Append, replace, dismiss a second drop, deliver a late inspection from the old draft, drop while busy | Only the current revision changes. Busy rejects new work. Dismiss preserves the prior selection. |
| U03 | Start A, R, C. Move C up twice and A down once. Attempt first-up and last-down. | Rows become C, R, A with output intervals 1, 2–7 and 8–9. Bounds controls disabled. Invalid indices never mutate the list. |
| U04 | Add X, Y, X where X and Y share a basename. Move and remove the second X. | Three occurrence IDs, two source snapshots, repeat confirmation while applicable. Removing one X leaves the other intact. |
| U05 | On nine pages parse `08 - 9, 1,8`, `4-4`, `1-3,3-5` | Normalize ASCII digits and spaces. Produce the three sequences above. Require confirmation only for repeated pages. |
| U06 | Empty, `0`, `3-1`, `10`, `1,,2`, `1,`, `-1`, `+2`, `1 2`, `z`, non-ASCII digits, overflowing integers, extra syntax | Inline error at the invalid token. No qpdf arguments generated. Correction clears only this error. |
| U07 | Split nine after 7 and 1, repeat a cut, try 0 or 9, no cuts, one-page input | Reject duplicate cuts inline. Ascending unique cuts give 1, 2–7, 8–9. Never create an empty part. No valid cut means no split. |
| U08 | Whole-file spans totaling 10,000 pages, noncontiguous ranges, intentional duplicates and one extra page | Exact ordered expansion. Whole files use one span each. Repeats count toward the page limit. Excess blocked before execution. |
| U09 | For each limit in [processing](processing.md), test limit minus one, limit, limit plus one, and overflow. Include expression length, spans, unique bytes and output count. | Accept valid boundaries, reject excess without truncating. Duplicates consume rows but share snapshot bytes. Check encoded command length separately. |
| U10 | Width, height, stride and frame-count arithmetic with zero, padded rows, the pixel cap and maximum integer operands | Match a wider integer model for every valid byte count. Refuse zero dimensions, overflow or a buffer one byte short before decode. |
| U11 | Independent 1,000-byte inputs with 999, 1,000 and 1,001-byte candidates. Separate all-skipped and corrupt batches. | Save only the first valid candidate. Compute savings from exact bytes before rounding. A zero-byte candidate blocks its whole group. No empty result folder. |
| U12 | Toggle structural and lossy PDF, set JPEG quality to 0, 1, 85, 100 and 101, change selection after preview, return obsolete preview | Map valid JPEG integers to WIC quality divided by 100. Reject invalid values. Require explicit lossy approval for current settings. Invalidate affected staged bytes and approval. A stale reply cannot re-enable Save. |
| U13 | Spaces, Unicode, a leading `@`, leading hyphens and option-like filenames, unvalidated page text | Worker receives only controlled aliases and validated parameters. No original path, response-file interpretation or shell invocation. |
| U14 | Reserved Windows names, trailing dot or space, separators, occupied basename and suffix, same path as original | Block invalid targets. Offer the next free suggestion and recheck it at publication. No implicit replacement. |
| U15 | Truncated, oversized, unknown-version, duplicate or out-of-order messages, wrong job or output ID, progress above total | Bounded decode. Ignore stale replies, stop invalid active protocols, never trust a worker-supplied path, never count progress as validation. |
| U16 | qpdf conversion or check returns 0, 2, 3, unexpected status, timeout or missing process. Separately test --is-encrypted. | Conversion and check require 0. Warning allows review, removal or retry only. For --is-encrypted, 0 blocks and 2 requires further inspection. |
| U17 | Cancel twice, retry, receive previous completion, close after success, collide at save, cancel around commit | At most one publish per confirmation. Accepted cancellation precludes that save. Completed rename remains a success. |
| U18 | Inject display bounds including negative origins, DPI changes, animation deadlines, lock, hide, resume and late timer | Placement stays in work area. Late frames skip ahead. Hidden or settled poses schedule no redraw loop. Match [interaction cases](interaction.md). |

## Generated tests and proofs

| ID | Generation or proof | Acceptance |
| --- | --- | --- |
| V01 | Proptest generates 1–100 rows, repeated sources, legal moves, cuts, removals and ordered selections. Bound accepted cases by production caps. | Compare spans with a simple list of individual `(source ID, page)` pairs after every edit. Concatenating split results restores the original sequence exactly. |
| V02 | Generate valid syntax from a test-only grammar, then insert invalid tokens and boundary values. Generate up to 64 UI and worker events across three job IDs. | Parse, normalize and reparse to the same selection. Compare each transition against a small independent state table. No publication without a matching approval and validation. |
| V03 | With Kani, move any one of 1–6 distinct occurrence IDs to every legal index, allowing equal source IDs. Separately model full-width pixel arithmetic against `u128`. | Preserve occurrences and relative order of untouched rows. No wrapped size reaches allocation. |
| V04 | Kani explores two job IDs and up to eight transitions including confirm, validate, cancel, publish, retry and late completion. | Check single publication, current ID and accepted-cancel exclusion. Include reachable success, cancellation and retry witnesses. |
| V05 | Fuzz the application's range parser, names, metadata descriptors and worker message decoder separately. Seed from unit and regression cases. | No panic, sanitizer finding, hang, out-of-bound allocation or disagreement with the reference for accepted input. Invalid bytes produce bounded errors. |
| V06 | Run Miri on portable adapters and pure tests. Prove the span append prefix and publication guard in Verus once those production interfaces stabilize. | Report checked functions and trusted boundaries. If a C shim is introduced, add sanitizer tests and a bounded stride/length proof before shipping it. |

Use 512 cases per property on each change with `PROPTEST_RNG_SEED=41` and 10,000 per property nightly with a recorded rotating seed. Save minimized failures as fixed regressions. Start V03–V04 with loop unwind 10 and raise it until **all** [unwinding assertions](https://model-checking.github.io/kani/tutorial-loop-unwinding.html) pass. Fail on unreachable required assertions, timeouts and skipped harnesses. Report actual bounds. These proofs assume OS and codec results supplied to the model.

For V05, replay the saved corpus on every change. Nightly run each target for 15 minutes with a five-second per-input timeout and a 512 MiB RSS ceiling. Set maximum input length to the relevant wire or field cap plus one, and include small inputs claiming excessive lengths. Record seed, command, compiler and corpus revision. Reproduce from the exact saved input, since a timed fuzz run can explore different paths with the same seed.

## Integration contracts

Use the real codecs on synthetic files. Exercise Win32 behavior on native Windows x64 in the packaged context. Where injection needs a harness, repeat the externally observable path against the signed package.

| ID | Boundary under test | Required result |
| --- | --- | --- |
| I01 | OLE format negotiation, COPY allowed, move-only, virtual-only, malformed medium, Unicode paths, drop then teardown | No hover file reads. Accept only supported copy offers. Release every acquired medium once. Revoke target before destruction and balance OLE initialization. |
| I02 | Broker snapshots, locked source, repeated file, same-size replacement with preserved timestamp, changing source | Read-only originals. Detect identity, size and time changes independently. Invalidate the plan and refresh before another confirmation. |
| I03 | All six packet permutations plus B/A/B/C and same-name repeats | Verify every label, box and render against the confirmed sequence. No document opens automatically. |
| I04 | All 256 subsets of eight possible boundaries on nine pages, plus the three extraction cases above | The empty set disables split. For the other 255 sets check each part and concatenation. Use all cases nightly and all single cuts on each change. |
| I05 | Structural, lossy and separately compressed PDFs on text and scan fixtures | Check count, labels, geometry, rendered fidelity, explicit opt-in, resulting bytes and size guard independently per row. No accidental scan downsampling. |
| I06 | PNG optimizer on all supported pixel fixtures and metadata variants including `bKGD`, `sBIT`, `caBX` and `iDOT` | Preserve every straight RGBA sample including hidden RGB and supported metadata. Block the row if metadata would be lost or invalidated. Verify CRCs and complete decode. |
| I07 | WIC JPEG at qualities 1, 85 and 100 for orientations 1–8, color profiles, retained GPS and odd widths. Sweep 1–100 on a small test image nightly. | Built-in codec, one re-encode per unchanged candidate, warning for retained information, correct preview and saved orientation, metadata and ICC intact, approved bytes published once. |
| I08 | Signed, incrementally updated, tagged for assembly, encrypted, interactive, malformed or warning PDFs, disguised types, APNG, palette and 16-bit PNG, CMYK and multi-image inputs | Explain unsupported rows, allow safe review of others, never flatten or silently repair. A failure in an approved group blocks the entire publication. |
| I09 | Packaged worker and descendants in the Job Object and restricted AppContainer | Verify actual token and job membership. Test fixture reads and staging writes succeed. Original modification, unrelated private file access and network access are denied. Use disposable test resources and the N04 lab control. |
| I10 | Two consecutive jobs with controlled delayed replies and two isolated staging roots | No stale result accepted, inherited source write handle or cross-job access. All children exit and worker rights are removed before publication. |
| I11 | Missing, extra, duplicate, wrong-type, wrong-count, empty, linked or reparse entries. Attempt an equal-length edit after preview. | Block edits or invalidate approval. Validate exact inventory after worker exit and before publication. Do not traverse a redirected directory during cleanup. |
| I12 | Single-file and directory publication under ordinary and inherited NTFS permissions | Publish on the destination volume with no replacement. A directory observer sees either no final folder or the complete approved set. No worker-only permissions inherited by saved copies. |
| I13 | Hidden job, session lock, Explorer restart, launch again, resume and Quit | One resident instance and tray route per intended session. Confirmed work follows [interaction rules](interaction.md). No abandoned child, double result or stolen focus. |
| I14 | Inject synthetic path, filename, metadata, codec stderr and content markers into every failure route | Markers appear only where the UI needs them. Check diagnostics, exported logs and persistent preferences for leaks per [diagnostics](diagnostics.md). |

## Fault and race matrix

Use deterministic pause points in a test-only broker and worker, with acknowledgement from the harness before release. Repeat each scheduling order 100 times nightly. Avoid using sleeps as the synchronization mechanism. Keep test hooks out of release packages.

| ID | Inject | Verify |
| --- | --- | --- |
| F01 | Exhaust quota during snapshot, output two of a split, or final metadata write | No published partial group, actionable space error, successful retry after reclaiming space. |
| F02 | Kill or stall the worker during inspection, encode, validation and after a child starts | Bounded timeout or exit handling. Entire job tree ends. Shell remains responsive and retains draft. |
| F03 | Fail job assignment, token setup, stage ACL creation or codec launch | Abort before unconfined processing. No fallback to parsing in the shell. |
| F04 | Replace source after inspection, remove destination or revoke write permission while reviewing | Refresh stale inputs or choose a permitted location. Confirmation never transfers silently. |
| F05 | Create the intended name after the final availability check, then race the first suffix too | Both sentinels unchanged. Ask again, then publish exactly once to an approved free name. |
| F06 | Pause before the broker enters final publication, accept Cancel, then release. Reverse the order with a successful rename first. | First order leaves no final output. Second reports the saved copy. A click still queued during rename cannot undo a completed save. |
| F07 | Deliver late progress, preview, complete and error from job 1 while job 2 is editing or saving | No UI regression, duplicate save, deletion of job 2 data or incorrect success. |
| F08 | Terminate the shell at each staging checkpoint, immediately before rename and immediately after rename | On restart remove only verified abandoned stages. Preserve a completed result, active stage, unrelated lookalike and linked targets. No auto-resume or duplicate publish. |
| F09 | Inject a missing row, invalid manifest or one corrupt candidate into an otherwise valid batch | Withhold all requested outputs. Retry or remove the failed row, review the changed set and obtain new approval. |
| F10 | Hit elapsed-time, process-memory and preview caps. Deny diagnostic writes during recovery. | Resource limits stop work cleanly. Logging failure cannot mask the original error or block the next job. |

After **every** fault, compare the filesystem against the harness snapshot, check worker termination and pending cleanup, and complete a small known-good merge without manually resetting state. For F08 use the restarted shell. Check the post-rename branch against the approved output, including the exact directory inventory.

## End-to-end release journeys

Use UI Automation against the actual windows and native dialogs in an interactive Windows session. Wait on observable state with a deadline. Verify saved files with the independent readers. Run each journey from a reset fixture directory. Cover mouse and keyboard routes separately, including real Explorer drops.

| ID | Journey | Final assertion |
| --- | --- | --- |
| E01 | Drop appendix, report, cover. Reorder, review, dismiss the destination picker, resume and save. Choose Open folder, then Done. | The draft survives dismissal. The result remains available after opening the folder. All nine pages are correct. |
| E02 | Choose two same-name PDFs and a repeat. Remove and re-add one, confirm repetition and resolve a collision. | Correct sources and occurrences in order. Prior destination unchanged. |
| E03 | Split after 1 and 7. Cancel mid-job and retry. | One complete directory with page counts 1, 6, 2 and exact labels. |
| E04 | Enter invalid extraction text, correct it to `8-9,1,8`, reject then accept repetition. | Inline recovery, no premature write and exactly four pages in that order. |
| E05 | Compress a text PDF and a scan separately. Choose destination, run privately, review results, try explicit lossy settings, save eligible copies. | No early publication. Exact savings and skip reasons. Revised settings require revised approval. |
| E06 | Optimize a transparent PNG and compress a rotated JPEG. Change quality twice and inspect the zoomed crop before saving. | Final approved bytes and metadata match. No stale crop, lost hidden color or second encode on Save. |
| E07 | Mix images, PDFs, unsupported items and a folder. Acknowledge skips, finish one group, choose Done, process the other. | Every item accounted for. The pending group survives. Only selected groups publish. |
| E08 | Append and replace while editing, decline a busy drop, hide the pet, restart Explorer and show the result via tray. | State survives, one job completes, one tray entry, no surprise focus or file opening. |
| E09 | Use the keyboard-only picker, encounter a denied file, recover, export and clear diagnostics, then quit and relaunch. | No disclosed file data, accessible recovery, no lingering worker or restored draft. |

## CI and release decisions

| Job | Cadence | Required evidence |
| --- | --- | --- |
| Portable Rust | Every change | Formatting, Clippy with warnings denied, locked dependencies, U01–U18, V01–V04, corpus replay and independent fixture checks. Run documentation tests separately from nextest. |
| Windows MSVC x64 | Every change | Native build and applicable I01–I14, F01–F10 with one run per order, E01 and E06. Use a disposable interactive test machine for shell cases. |
| Extended checks | Nightly and before a candidate | Full corpus, all fault schedules, V05–V06 as implemented, E01–E09, dependency and advisory checks with a current database, memory and handle tests. |
| Release candidate | Every candidate | Test the exact signed artifact on the [clean-install matrix](installation.md), all E journeys, [accessibility and motion](interaction.md), [privacy checks](diagnostics.md) and [performance gates](benchmarks.md). Archive results by build and OS. |

Activate a check with the first implementation of its feature. Until then mark the feature **unverified**. A Linux run, Wine smoke pass or missing Windows runner cannot satisfy a Windows requirement.

- **Coverage.** Target at least 95% executable line coverage per portable planner and policy crate with `cargo llvm-cov`. Require named positive and negative tests for every publication, cancellation, validation and privacy guard regardless of percentage. Report Windows adapter coverage separately. Exclude only reviewed generated code and test fixtures.
- **Reproduction.** Save case ID, revision, target, OS build, package digest, fixture version, input seed, exact tool versions, event order, expected and observed state, and a sanitized assertion diff. Retain synthetic examples only. A failing result must be independently reproducible from this record or tracked as intermittent.
- **Triage.** Set retries to zero in the merge gate. On failure, reproduce once on the same image and once on a clean image. Keep the first failure visible. Product defects require a regression test before closure. Isolate only a demonstrated harness defect with an owner, issue, replacement check and seven-day expiry.
- **Stop release** on changed originals, wrong pages or pixels outside policy, partial or unapproved saves, leaked data, isolation failure, orphan processes, inaccessible core actions, missing required evidence or any unresolved failed release check. Rebuild and rerun affected suites and the candidate journeys after a fix.
