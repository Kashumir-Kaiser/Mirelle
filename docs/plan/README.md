# Mirelle v1 · product and delivery plan

**Build one complete nine-page merge first.** A person should be able to install Mirelle offline, drop three PDFs in any order, put the cover first, save a new packet and find it again. Prove this works by keyboard, with a still character, on a clean Windows laptop. Prove that Cancel, a busy file, a crash and a name collision leave the originals and existing outputs untouched. Then add the other file operations and reaction clips.

This is the original design and acceptance baseline. See the [engineering preview](../../README.md), [implementation guide](../engineering.md), [verification record](../verification.md) and [product measurements](../benchmarks.md) for the current build. The [brief](brief.md), [character](../reference/mirelle.png) and [planning experiments](research/README.md) are retained for comparison.

## What to build

One quiet, local Windows companion for people preparing a packet, pulling out a few pages or shrinking files before sharing them. The character gives people a drop target and immediate feedback. The bubble carries every decision. A person using only the tray, keyboard and Narrator gets the same operations.

| Area | Recommended decision | Reason |
| --- | --- | --- |
| Delivery | Signed, self-contained per-user x64 MSIX for serviced Windows 11 editions from 24H2. Manual install and update. | Test a real standard-user offline installation from the first prototype. Keep login startup off. |
| Desktop | Rust and native Win32. One 192 DIP reading pose, lower-left, topmost by default. Separate focusable bubble and tray. | The resident shell can sleep between interactions. A static fallback preserves the entire workflow. |
| Motion | Six states, three short one-shot clips at 10 fps. Respect either Windows or the user's reduced-motion choice. | The target stays still while dragging. Animation never gates input or signals success by itself. |
| Files | Local regular NTFS inputs. One editable draft with PDF and image groups, one active job, new names only. | Review all omissions and repeats. Keep requests and cancellation understandable. |
| Engines | AppContainer workers under a Job Object. Pin qpdf and Oxipng. Select built-in WIC JPEG explicitly. Only the broker publishes. | Limit what a parser can touch and release its memory when work finishes. |
| Quality | Default structural PDF compression and Oxipng preset 0. Offer explicit PDF lossy 75 and JPEG 85 with comparison. | The [codec trials](research/README.md) found little benefit from higher Flate effort. Recompression can change pixels. Save smaller candidates only. |
| Privacy | No account, uploads, telemetry or document history. Session-only codes and optional reviewed diagnostics export. | Support local troubleshooting without storing a record of personal files. |
| Quality bar | Zero modified originals, unapproved saves, partial groups or wrong page sequences. Idle private working set ≤16 MiB median at 100%, CPU <0.1% of one logical CPU, drop response p95 <100 ms. | Treat correctness as mandatory and measure resource claims on physical Windows hardware. |

**Scope for the first release.** Ship the complete workflows below. Exclude password handling, signed or interactive document editing, redaction, OCR, image conversion, animated or multipage image processing, remote files, watched folders, background updates and automatic opening of documents. A user can always choose a supported local copy. Revisit additional formats only after a representative fixture set, fidelity rules and resource limits exist for each.

## Feature map

The last column gives the most useful starting checks for each feature. Run all applicable checks in the linked chapters before release. The plan contains **117 numbered checks** across nine groups, plus the six animation specifications A01–A06. A test ID can cover multiple fixtures, environments or repetitions.

| Feature | What the user can rely on | Primary checks |
| --- | --- | --- |
| 01 · Install and launch | Standard account, offline install, one pet and tray icon, no surprise autostart or focus change. | N01–N04, UX01, B01 |
| 02 · Desktop placement | Transparent corners, stable target, work-area anchoring, DPI and display recovery, readable contrast. | U18, UX02, UX13, UX15, B02–B03 |
| 03 · Tray and settings | Choose files, return to work, hide, show, change topmost and motion settings, inspect diagnostics and quit safely. | I13, UX12, UX17–UX18, E08–E09 |
| 04 · Drop and picker | Copy-only intake, fast feedback, path and count limits, review skipped items, no hover reads. | U01, U09, I01–I02, UX03, B04 |
| 05 · Manage a draft | Append or replace deliberately, preserve same-name and repeated files, keep mixed groups, block competing jobs. | U02–U04, E02, E07–E08, UX09 |
| 06 · Merge in order | Drag or use buttons. Show cumulative page intervals. Save one PDF in the confirmed order. | I03, E01, UX04, B05, B09–B10 |
| 07 · Split | Choose boundaries after pages. See every interval before saving one complete new directory. | U07, I04, E03, UX05, F01 |
| 08 · Extract | Type ordered ranges, correct inline errors, confirm repeats, see the redaction warning and receive one PDF. | U05–U08, E04, UX06, V01–V02 |
| 09 · Compress PDFs | Structural by default, explicit lossy alternative, per-file sizes, no larger copy, one approval per group. | U11, U16, I05, I08, E05, B11 |
| 10 · Optimize PNG | Preserve decoded samples, hidden RGB and supported metadata. Explain unsupported variants. | U10, I06, UX08, B12 |
| 11 · Compress JPEG | Deliberate quality choice, synchronized crop, correct orientation and profile, exact reviewed bytes saved. | U12, I07, E06, B13 |
| 12 · Image batches | Separate PNG and JPEG controls, one preview pair, per-row savings and one complete approved directory. | E06–E07, I11–I12, F09, B08 |
| 13 · Save and find results | New name only, collision review, truthful completion, Open folder and Done. No overwrite or auto-open. | U14, I12, UX10, F04–F06 |
| 14 · Cancel and recover | Preserve a draft on failure, ignore late replies, clean verified abandoned data, allow another job. | U15–U17, F01–F10, V04, B14 |
| 15 · Accessibility | All operations through keyboard and screen reader, readable errors, no lost focus, usable large text. | UX04–UX06, UX13–UX15, E09 |
| 16 · Character feedback | Read, look, turn, work, save and attention states. No unsolicited movement, sound or idle timer. | A01–A06, UX16–UX17, B06, B15 |
| 17 · Isolation and limits | Reject uncertain inputs, protect originals, bound resources and prevent parser access to publication. | I08–I12, N04, V03–V05, F03, F10 |
| 18 · Support and privacy | Actionable local messages, session detail opt-in, view, export and clear without file data. | I14, UX18, D01–D10 |
| 19 · Maintenance | Upgrade, repair, reset, uninstall, rollback rehearsal and reinstall preserve outputs. | N05–N15, B16 |
| 20 · Engineering health | Reproducible tool setup, independently checked fixtures, minimal dependencies and bounded growth. | N16, V01–V06, B07–B09, B16 |

## Implementation sequence

Follow the dependencies below. The role names identify responsibility and can be combined on a small team. Estimate calendar time after the packaged prototype establishes the cost of isolation and native integration.

| Stage | Work and owner | Evidence required to advance |
| --- | --- | --- |
| 0 · Establish feasibility | Platform and release engineering build a minimal MSVC shell, tray, single still, signed test package, isolated worker and real codecs. QA prepares labeled fixtures, clean Windows images and an empty-window baseline. | Demonstrate N01–N02, the isolation probe in N04 and B02–B04 with one real drop. Record first traces. Resolve packaging or confinement failures before expanding file support. |
| 1 · Deliver one safe workflow | Core engineering builds the planner, snapshot broker, isolated inspection, safe publication, cancellation and code-only errors. Desktop engineering delivers merge order, save and result controls with keyboard and UIA. | Run E01–E02, I01–I03, I09–I14, applicable fault cases and the merge portion of N03. Inspect the output independently. No sorted-away repeats, changed originals or incomplete saves. |
| 2 · Finish PDFs | Add split, extract, compression, warnings and comparison. Test malformed, protected and unsupported documents. | E03–E05, every valid cut subset, ordered extraction, page renders, signed-input refusals, B09–B11 and B14. Freeze the selection grammar and publication model. |
| 3 · Finish images and batches | Implement PNG, WIC JPEG, crop controls, metadata gates, mixed drafts and group publication. | E06–E07, I06–I08, B08, B12–B13 and full N03. Review the quality corpus and approve explicit defaults. |
| 4 · Finish interaction and support | Artist and desktop engineering deliver the tagged reactions, fallback poses, display recovery and diagnostics. Run exploratory sessions with first-time users. | UX01–UX18, E08–E09, D01–D10 and still-vs-motion traces. Resolve every blocked task. Freeze budgets and package identity for beta. |
| 5 · Qualify and ship | QA and release engineering test the exact signed candidate across the clean-install matrix, run the complete feature suites, soak and recovery rehearsal. | All required cases have evidence per applicable build and lane. Review failed and inconclusive runs. Publish the signed package only after the release rule below is met. |

**Work that can start together.** While the packaging prototype is in progress, implement the portable planner against a simple per-page reference, generate synthetic fixtures, and test the reading silhouette at actual display sizes. Defer the complete art set until the idle, focus and drop measurements pass. Start accessibility, privacy and negative tests with the first control or file path that needs them.

## How to use the plan

- [Interaction and motion](interaction.md) specifies screens, states, wording, keyboard behavior, art direction, timings, interruptions and an exploratory five-person study.
- [File handling](processing.md) defines the state machine, parser policies, trust boundaries, caps, naming and publication rules. These limits govern every test.
- [Verification](verification.md) defines 18 unit, 6 generated or formal, 14 integration, 10 fault and 9 end-to-end cases, with independent oracles and CI cadence.
- [Benchmarks](benchmarks.md) defines 16 workloads, exact measurement boundaries, proposed thresholds and how to compare optimizations.
- [Installation](installation.md) covers 15 Windows lifecycle cases and one independent fresh developer environment test.
- [Diagnostics](diagnostics.md) defines collection, retention, support codes, export and 10 privacy checks.
- [Research and evidence](research/README.md) distinguishes observed Linux results from plans. It includes the reproducible comparison and raw samples.

## Release rule

**No evidence means unverified.** Record the exact package, host, OS, fixture revision, case, owner, observed result and evidence location for each applicable run. Start a clean record for every candidate and environment. A passing tool smoke test cannot satisfy a product case. Keep manual Narrator, power, artwork and actual Explorer drop checks alongside automation.

1. Block release on changed inputs, wrong output or ordering, partial or unapproved publication, publication after an accepted cancellation, leaked data, escaped permissions, critical accessibility failures, an unresolved required test failure or a missed frozen performance budget.
2. Verify licenses, notices, the dependency inventory and security review for the actual binaries. Include a quick-start guide, supported-format limits, error recovery steps, privacy statement, versioned checksums and signed installation instructions.
3. Start with a small opt-in pilot using synthetic or non-sensitive files. Review reported failures locally with consent. Re-run affected checks and the signed release matrix for every replacement candidate. On a serious escaped fault, withdraw the affected download and follow the higher-version recovery rehearsal in N11.
