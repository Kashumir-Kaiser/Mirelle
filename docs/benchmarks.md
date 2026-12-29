# Mirelle 0.1.0 measurements

These measurements predate 0.1.1. Wine startup and direct worker timings do not measure the Windows AppContainer import path.

[Preview](../README.md) · [All 117 checks](verification.md) · [Original thresholds](plan/benchmarks.md) · [Reproduce a run](engineering.md)

**Unsigned preview.** The portable check uses Wine 10 for the desktop and Windows worker. The timed file workloads use Linux. Windows 11 hardware, installation, process isolation and standby behavior still require native validation.

## Portable build with cropped JPEG strips

The broker verifies the full 32-row blocks and passes only the columns needed for the preview. For a rotated 4,000 × 3,000 photo and a 384-pixel square, this reduces the transfer to the worker by 90.4%. The initial fit, original and candidate integrity checks, worker isolation and 250 ms threshold are unchanged. The accompanying measurement archive contains the results for this revision.

The tested ZIP SHA-256 is `b2ab06d5dcecd1bba45edfccb3b46c58e98990b90443939d4b799e5a059c7c22`. An offline clean build using the saved dependency archives reproduced the ZIP byte for byte. Recalculate the supplied evidence with [portable_report.py](../scripts/qa/portable_report.py) and the separate clean-build command in the evidence README.

| Case | Final measurement |
| --- | --- |
| B01 startup | The p95 across 50 warm launches was 204.875 ms for the reader and 288.929 ms for the picker. Three fresh Wine environments reached the picker in 326, 352 and 323 ms. |
| B05 editing | All 30 limits passed. Across 1,500 actions the highest group p95 was 16.450 ms. The longest action took 26.373 ms. |
| B13 JPEG | Across three image sessions the slowest initial comparison p95 was 1,204.644 ms. The first actual-size p95 reached 9.964 ms. All 186 image outputs passed independent checks. |
| B13 jumps | The highest jump p95 was 77.927 ms in isolation, 101.983 ms during a Windows build on separate CPUs and 181.414 ms with all five CPUs available during a clean cross-build. The previously failing quality 90 group at (5, 3721) reached 47.111 ms in the last trial. Each trial passed all 57 limits including 558 jump, move and return sequences. |
| UX18 diagnostics | All 18 checks passed over three launches. The saved data matched the frozen preview exactly. |

The ZIP passed 52 desktop tests and 21 capture checks. Across desktop, images and the three movement trials 239 limits passed, zero missed and seven could not be measured under Wine. The seven cover accepted drops and Windows resource counters. The Windows worker passed 62 invocations, including independent regional pixel comparisons. JPEG timing used Linux. See [verification](verification.md) for the remaining native requirements.

## Previous build with full-width JPEG strips

The portable ZIP SHA-256 is `74668b017663b0a2ca04539cd632658b7f6d8433d2a5a503b37787d935fb5481`. In an additional trial during a clean build with five CPUs available, the group at (5, 3721) at quality 90 reached 285.217 ms p95. Its two longest jumps took 285.217 and 353.150 ms. That failure prompted the column change above.

| Case | Observations on this ZIP or its Linux image adapter |
| --- | --- |
| B01 startup | Across 50 warm launches, reader p95 was 209.661 ms and picker p95 was 274.426 ms. The first picker in three fresh Wine environments took 343, 483 and 328 ms. |
| B05 editing | All 30 limits passed across 1,500 actions. Highest group p95 was 9.527 ms. Slowest individual action was 22.737 ms. |
| B13 jumps | The slowest of 18 jump p95 values was 116.143 ms in isolation and 154.512 ms during a Windows build and diagnostic trial. Both runs passed all 57 limits. Each included 60 verified outputs and 558 jump, pan and return sequences including warm-ups. |
| B13 initial view | Across three 30-run image sessions, the highest initial JPEG p95 was 1231.341 ms and the highest first actual-size p95 was 11.557 ms. |
| UX18 export | Three launches and 18 checkpoints passed. The exported bytes matched the frozen preview exactly. |

The selected 12 MP pair now uses 72 MB of extra private disk storage for decoded rows. [Storage and verification rules](engineering.md) keep the display limit separate. The Windows worker passed 62 invocations under Wine. The indexed fit and three jumps including a partial final block matched independent WIC decodes byte for byte. The Linux measurements include a new worker for each jump and no worker for a 64-pixel move or return. Scheduling varies across runs. These results leave the native hardware and Windows resource checks open.

## Earlier portable build before indexing

The Windows ZIP SHA256 is `8691d8310c535fcd537b024be8c1fefe56db7370d5ee3b6c97fec5bdd6fb49a6`. The following results replace the corresponding earlier measurements for this build. The historical sections below document previous experiments.

| Check | Change and observed result |
| --- | --- |
| UX18 diagnostics | The broker keeps one exclusive handle from creation through rename. Both the first successful build and this earlier ZIP matched the frozen JSON Lines preview across 18 checkpoints and three launches each. See the [publication rules](engineering.md). |
| B01 startup | Removed unused common-control initialization, deferred font measurement to the first panel and stopped recreating fonts for a saved topmost preference. Fifty warm launches under Wine gave reader p95 of 244.105 ms and picker p95 of 317.445 ms. Confirm tray rectangles and reboot performance on Windows. |
| B05 editing | A list with identical visible rows can reuse its previous measured width while its widgets exist. Scrollbar relayout reuses that width too. Font metrics reset with the style. The 1,500 actions passed all 30 limits. Highest per-group p95 was 11.681 ms and the longest individual action was 20.563 ms. |
| B13 JPEG | Marker search uses memchr. A new 256-pixel 100% view now requests a 384-pixel square instead of a 512-pixel square. The retained tile and visible pair now occupy 1,703,936 bytes, down from 2,621,440. The initial fit and retained center are unchanged. |

The complete desktop trial ran 52 tests and checked 21 captures. Of 60 performance checks, 53 met the limit and seven lacked counters for accepted drops and native resources. The Windows worker ran in 55 separate processes including PDF rendering, invalid data rejection, image metadata and full validation with regional comparisons.

Each Linux image session verified 62 outputs, including two warm-ups. All times are 95th percentiles in milliseconds. Quality runs are independent of those three sessions.

| Session | JPEG initial fit | First 100% view | PNG job |
| --- | ---: | ---: | ---: |
| 1 | 1,065.85 | 11.29 | 644.60 |
| 2 | 991.96 | 11.77 | 445.37 |
| 3 | 1,028.39 | 10.56 | 439.04 |

| JPEG quality | Highest jump p95 | Highest pan p95 | Highest return p95 | Highest jump p95 during compilation |
| --- | ---: | ---: | ---: | ---: |
| 75 | 212.275 | 11.064 | 11.344 | 414.005 |
| 85 | 211.376 | 12.462 | 10.574 | 395.694 |
| 90 | 232.497 | 17.134 | 18.927 | 329.179 |

The first trial overlapped a Windows compilation and an export test. Ten of 18 uncached groups missed 250 ms. The isolated run met all 57 targets. Both trials verified all 60 outputs and all 558 overlap and return sequences. Each jump needed a real worker. Every shift and return used retained pixels. This build missed its target under contention. The comparison with earlier sessions cannot establish a causal speedup because host scheduling varied. A separate run with all five CPUs available during a clean build also missed three limits.

## Previous build measurements

### Workload results from run13

All six `run13` suites used one Linux worker, harness and input corpus. Timing includes only measured jobs. The totals below include independently checked warm-ups.

| Suite | Jobs | Files checked |
| --- | ---: | ---: |
| Small | 651 | 837 |
| Images | 186 | 186 |
| Large PDFs | 12 | 606 |
| Format corpus | 26 | 81 |
| Alternating jobs | 100 | 100 |
| Short endurance and recovery | 148 | 172 |
| **Total** | **1,123** | **1,982** |

The four-second schedule in `run13-endurance` ran 48 scheduled jobs followed by 100 alternating jobs and 30 seconds of recovery. In 258.15 seconds, all 49 settled readings showed five open descriptors. The largest start delay was 8.26 ms. This rehearsal fails the eight-hour duration requirement by design. Windows peak worker memory and post-run broker commit were unavailable. The separate `shell18-strict` rehearsal used the Windows executable extracted from the portable ZIP under Wine. All 48 picker cycles completed, and the observer recorded all 193 scheduled readings. A separate 12-second idle observation recorded 13 samples and zero CPU use at the counter resolution. The full eight-hour records below apply to earlier builds.

## How to read the evidence

The trials used a shared Debian 13 x86-64 host with an Intel Xeon Platinum 8573C, a four-CPU time quota and a 16 GiB memory limit. Workload scheduling, cache state and power management were uncontrolled. The test desktop used 64-bit Wine 10 on separate virtual X displays. The Linux processing harness ran real child processes with a Linux file adapter. The Windows GNU portable preview includes the Win32 file broker. Its identity and access checks are deliberately intact in the compatibility lane.

- Times use a monotonic clock. Values separated by slashes describe distinct sessions in chronological order. p95 is the nearest rank at `ceil(0.95 × n)`. For fewer than 20 observations the evidence lists the samples and the maximum. Timing summaries exclude explicit warm-ups. CPU time and wall time use different clocks.
- [Raw-log validation](../scripts/qa/summarize.py) checks counts, order, fixture outcomes and units before reporting. [Paired analysis](../scripts/qa/paired.py) uses 10,000 bootstrap resamples with seed 41. Comparisons retain matching iteration pairs. Summary files retain medians, p95, maxima and confidence intervals where applicable.
- Sizes here are bytes or binary MiB as labeled. RSS includes shared pages. Screen reads on a virtual display, private memory and energy on a physical Windows laptop, and Linux resident memory answer different questions. Do not use one to certify another.
- Earlier preview archive (RC7) SHA-256 `93a1a15a0b19a5258ee7197cad0f82a00e4a50d80f451c5b0b02c5f47ec2e00c`. Rust 1.101.0. Linux worker SHA-256 `0f4029358c7fcc548b005cce8758ffd29041b5429860793a54a82753e105a6b5`. Corpus index `ca35fd420eae632b33bb9dd2ecba569100fd005acca6f0b9e30767ecd4e3505d`. Synthetic inputs are regenerated from the [fixture instructions](../tests/fixtures/README.md).

## B01 and B16 · Is the reader ready?

**Prefix setup warning.** Wine 10 on this 64-bit Linux image reported status `c0000135` for `syswow64\rundll32.exe` while creating a fresh prefix. The [Wine installer](https://github.com/wine-mirror/wine/blob/wine-10.0/programs/wineboot/wineboot.c#L1685-L1710) attempts separate host and WOW64 installation steps. A control running only `wine cmd.exe /d /c ver` reproduced the message on the first run and returned zero. The next invocation in that prefix also returned zero, with no such message. The prefix contained the AMD64 helper in System32 and no helper in SysWOW64. This observation is recorded in `minimal11`. The 64-bit launch client and all three shipped executables are AMD64. Per-launch clocks start inside the already running client after prefix creation. The tests provide no 32-bit compatibility evidence.

The launch times below come from the completed earlier comparison (`profiles1`). The sizes are for the revised artwork. The new timing comparison was interrupted after one full session and part of a second. The first full session on the revised release had p95 of 459 ms to the reader and 808 ms to the picker. The miss is retained. No incomplete session is included in any table.

The [launch client](../crates/desktop/src/win/activation/profiles.rs) measured five executables in shuffled order, 50 restarts each after one warm-up, in three fresh prefixes. That gives 750 timed starts plus 15 warm-ups. The observer records the window and then the usable common picker. The bare control has no picker. A tray-event injection exercises routing in Wine. It cannot certify Explorer’s tray placement. Paths are warm launches even when a prefix is new.

| Executable | Window p95, ms | Picker p95, ms | Picker median, ms | Median modules |
| --- | --- | --- | --- | --- |
| Empty window | 417 / 405 / 368 | — | — | 15 |
| Still reader | 404 / 400 / 431 | 709 / 616 / 658 | 490 / 482 / 438 | 31 |
| Normal release | 474 / 447 / 423 | 699 / 659 / 691 | 513 / 462 / 458 | 36 |
| **ThinLTO, distributed** | **513 / 417 / 407** | **687 / 600 / 630** | **486 / 481 / 463** | **34** |
| ThinLTO, size optimization | 487 / 409 / 388 | 679 / 582 / 573 | 478 / 473 / 443 | 34 |

**Finding.** Every picker series missed the 500 ms p95 budget. Median time between the window and picker for the distributed build was 153 / 162 / 156 ms. Even the still reader missed. Separate loader, tray registration and shell-dialog costs with ETW on Windows. Keep the picker lazy and avoid adding a background worker at startup. First-install, offline and ten post-reboot launches still need separate clean images.

| Build | ZIP | Extracted | Reader | Worker |
| --- | ---: | ---: | ---: | ---: |
| Normal release, 16 codegen units | 5,180,289 | 15,925,238 | 2,644,480 | 2,132,992 |
| **ThinLTO, 1 codegen unit** | **4,431,741** | **13,899,254** | **1,612,288** | **1,139,200** |
| Size optimization, same ThinLTO | 4,254,245 | 13,524,982 | 1,473,536 | 903,680 |

ThinLTO reduced download size by 14.4% against normal release. The smaller variant saves a further 4.0%. Keep ThinLTO with regular optimization. The extra saving falls below the 5% adoption threshold and the paired launch evidence does not show a consistent improvement. The internal unsigned MSIX was 4,760,483 bytes and the 23-file layout was 13,909,668 bytes. Microsoft’s packaging tool packed and unpacked the layout. Each payload hash matched. These figures are under the size targets. Installed footprint and trusted deployment still require Windows.

The [PE report](../scripts/pack/footprint.py) records individual sections, SHA-256 and archive membership. [Comparison evidence](../scripts/qa/profiles.py) includes the bare and still controls, which stay out of the shipped ZIP. Profile and launch records are in `profiles1`.

### Virtual desktop startup

An eight-hour rehearsal (`ship13-shell`) failed during prefix setup, before the first interaction. The X11 window listing exited with status 1. Its original diagnostic was lost when the test driver raised an exception. A follow-up control repeatedly set the desktop color and listed the windows without starting Wine or Mirelle. On a private Xvfb display that reset between clients, 24 of the 100 listings and five of the 100 color changes failed. The listing command reported that it could not open the display. With `-noreset` all 200 commands succeeded. The experiment reproduced the same exit status and isolated a gap in the test environment.

The [driver](../scripts/qa/wine.py) now keeps the private display alive until the test ends and records the error text from each failed enumeration. The replacement run `ship13-confirm` used the exact same ZIP and restarted at the first picker action.

### Breaking down launch time

The December 28 rerun (`profiles11`) completed another 765 launches with the transfer fix. Each cell gives the three session p95 values in milliseconds. Window and picker timings start before process creation. The other columns measure individual stages on the same clock. Their percentiles cannot be added.

| Build | Process creation | Process created to window | Window | Action to picker | Picker |
| --- | --- | --- | --- | --- | --- |
| Empty window | 39 / 34 / 40 | 549 / 410 / 538 | 578 / 431 / 575 | — | — |
| Still reader | 42 / 38 / 29 | 603 / 632 / 658 | 634 / 662 / 675 | 410 / 346 / 346 | 980 / 976 / 980 |
| Normal release | 47 / 40 / 64 | 724 / 766 / 657 | 752 / 797 / 680 | 425 / 394 / 397 | 1,195 / 1,293 / 1,017 |
| **ThinLTO** | **34 / 39 / 36** | **693 / 657 / 672** | **718 / 689 / 707** | **471 / 342 / 348** | **1,109 / 939 / 1,011** |
| Size optimization | 44 / 40 / 35 | 692 / 594 / 654 | 731 / 615 / 682 | 490 / 359 / 307 | 1,097 / 933 / 1,017 |

The largest delay was between process creation and a responsive window. In two sessions the empty control alone exceeded 500 ms. At the median the still reader took 407 / 404 / 429 ms in this stage and the distributed build took 404 / 401 / 430 ms. Disabling animation did not resolve B01. For the distributed build, checking the tray rectangle took at most 0.3 ms at p95 across the three sessions. An injected tray event cannot establish shell placement. These observations include scheduling and the compatibility layer on a shared machine. Keep them separate from the earlier sessions and from Windows results.

### Startup of the preview ZIP

The `profiles16` trial used the earlier portable ZIP, SHA-256 `0049a31d0f2b39c931ba742b7f6ab9cbf1dfd0f8ac5c100231297eeebc3062c7`, alongside four comparison programs. There were 15 excluded warm-ups and 750 measured launches across three independent sessions. Cells below show p95 in milliseconds, rounded after calculation. The bare window has no file picker.

| Build | Process creation | Process created to window | Window | Action to picker | Picker |
| --- | --- | --- | --- | --- | --- |
| Empty window | 47 / 39 / 41 | 545 / 622 / 549 | 581 / 646 / 613 | — | — |
| Still reader | 41 / 38 / 38 | 680 / 709 / 577 | 710 / 741 / 653 | 486 / 456 / 503 | 1,101 / 1,114 / 984 |
| Normal release | 48 / 57 / 59 | 687 / 664 / 748 | 720 / 704 / 780 | 442 / 406 / 420 | 1,115 / 999 / 1,156 |
| **ThinLTO** | **42 / 45 / 45** | **868 / 740 / 758** | **902 / 773 / 793** | **434 / 435 / 383** | **1,190 / 1,021 / 1,055** |
| Size optimization | 44 / 38 / 46 | 763 / 741 / 736 | 793 / 764 / 760 | 482 / 479 / 415 | 1,193 / 1,177 / 1,083 |

**All six reader and picker checks missed 500 ms.** In these sessions, even the empty window missed 500 ms three times. The median time after process creation to the visible window was 381 / 384 / 372 ms in the empty control, 447 / 432 / 470 ms for the still reader and 500 / 491 / 464 ms in the ZIP. The compatibility layer and host account for substantial startup time. The reader adds work of its own. The size variant improved window p95 in these trials but took longer to reach the picker in all three. An independent launch test in `desktop-rc16` measured reader and picker p95 of 558.668 ms and 856.214 ms.

| Latest build | ZIP bytes | Extracted bytes | Reader bytes | Worker bytes |
| --- | ---: | ---: | ---: | ---: |
| Normal release | 5,184,879 | 15,934,454 | 2,653,696 | 2,132,992 |
| **ThinLTO** | **4,434,848** | **13,904,886** | **1,617,920** | **1,139,200** |
| Size optimization | 4,255,450 | 13,528,054 | 1,476,608 | 903,680 |

The regular ThinLTO package saves 14.5% of the download against normal release. Further size optimization saves another 4.0%. The unsigned test MSIX was 4,764,345 bytes and its 23-file layout was 13,915,300 bytes.

The `profiles18` comparison covered 750 launches and 15 warm-ups across three sessions, including controls and two build variants. The packaged reader reached p95 in 168.268, 178.447 and 158.095 ms. Picker p95 was 239.492, 254.071 and 247.656 ms. All six values met 500 ms on the isolated Wine desktop. The earlier multi-processor misses still require a native comparison.

A separate isolated full desktop run, `desktop-rc18`, launched the current portable ZIP 50 measured times after warm-up. Reader p95 was 188.838 ms. Picker p95 was 292.317 ms, with a 312.588 ms maximum. Quit p95 was 14.537 ms. The launcher alternated second-instance requests and simulated tray events. The Wine desktop cannot provide the required native tray rectangle or reboot measurements.

### Where the picker time goes

A minimal C program created a top-level window and used the same system file picker, file types and local-file options. It omitted Mirelle's renderer, preferences, tray registration and worker. The same external client launched each executable in a fresh Wine session. Each session excluded one warm-up and measured 50 restarts. Both processes shared one logical CPU. The sequence was control, reader, reader, control, control, reader.

| Executable in `picker13-single` | Window p95, ms | Picker p95, ms |
| --- | ---: | ---: |
| Minimal window and picker | 350 / 392 / 466 | 498 / 640 / 680 |
| Reader from the RC13 ZIP | 405 / 430 / 597 | 548 / 606 / 780 |

The reader missed 500 ms in all three sessions. The control missed twice. A separate instrumented build recorded performance counters inside the app and in the client. The reconstructed time to the picker agreed with the external measurement within 2 microseconds at p95.

| Stage in `stage13-probe-cpu3` | Median, ms | p95, ms |
| --- | ---: | ---: |
| Before Rust entry, including process creation | 271.834 | 366.061 |
| Entry to reader ready | 46.262 | 115.325 |
| System dialog preparation | 24.354 | 36.621 |
| Show call to observed dialog | 114.144 | 178.033 |
| Whole launch to observed dialog | 470.530 | 705.358 |

Of the 50 launches, 16 took more than 500 ms. In four launches the time before entry plus the time from the Show call to the visible dialog already exceeded the whole budget. This sum uses the two intervals from each individual launch. Its p95 was 572.740 ms. The first drawing took 5.087 ms at the median and 12.486 ms at p95. Deferring that drawing could not recover the four misses. B01 stays open for a native Windows trace including tray and picker readiness.

The same launch order was repeated with four eligible logical processors in place of one. The first six sessions used the same programs as `picker13-single`. A separate six-session series used the latest ZIP with the same control and launch client. Every cell is a warm p95 over 50 measurements per session. The two series ran at different times on a shared host.

| Series | Program | Window p95, ms | Picker p95, ms |
| --- | --- | ---: | ---: |
| `picker13-four` | Minimal picker | 525 / 496 / 635 | 906 / 840 / 989 |
| `picker13-four` | Reader from the RC13 ZIP | 632 / 664 / 637 | 1,082 / 1,007 / 972 |
| `picker16-four` | Minimal picker | 610 / 715 / 695 | 1,061 / 1,276 / 1,170 |
| `picker16-four` | Current portable reader | 960 / 900 / 881 | 1,445 / 1,448 / 1,247 |

Both programs missed the picker target in all 12 sessions. The separate `stage13-probe1` repeat used the instrumented reader from the earlier breakdown, also with four eligible processors. Of 50 measured launches, 46 took over 500 ms to reach the picker. In 42 of those, the pre-entry interval and the wait for the system dialog to become visible together exceeded 500 ms before counting any other stage. Ten exceeded 500 ms before Rust entry alone. The p95 of the two intervals summed within each launch was 934.513 ms. First-image p95 was 14.002 ms. The maximum clock reconstruction error was 11 microseconds.

| Stage in `stage13-probe1` | Median, ms | p95, ms |
| --- | ---: | ---: |
| Before Rust entry, including process creation | 395.286 | 587.250 |
| Entry to reader ready | 86.386 | 141.138 |
| System dialog preparation | 30.683 | 50.956 |
| Show call to observed dialog | 225.819 | 383.798 |
| Whole launch to observed dialog | 743.207 | 1,086.359 |

### Repeating the picker comparison on one CPU

In `picker16-single` the two programs ran in the same six-session order with one eligible logical processor. Each session measured 50 launches after warm-up.

| Program | Window p95, ms | Picker p95, ms | Picker launches at or above 500 ms |
| --- | ---: | ---: | ---: |
| Minimal picker | 334.785 / 249.521 / 308.504 | 514.950 / 372.024 / 474.907 | 5 of 150 |
| Current portable reader | 303.537 / 264.683 / 286.427 | 442.876 / 373.669 / 394.649 | 2 of 150 |

The reader met the picker p95 target in these three sessions. All three four-processor sessions missed it. The measurements are sensitive to how Wine schedules the desktop. Mirelle leaves processor selection to the OS. B01 remains open for native startup and tray tests.

### Reader artwork

The original raster table required 11,206,656 bytes. A [strip index](../crates/desktop/src/atlas.rs) now refers to 3,583 unique 32-pixel strips. Strips and indices together use 633,728 bytes. The reader can draw any frame independently. When hidden or reduced it does not have to replay intermediate frames. The table is built from the revised 19 drawings. The [art audit](../scripts/qa/art.py) compared 330,335,520 output pixels across 145 sizes and all poses byte for byte.

Three sessions compared the original full table to the strip table with 570 pairs per size per session. The numbers are the median change in rendering time, relative to the full table. Negative is faster. See `art-rc7-timing` for seeded order counts, raw durations and confidence intervals.

| Bitmap side | Session 1 | Session 2 | Session 3 |
| ---: | ---: | ---: | ---: |
| 192 | −32.0% | −32.3% | −33.6% |
| 240 | −30.4% | −30.4% | −29.6% |
| 288 | −30.2% | −30.4% | −6.5% |
| 336 | −29.6% | −29.8% | −1.5% |
| 384 | −9.9% | −7.7% | −4.4% |

For this run all 15 paired intervals excluded zero. The 288 and 336-pixel gains varied by session. An earlier run on the prior drawings saw small slowdowns at 336 pixels. Retain the strip index for its measured size reduction and verify the cost on the target machines before relying on any speedup.

### Reusing the previous drawing

The `art14` rerun measured two different changes. For full redraws, the strip dictionary still saves most of the original table space. Its timing advantage varied. Seven of 15 paired intervals favored the dictionary. Eight included zero. At 384 pixels all three favored it, with median time reductions of 7.8%, 10.9% and 8.2%.

The application also keeps the bitmap after a successful update. For each transition the [second benchmark](../crates/desktop/src/atlas_tests.rs) compares rendering the whole bitmap with changing only the affected rectangle. Both timings include finding that rectangle. The order varies within pairs. Each size has 18 transitions × 30 measured iterations per session, plus one warm-up iteration. The test compared all output bytes after every pair.

| Bitmap side | Median reduction, session 1 | Session 2 | Session 3 | Full to retained, session 1 median, µs |
| ---: | ---: | ---: | ---: | ---: |
| 192 | 92.9% | 93.1% | 93.4% | 289.1 to 21.2 |
| 240 | 93.6% | 93.6% | 94.3% | 448.2 to 30.3 |
| 288 | 94.1% | 94.1% | 95.4% | 658.7 to 40.7 |
| 336 | 94.4% | 94.3% | 94.7% | 925.9 to 53.2 |
| 384 | 69.4% | 69.5% | 69.7% | 25.5 to 8.1 |
| 480 | 94.7% | 94.6% | 95.0% | 1,825.9 to 98.9 |

All 9,720 measured pairs and 324 warm-up pairs were pixel-identical. All 18 paired 95% intervals favored the retained bitmap. The source is 384 pixels wide. At that size the renderer can copy pixels directly without interpolation. The table measures bitmap preparation on Linux. It excludes the window manager, transfer, timer and screen read. See [B06](#b06--were-complete-drawings-visible) for observed display timing.

The three `art16` sessions repeated these tests on the preview. All 9,720 measured changes and all 324 warm-ups matched the full drawing. The paired median cost of preparing the changed area fell by 68.52% to 70.09% at 384 pixels and 93.22% to 96.04% at the other five sizes. Every paired 95% interval excluded zero. When preparing a full image instead, nine of 15 intervals favored the strip index and six included zero. None of the three 336-pixel results demonstrated a saving for a full image.

The `atlas16-145` repeat used three independent sessions with the complete DPI range checked before timing. All 18 paired intervals favored the retained surface. Median time fell by 64.79% to 67.35% at 384 pixels and by 93.36% to 96.20% at the other five timed sizes. For the full-image comparison, seven of 15 intervals favored the strip index and eight included zero. These runs were on a shared, single-CPU allocation during other trials.

The exactness check includes all 19 × 19 old and new drawings at each integer DPI from 96 to 240, including transitions that skip steps. All 52,345 cases reproduced the full target image. Excluding identical images left 49,300 single-request transfers. The largest would send 117,632 of the 262,140 available bytes. This limit matters because splitting the update exposed an intermediate image on the copied display.

## B02 · Idle process comparison

The `rest7` comparison completed three ten-minute measurements per executable, each after a minute of warm-up. Each observed process had zero measured change in CPU time, read and write counts or file descriptor count. No child process was observed. The table gives the median resident set in MiB. This was a 100% scale test of an earlier package in Wine. Linux resident set and file descriptors cannot establish the native private working set, commit or GUI handle budgets.

| Executable | Session 1 | Session 2 | Session 3 |
| --- | ---: | ---: | ---: |
| Empty window | 12.45 | 12.68 | 12.68 |
| Still reader | 19.34 | 19.33 | 19.27 |
| Full reader | 21.37 | 21.39 | 21.38 |

The `rest16` comparison repeated the nine sessions with the earlier portable executable and controls. The full reader used 21.137, 21.379 and 21.398 MiB of resident memory at the median. All 5,409 samples across the three programs showed constant process CPU, read and write counts and descriptor counts within each trial. No sample contained a child process.

Each test took 601 readings at one-second intervals after warm-up. The first snapshot took up to 10.8 ms. The last deadline was relative to the start of the test, so eight of the nine recorded spans fell just short of 600 seconds. The shortest was 599.98977 seconds. The [sampler](../scripts/qa/counters.py) now anchors the schedule to completion of its first snapshot. It retains the original timestamps and rejects a span below the requested duration at the recorded precision. A [simulated clock](../scripts/qa/test_evidence.py) repeats the observed slow start and checks that later delays never accumulate.

The full rerun `rest16-span` recorded 5,409 samples over 5,400.15254 seconds. All nine spans reached 600 seconds. The longest gap between samples was 1.340 seconds. No trial showed a CPU increase, read, write, descriptor change or child process. The three median resident sizes were 12.785, 12.828 and 12.418 MiB for the empty window, 19.324, 19.059 and 19.312 MiB for the still reader and 21.449, 21.145 and 21.180 MiB for the full reader. These resident measurements include shared memory. A native private working set measurement remains open.

## B03 · Does a held pose keep working?

The first [settled-window test](../crates/desktop/src/win/pet.rs) spent 132 minutes on the 12 combinations of 100% and 200% drawing scale, visible, hidden and simulated lock, with and without session details. Each warmed for 60 s then ran for 600 s. All 12 measured intervals had zero submitted frames, paper operations, app tasks, timer ticks and geometry changes. Process CPU, including the test observer, was at most 0.005% of one logical processor. This was an earlier Wine test binary. Actual Windows session locking, handle counts, wakeups, I/O and private commit still need native observation.

In a second complete run, `steady-restart`, the 12 measured intervals totaled 7,200.196 seconds. There were zero frames, paper updates, tasks, animation ticks or geometry changes in the counters. Total process CPU across the intervals was 160 ms, at most 30 ms in one interval. The last two modes used simulated session messages. These results cover the earlier portable build.

The later `steady13` and `steady14` trials measured 7,200.279 and 7,200.306 seconds. Process CPU totaled 180 and 210 ms. All five activity counters remained at zero in every interval in each run.

### A launcher failure after the last interval

The first `steady16` trial **failed at exit**. Its 12 rows covered 7,200.662 seconds and recorded no app activity. The old Win32 harness printed 50 passes, including nine unconfigured measurements that returned early. The parent shell then reported `line 70: DISPLAY: unbound variable` and exited 1. Those rows cannot qualify this test.

We had edited the Wine launcher while the 132-minute trial was running. The previous file ended at byte offset 2,615. At that offset the revised file contained part of the X11 capture command. Replacing the script during a simulated client call reproduced the same line number and error without starting the application.

The [launcher](../scripts/cloud/wine.sh) now reads the whole trial before the client starts and exits from that function. In a disposable experiment, two replacements during the call both preserved successful exits. A planted Wine fault returned 1 and a failed client retained exit 17. The [desktop driver](../scripts/qa/desktop.py) records the start and the returned status. Reading the data again rejects an unfinished launcher or a recorded fault even if the last timing row exists.

The complete `steady16-repeat` rerun used the same portable ZIP and a frozen copy of the corrected launcher. The launcher returned success. Of the 54 functions marked as passing by the old harness, nine optional measurements returned early because their outputs were unset. Only 45 ran, including the held-pose measurement. The [new selector](../scripts/qa/selection.py) filters unrequested measurements before launch. The 12 intervals covered 7,200.225 seconds. The observer recorded 160 ms of process CPU in total and at most 30 ms in one interval. All 60 checks passed. The numeric audit now checks display changes in each interval as well as frames, paper operations, tasks and animation ticks. One injected display change in the final interval made the audit fail.

A second run, `steady16-current`, used the same test executable as the queue measurements. All 60 activity checks passed in 7,200.350 seconds. CPU time totaled 290 ms with a maximum of 40 ms in one interval. The driver recorded a clean exit and checked 20 GUI captures. This run used the earlier measurement selection.

The filtered rerun, `steady16-filtered`, ran 46 tests including the requested measurement and excluded ten other measurements. Every one of 60 checks passed in the 12 measured holds totaling 7,200.273 seconds. The observer recorded 210 ms CPU, at most 40 ms per interval, with no activity in any of the five counters. The launcher returned zero and the audit checked all 20 captures. We checked its SHA-256 against the unchanged trial source after the run. The driver now records that hash before starting Wine and rejects a launcher change on return.

## B05 · Editing and reordering

The original single-line field exceeded the 50 ms limit for long lists. The current [native editor](../crates/desktop/src/win/paper/ranges.rs) uses three visible lines, breaks at separators and wraps long values with [soft continuations](../crates/desktop/src/range_field.rs). The core parser still receives the ordered original expression. A pasted expression remains a single undo action. The test also covers error selection and correction. The clipboard runs use a disposable X server with synthetic values.

Each session includes 100 events per action after warm-up. Comma and Backspace were exercised at 1, 10, 100, 500 and 1,000 spans. Rows below use 1,000 spans where applicable. The last row includes every size. Times cover updating the control and UI dispatch. See `edit3` and `quiet6-1` through `quiet6-3`.

| Action | First run, p95 ms | Quiet 1 | Quiet 2 | Quiet 3 |
| --- | ---: | ---: | ---: | ---: |
| Move within 100 rows | 8.06 | 6.48 | 5.41 | 5.23 |
| Replace with a valid expression | 25.53 | 18.98 | 24.65 | 20.37 |
| Replace with a malformed expression | 26.70 | 19.23 | 22.25 | 20.07 |
| Paste from clipboard | 27.20 | 16.88 | 19.40 | 19.53 |
| Undo paste | 19.43 | 7.30 | 8.05 | 9.14 |
| Add comma | 17.58 | 7.61 | 7.45 | 7.98 |
| Backspace | 17.76 | 8.15 | 7.15 | 8.48 |
| **Maximum over 1,500 events** | **124.31** | **70.36** | **45.21** | **28.70** |

The first trial missed the separate 100 ms stall limit during Backspace at 500 spans. The 124.306 ms was split into 34.973 ms in the control and 89.333 ms of dispatch. Three repeats kept every edit under 100 ms. Inspect input latency, focus, row identity, filesystem activity and process creation on native Windows before clearing B05.

### How much does the moving action cost?

A separate walkthrough on the revised artwork recorded five keystrokes above 100 ms. They included one Backspace on a single span. Three repetitions with per-thread CPU timing found two, zero and six stalls. The last repetition missed p95 for whole-field replacement as well. The phase measurements showed that five of its six slowest keyboard updates spent at least 78 ms changing controls or in repaint. The [gated test](../crates/desktop/src/win/app/tests/stress.rs) records native editing, time to layout, layout, widget changes, synchronous repaint and remaining message handling separately. It rejects a missing stage. GetThreadTimes values in Wine changed in roughly 10 ms steps, so a zero on a single quick edit is below that counter's resolution.

A regression test found a four-pixel shift at 100% when a comma changed the caption from “Extract 1 page” to “Extract pages”. The [layout](../crates/desktop/src/win/paper/layout.rs) now measures a sizing example at the page limit as well as the real caption, including wrapping. The editor, Back, Cancel and Extract remained in place at 100%, 125%, 150%, 175%, 200% and back to 100%. The actual Windows text and enabled state still change.

Each row below represents two fresh desktop sessions with the same 1,000 inputs. Each session covers 100 comma and 100 Backspace edits at each of five lengths. First and second order were balanced. The p95 column is the worst of ten individual p95 values. The median column combines only the 1,000 edits of the indicated session. The CPU time is the sum of the 1,000 per-key UI thread samples. All clocks, stalls and session CPU counters are retained in `keys8-paired`.

| Order | Highest p95 before / after, ms | Stalls before / after | Median before / after, ms | Thread CPU before / after, s |
| --- | ---: | ---: | ---: | ---: |
| Before then after | 45.15 / 22.10 | 2 / 4 | 8.01 / 15.83 | 4.65 / 4.45 |
| After then before | 73.54 / 15.80 | 7 / 0 | 29.03 / 1.57 | 5.96 / 1.42 |
| After then before | 89.04 / 29.73 | 4 / 3 | 30.04 / 13.64 | 6.57 / 3.97 |
| Before then after | 18.02 / 19.89 | 1 / 1 | 3.09 / 7.00 | 2.78 / 3.37 |

The unchanged positions improve pointer stability. Five of 40 timing groups missed 50 ms before the change and zero of 40 missed it afterwards. There were 14 stalls before and eight afterwards. The 100 ms maximum still failed. Median input latency increased in two of four comparisons. Selected virtual CPU steal time varied between 17% and 23%. Neither a general speedup nor a cause for every stall follows from this comparison.

### Does the action paint once its state is final?

The original action painted 20 times for seven edits. Six draws combined the new caption with the previous enabled state. A final screenshot missed all six. The [button paint test](../crates/desktop/src/win/app/tests/ranges.rs) checks each actual owner-draw paint, then compares final pixels with a forced repaint. The new button updates its accessible name and enabled state while deferring its own paint until both are current. The test recorded seven paints and zero wrong states on the revised code. The system-drawn high-contrast button keeps its native handling.

A separate set of four paired keyboard runs, `keys10-paired`, used the stable-width editor before and after the paint change. The worst p95 across ten groups in each before session was 22.79 / 18.32 / 3.37 / 25.92 ms. In the corresponding after sessions it was 11.85 / 2.71 / 32.21 / 11.49 ms. All groups met 50 ms. Five of 4,000 inputs stalled before the change, one of 4,000 afterwards. The remaining 112.842 ms stall was Backspace on a single span, with 104.834 ms spent updating controls. The thread CPU counter advanced 10 ms. The event still exceeds 100 ms. The timing data alone cannot establish a general speed gain.

### Editing on the latest preview

The full desktop trial and three separate editor trials exercised 6,000 inputs. All 60 groups met the 50 ms p95 limit. Four individual actions exceeded 100 ms. Each row below shows milliseconds. The key column is the highest p95 over the ten comma and Backspace groups. Maximum includes all 1,500 measured actions in that trial.

| Run | Move p95 | Valid p95 | Invalid p95 | Paste p95 | Undo p95 | Key p95 | Maximum |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `desktop-rc16` | 13.598 | 20.744 | 23.979 | 18.100 | 12.363 | 18.408 | 89.154 |
| `quiet16-1` | 20.265 | 29.354 | 29.221 | 23.197 | 14.150 | 15.442 | 137.443 |
| `quiet16-2` | 17.187 | 21.582 | 22.340 | 31.014 | 20.067 | 13.304 | 46.796 |
| `quiet16-3` | 12.271 | 39.843 | 37.969 | 26.284 | 15.353 | 11.187 | 131.287 |

In the first separate run, replacing the whole expression with invalid text took 123.844 ms on trial 27. The native edit took 17.959 ms and the message loop took 105.885 ms. Paste 91 took 137.443 ms, split between 9.078 and 128.365 ms. In the third run, most time was spent in the native control. Invalid replacement 32 spent 112.511 of 131.287 ms there. Paste 97 spent 89.793 of 101.920 ms there. Correct final text, focus, validation state and a single undo step are independent checks.

### Tracing the longest inputs

Three repetitions under the new exit checks recorded each whole-field edit, keystroke, paste and undo from the first control call through the message pump. The same 100 moves and 1,400 other actions ran in each repetition. All 45 groups met the 50 ms p95 target. Three actions exceeded the separate 100 ms maximum.

| Run | Move p95 | Valid p95 | Invalid p95 | Paste p95 | Undo p95 | Key p95 | Maximum |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `detail16-2` | 11.681 | 10.652 | 10.852 | 35.282 | 16.379 | 26.125 | 133.482 |
| `detail16-3` | 19.351 | 35.276 | 34.283 | 34.277 | 19.209 | 21.472 | 50.847 |
| `detail16-4` | 4.973 | 10.966 | 12.225 | 16.423 | 10.962 | 15.966 | 107.548 |

In `detail16-2`, comma 81 at ten spans spent 110.416 of 133.482 ms in the native control. Comma 84 at 100 spans spent 91.474 of 110.286 ms updating widgets. The UI thread counters advanced by zero and 10 ms respectively. The counters have coarse resolution under Wine. They cannot distinguish every wait from scheduling delay. The selected virtual CPUs reported 14.75%, 15.64% and 15.62% steal time over the three entire trials. No cgroup throttling was recorded.

Move seven in `detail16-4` took 107.548 ms. This version of the harness recorded only the total for a row move. The current [control test](../crates/desktop/src/win/app/tests/stress.rs) measures the Enter key and its resulting dispatch, layout, widget updates, repaint and remaining messages separately for each of the 100 moves. A run with missing phases or contradictory totals fails.

### Timing moves and the first repaint

Three more repetitions measured every move as well as the other 1,400 actions per run. The app, server and test client used the same virtual CPU in each run. The 45 p95 results were all below 50 ms. All 300 row moves met the 100 ms maximum. One replacement exceeded it.

| Run | Move p95 | Valid p95 | Invalid p95 | Paste p95 | Undo p95 | Key p95 | Maximum |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `moves16-1` | 3.808 | 14.428 | 12.535 | 11.602 | 4.034 | 8.723 | 36.743 |
| `moves16-2` | 5.438 | 16.748 | 16.313 | 16.852 | 7.370 | 9.160 | 110.588 |
| `moves16-3` | 4.777 | 12.714 | 13.153 | 15.502 | 5.627 | 5.884 | 82.534 |

In `moves16-2`, valid replacement 97 took 110.588 ms. The control spent 36.101 ms replacing the text. The first update took 0.336 ms before layout, 2.054 ms for layout, 0.712 ms for widgets and 4.947 ms for the synchronous repaint. The remaining 66.438 ms ran after that first paint or between clock readings. The trace lacks a separate duration for each of those operations. UI thread CPU advanced 30 ms over the whole edit. The host recorded 17.39%, 24.55% and 17.16% steal time across the three sessions, with no cgroup throttling.

### Where time goes after the first repaint

The [test-only timers](../crates/desktop/src/win/trace.rs) now split the last interval into time checking for messages, dispatching them, finishing app events and timer overhead. Separate wall-clock stamps locate each interval in the host record. The monotonic timer used for the limit excludes those stamps, the CPU queries and CSV writes. Tests reject inconsistent totals, including paste timings mixed with undo timings. No keys, message contents or filenames enter the trace.

| Run | Move p95 | Valid p95 | Invalid p95 | Paste p95 | Undo p95 | Key p95 | Maximum |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `queue16-1` | 3.242 | 10.749 | 11.781 | 9.829 | 2.978 | 4.670 | 35.530 |
| `queue16-2` | 4.833 | 11.947 | 12.142 | 20.183 | 6.260 | 3.928 | 25.300 |
| `queue16-3` | 3.376 | 10.583 | 10.484 | 8.929 | 2.976 | 2.635 | 14.973 |

These three trials repeated the one-CPU experiment and met all 90 limits. The longest remainder in each session was 3.806, 3.001 and 1.471 ms. In the first, polling Windows accounted for 3.801 ms. In the second, 2.511 ms went to finishing an undo event. The third spent 1.452 ms polling. No further message dispatch appeared after the first repaint in these 4,500 actions. The maximum timer overhead was 0.092 ms. The older 66.438 ms remainder did not recur. The earlier failure still counts. Guest CPU steal time was 9.73%, 11.40% and 6.90% over the respective sessions.

### Repeating the queue measurements on four CPUs

The same test executable then ran on four virtual CPUs. Every p95 met 50 ms. Each session recorded one input above 100 ms. Across all 16 current preview trials, 240 of 240 groups met p95 and eleven of 24,000 inputs missed the maximum.

| Run | Move p95 | Valid p95 | Invalid p95 | Paste p95 | Undo p95 | Key p95 | Maximum |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `queue16-wide-1` | 21.457 | 28.905 | 30.166 | 25.485 | 14.646 | 17.319 | 100.308 |
| `queue16-wide-2` | 16.410 | 40.673 | 39.586 | 26.418 | 15.463 | 15.382 | 113.869 |
| `queue16-wide-3` | 10.930 | 22.523 | 23.978 | 36.366 | 20.385 | 24.014 | 114.374 |

Paste 46 spent 95.314 ms in the text control. Valid replacement 40 and invalid replacement 36 spent 102.012 and 107.472 ms there. The time left after the first paint was just 0.044, 0.033 and 0.037 ms. An independent host sampler on a separate CPU found increases in guest steal counters on all four CPUs around each of these edits, with no cgroup throttling. These host counters include other processes and cannot establish how long the UI thread waited. The full durations still count.

### Matching the application manifest in the test process

The test executable now includes the distributed application's DPI and common-controls manifest. The first complete desktop run (`completion17/desktop-ui1`) passed 52 functional checks and all 15 edit p95 limits. At ten spans, backspace 93 took 108.923 ms, including 101.022 ms in painting. At 1,000 spans, comma 83 took 214.782 ms, including 196.115 ms updating controls. The initial edit calls took 0.637 and 0.575 ms, respectively. The picker p95 was 518.160 ms. All three misses count.

The same five editing cases then ran on three fresh virtual desktops with the next test build (`merge18/queue18`). The [independent editor run](../scripts/qa/editor.py) excluded the launch and animation workloads. Every run covered 1,500 inputs and 1,000 open and close cycles. The largest of 15 p95 values was 13.267 / 11.525 / 11.289 ms. The longest action was 38.910 / 34.520 / 26.861 ms. All 90 timing limits passed. The two long waits in the full suite did not recur in this focused workload.

The full desktop test then ran on a fresh virtual display with the new measurement lock. It waited for a separate JPEG trial before starting. All 52 configured cases passed. The 1,500 edits met all 30 thresholds. The slowest edit took 85.373 ms. The highest group p95 was 14.167 ms. Drop to responsive Cancel took 7.358, 4.343 and 4.596 ms at p95. The submission test recorded all 3,200 changes at 100% and 200%, with group p95 timing errors of 1.632–2.457 ms. A submission alone cannot establish that the display showed the change.

The [budget checker](../scripts/qa/budgets.py) returned 53 met and seven unavailable metrics. Three sets of file counts require Windows storage. Changes in GDI objects, USER objects, handles and committed memory need native resource counters. The test cannot qualify those seven metrics on Wine.

### How much work comes from the text field?

The [paired test](../scripts/qa/field_control.py) compared the application with a standalone multiline Windows EDIT under Wine. The plain field had the same visible bounds, styles, font, margins, text limit and word breaks. It received the final 4,216 UTF-16 units directly, including the 108 automatic line breaks. Mirelle received the original 1,000 page numbers through text replacement or the clipboard. Each paste and its undo had to preserve the correct contents. Both fields displayed the same 109 lines.

The same binary ran three times on four virtual CPUs and three times on one. Each row below covers 100 replacement pairs and 100 paste pairs after warm-up. Each field ran first in 50 pairs per operation, in shuffled order. Values are milliseconds through the end of message handling. The difference is the median of the 100 individual app times minus their matched plain field times.

| Run | Replace p95, plain / app | Median difference | Paste p95, plain / app | Median difference | Maximum, plain / app |
| --- | ---: | ---: | ---: | ---: | ---: |
| `field16-wide/1` | 13.894 / 20.351 | 1.880 | 25.815 / 31.035 | 5.405 | 129.303 / 40.343 |
| `field16-wide/2` | 13.531 / 19.159 | 1.291 | 16.636 / 24.378 | 2.922 | 20.943 / 33.592 |
| `field16-wide/3` | 23.524 / 34.194 | 5.093 | 16.033 / 26.695 | 1.690 | 69.814 / 70.324 |
| `field16-one/1` | 10.120 / 12.088 | 1.109 | 10.408 / 11.746 | 1.052 | 16.119 / 15.172 |
| `field16-one/2` | 10.641 / 11.887 | 1.517 | 9.991 / 12.187 | 1.447 | 16.226 / 21.973 |
| `field16-one/3` | 10.706 / 11.564 | 0.977 | 11.061 / 14.251 | 1.431 | 15.792 / 25.413 |

In the first four-CPU session, insertion 15 in the plain field took 129.303 ms, including 126.567 ms inside `EM_REPLACESEL`. This exceeded 100 ms without reading the clipboard or running Mirelle's validation and layout. No Mirelle operation in this comparison exceeded the maximum. A slow EDIT is sufficient to reproduce a stall on this system. This experiment cannot assign a cause to all eleven earlier stalls. The p95 and maximum for the application still use the original, unadjusted timings.

### A test process can finish before a Wine fault

The first timing run with detailed editor instrumentation, `detail16-1`, printed five successful test results. Wine then reported a write fault at `00006FFFFC30327B` on thread 011c. This failed the run. A small C display program and a separate toolchain smoke test had also produced a fault at this address. In a separate trace, a Wine device service mapped `ntoskrnl.exe` at `00006FFFFC2F0000`. Thread 011c in that process loaded the bus and USB drivers. The test program was in a separate process. The original fault log lacks a process identifier, so the later trace cannot prove the origin of that individual fault.

A display-only executable ran 48 times. All 24 standard runs and eight each with the USB driver, bus driver or both disabled exited cleanly. That comparison provides no reason to disable a driver. The [launcher](../scripts/cloud/wine.sh) and [test driver](../scripts/qa/wine.py) now reject an unhandled page fault, exception or unimplemented call even after a successful client exit. The suite includes a simulated late fault and preserves its log. Timing from the failed launch and the traced launch is separate from ordinary editing trials.

### Does a pointer move the intended file?

The [reordering tests](../crates/desktop/src/win/app/tests/reorder.rs) use Windows mouse messages, the real list control and mouse capture. In `reorder11-before`, dragging upward past the top exposed row 10 but inserted at row 11. The list used its scroll position from before the scroll. It now queries the actual top row after Windows scrolls, bounds the destination to the visible list and keeps the insertion line inside the viewport. The same up and down tests passed in `reorder12-after`.

A second test, `reorder13-before`, pressed Delete while the mouse still held a different row. The release moved the wrong occurrence and produced 3, 2, 4, 5, 6. The list now cancels capture before a row is inserted or deleted, on losing focus or capture, on cancellation and on teardown. All five tests passed in `reorder13-after`. They checked that the order stayed 2, 3, 4, 5, 6 and verified the line at both edges at 96, 120, 144, 168 and 192 DPI. Keyboard and pointer input both produced the nine-page packet with the same selected cover. Moving a repeated file preserved the occurrence and required fresh approval. Physical input and assistive technology remain separate Windows checks.

## B06 · Were complete drawings visible?

[Read the investigation, including all failed controls and the two-reader experiments.](animation-investigation.md)

**The [latest five-scale run](animation-investigation.md#rechecking-every-scheduled-drawing) showed every scheduled drawing.** Both observers saw all 16,000 measured changes and all 160 warm-up changes. They saw 11 followed by 12 on all 37 originally affected plays on both display paths. All 946,302 timed and 38,294 rapid observations matched exactly. The worst per-clip timing error p95 was 6.888 ms. The shortest interval between submissions within a timed clip was 36.769 ms. These observations include a successful repeat of both [failed cases under overlapping load](animation-investigation.md#when-the-display-benchmark-overlaps-another-job).

The [corresponding fault tests](animation-investigation.md#did-the-observers-still-catch-damage) required the image check to fail. Each reader identified the deliberate fault on all 37 plays, including warm-up, in each of four tests. All 4,300 reads taken entirely within a damaged interval and 36 additional boundary reads were rejected.

In [eight multicore trials of the same test program](animation-investigation.md#disabling-each-fix-on-the-current-build), disabling the server wait produced 80 black readings. Restoring the wait and forcing full redraws on the copied display produced 352 mixed readings. The six corrected trials identified all 93,092 observations.

**The [earlier two-scale retest](animation-investigation.md#rechecking-every-transition) passed all 198 checks.** In `fixed16-channel`, both readers saw all 6,400 scheduled changes across 1,200 plays at 100% and 200%. They identified all 375,630 timed reads and all 33,923 rapid reads. On each display, both readers saw the complete transition on all 37 originally affected plays. Worst per-clip timing error p95 was 8.365 ms and the shortest submission interval was 37.334 ms. The test used one virtual CPU following the [starting observation trials](animation-investigation.md#starting-each-play-with-a-fresh-observation). Windows compositor timing and physical display presentation remain open.

The [matched fault tests](animation-investigation.md#checking-both-readers-on-the-same-build) used the same program and observers. Each reader detected two black points on 37 of 37 shared-display plays and a mixed drawing on 37 of 37 copied-display plays. Both damaged recordings failed. The readers rejected all 1,429 full observations of the damage and another 15 at the edges.

In [eight further trials](animation-investigation.md#switching-off-one-fix-at-a-time) with the same executable, removing the wait produced 73 black reads. Forcing full redraws produced 354 mixed reads. All 427 have individual point maps. Restoring both fixes gave 77,402 clean reads across 21,000 updates in six independent trials.

Two [five-scale repetitions](animation-investigation.md#repeating-at-five-scales) on this build passed 318 checks each. The readers recognized all 1,852,106 timed reads and all 71,690 rapid reads. Both saw every submitted drawing. Three of 32,000 planned changes expired, one in Saved play 7 at 125% and two in Saved play 99 at 150%. The lowest per-clip coverage was 99.75%. The highest p95 was 8.540 ms. Both readers observed all 37 required transitions at 200% on both displays in both repetitions.

### Exact color

A stricter retest compares every opaque RGB channel with zero tolerance. The [first complete two-scale trial](animation-investigation.md#recovering-before-playback-and-observing-the-final-hold) failed three timing checks and both observers completed a read of the last Turn drawing too late. All 37 affected transitions were present. The [rerun on the same executable](animation-investigation.md#repeating-exact-color-checks-at-two-scales) passed 206 checks. All 396,030 reads matched. Both readers saw all 6,395 submissions out of 6,400 planned changes. The animation clock replay accounted for the five expiries. The strict check now rejects any missed submission, including during warm-up.

The [first five-scale exact run](animation-investigation.md#exact-color-at-five-scales) passed every one of 338 numeric checks. Across 3,000 measured plays plus warm-ups and stress checks, all 940,469 reads matched the artwork exactly. Both readers observed all 15,994 submissions and the 37 originally affected transitions on each display. All six expired changes were in Turn. The highest timing error p95 was 20.642 ms. The smallest gap between submissions was 36.995 ms.

Both observers also caught black pixels, a mixture of drawings and a one-level blue error on every affected play in four [separate fault tests](animation-investigation.md#confirming-exact-detection-on-all-37-plays). All 3,115 complete readings of planted damage and 42 boundary readings were rejected.

### Standalone GDI with exact color

The standalone playback and stress tests now use the same per-channel comparison as the dual-reader tests. The first trial reached 7,998 of 8,000 planned changes. Two callbacks resumed after a slot expired. The lighter-load repeat reached all 8,000 and observed the 37 original pairs. All 202,724 timed and rapid reads in that repeat matched. The slowest clip p95 was 12.822 ms. [Timing and replay details](animation-investigation.md#rehearsing-the-standalone-windows-reader) include both missing slots from the first trial and the corresponding successful repeat.

### Look in the portable executable

The [OLE experiment](animation-investigation.md#checking-the-packaged-reader-during-a-drag) used the same reader as the ZIP. The polling-only trial missed a second Look drawing on the copied display at 175%. The follow-up used independent server notifications and polling. Each row below covers 100 measured drags after one warm-up. Entries give the shortest, median and longest server interval between Look drawings 1 and 2, in milliseconds. Error p95 measures absolute deviation from 100 ms. The separate 80 restart drags check motion settings.

| Scale | Shared interval, ms | Shared error p95, ms | Copied interval, ms | Copied error p95, ms |
| --- | ---: | ---: | ---: | ---: |
| 100% | 79 / 100 / 145 | 5 | 94 / 100 / 232 | 16 |
| 125% | 94 / 100 / 145 | 4 | 95 / 100 / 180 | 9 |
| 150% | 91 / 100 / 203 | 13 | 37 / 100 / 186 | 12 |
| 175% | 94 / 100 / 159 | 20 | 39 / 100 / 174 | 21 |
| 200% | 86 / 100 / 170 | 29 | 86 / 99 / 196 | 14 |

All 1,090 drags completed the expected sequence. All 40 reduced-motion drags skipped the first Look drawing. Each retained the last pose until cancellation. The poller recognized all 145,367 reads and the second observer confirmed all 3,230 server updates.

### Saved in the result window

The [current result window test](animation-investigation.md#repeating-the-result-window-test-with-the-current-renderer) verified 48,881 exact screen observations and 1,818 changes for 202 simulated completions at 200%. Done retained keyboard focus. The two display observers recorded all 37 affected plays on both paths.

[Two earlier 200% recordings](animation-investigation.md#watching-the-result-window-at-200) also cover delivery of the completion message, the visible result, the entire Saved animation and keyboard focus on Done. Across 202 completions, independent polling identified all 48,017 images and the server recorded all 1,818 expected changes. Both displays showed 11 followed by 12 on every one of the 37 originally affected plays. The interval between the two redraws had a median of 100 ms and p95 of 102 ms on each display. This measure uses the display server clock. Physical display timing requires Windows hardware.

### Earlier controlled comparisons

The [fault detection check](animation-investigation.md#every-planted-fault-detected) also worked in reverse. On a separate test display, a third client put two black points or a mixed drawing at the same 37 play numbers. Both readers rejected every complete read while the damage was present, 1,281 out of 1,281. Every rejected image matched the intended pattern. The screen test failed both damaged recordings. These controlled failures are separate from clean playback.

In `motion16-share` and `motion16-copy`, GDI and X11 saw the complete transition on each of the original 37 plays, including warm-up. Across both recordings every one of 135,271 GDI reads and 184,528 X11 reads was identifiable. Both readers observed 6,399 changes out of 6,400 planned. At 100% Turn 12 reached the renderer after drawing 5 had expired. Coverage was at least 99.833% in each group. The largest clip p95 was 27.691 ms against a 35 ms limit. The minimum submission interval was 37.349 ms. See [the per-scale results](animation-investigation.md#normal-playback-on-both-displays).

Turning off the display wait reproduced 77 black GDI reads, 95 black X11 reads and one mixed X11 read. With copying, forcing full redraws produced 200 mixed X11 reads. The [six corrected repeats](animation-investigation.md#reproducing-the-faults-with-the-fixes-switched-off) produced no bad images in 87,089 reads across 21,000 forced updates. The control and corrected measurements share one instrumented executable. These workloads test transfer integrity. Their forced updates do not measure normal clip pacing.

The [five-scale tests](animation-investigation.md#five-scale-checks-on-the-latest-build) added 3,000 measured plays. The shared run delivered all 8,000 changes to both readers. On the copied path, four expired and three individual reads missed their observation windows. The lowest clip coverage was 99.5% and the worst p95 error was 30.305 ms. All 798,305 reads were identifiable. The application skipped an expired drawing 11 in Saved 68 at 175%. At 200% every original pair was visible to both readers in both runs. The earlier `sweep14-copy` still failed five timing checks.

The [regression check](../scripts/qa/saved.py) requires both readers to confirm every affected transition at 200%. It rejects a missed or skipped pair even if the timing and percentage criteria pass. Replaying the earlier results through this check rejected `sweep13-copy` for missing drawing 11 in play 39 and `sweep13-isolated` for missing drawing 12 in play 23. In both cases the change was never submitted. Both latest two-scale and five-scale comparisons met the additional requirement. The Playback sheet uses this rule for every 200% row.

The [point recorder](animation-investigation.md#locating-the-faulty-points) then mapped 313 additional failures under two deliberate controls. All 254 mixed reads with full redraws split at the same row. Both observers also identified 14 identical patterns of black regions with the display wait disabled. Turning both fixes back on in that same test binary gave 85,485 reads with no faulty drawing across six more runs. This brings the two corrected stress series to 172,574 reads. No duration from a forced stress trial is used to qualify normal animation timing.

### Previous retests with the retained bitmap

**Result after fixing the display transfer, the timer and the bitmap update.** In `motion14-share` and `motion14-copy`, both readers saw drawing 11 followed by 12 in all 37 affected plays, including warm-up. Across 1,200 measured plays there were zero unidentified images in 135,971 GDI reads and 183,968 X11 reads. The read counts include warm-ups and controls. The two readers may observe the same event.

The [two retests](animation-investigation.md#timed-playback-with-the-retained-bitmap) submitted 6,398 of 6,400 expected changes. GDI saw all submissions. X11 saw 6,396 before their deadlines. Two late callbacks skipped expired drawings and two X11 reads completed after the cutoff. The worst per-clip p95 error was 27.778 ms against the 35 ms target. The smallest within-clip interval between submissions, including warm-ups and stall checks, was 37.336 ms. These tests use the release renderer compiled with instrumentation. The physical Windows display still needs verification.

The [two fault controls](animation-investigation.md#same-build-two-independent-readers) reproduced 21 black GDI and 15 black X11 reads without the wait, and 249 mixed X11 reads with full transfers on the copied display. Three independent repetitions of the corrected renderer in each display mode yielded 21,000 forced updates with zero unidentified reads. The shared display had 26,787 GDI and 20,451 X11 reads. The copied display had 24,220 GDI and 20,543 X11 reads.

### Before retaining the bitmap

The previous pair of 600-play runs, `motion13-share` and `motion13-copy`, had zero unidentified reads out of 139,113 GDI and 187,638 X11 reads. In each run, both observers verified drawing 11 followed by 12 for all 37 affected plays.

The application submitted 6,398 of 6,400 planned changes. GDI observed all 6,398 submissions. X11 observed 6,396. Two late callbacks skipped expired drawings and two X11 reads missed their observation window. Across the two runs the worst per-gesture p95 absolute error was 21.542 ms, within 35 ms. The smallest within-gesture interval between submissions, including warm-ups and induced stalls, was 37.186 ms. Before the timing change one interval was 0.788 ms.

In [controlled repeats](animation-investigation.md#testing-the-fix-with-the-revised-timer) the same executable reproduced 18 black reads via GDI and 26 via X11 when the transfer wait was disabled. The corrected renderer had zero unidentified reads in 24,904 GDI and 17,780 X11 reads over 10,500 forced updates. Disabling the smaller redraw area with the copied display produced 222 mixed reads. Enabling it gave zero in both observers. The test rejects a single unknown even if every scheduled drawing also appears.

### Earlier observations

**A real defect in the first screen test.** On the original artwork, the independent observer recognized all 1,600 requested changes at each scale. p95 absolute timing error was 9.63 ms at 100% and 12.26 ms at 200%. The run failed. At 200% there were also 36 unrecognized samples during measured playback and one during warm-up. All 37 were between the second and third drawings of Saved, as the cover rose. The original observer had treated the overall verdict as unavailable. It now [returns a failure](../scripts/qa/presentation.py) on even one unidentified read, including warm-up. Seeing every intended drawing cannot hide a broken intermediate image.

1. The [diagnostic observer](../crates/desktop/src/win/pet/tests/presentation.rs) compared RGB triplets with both adjacent drawings. Four more faulty reads matched the new drawing at 28 of 30 positions. Two points matched neither. An isolated Win32 window replaying just the two drawings reproduced black pixels at local coordinates (230, 189) and (236, 190). The input pixels were opaque in both drawings. This reproduces the symptom without the app's controls or animation timer.
2. Changing only the transparency treatment removed those two faults in three separate controls. In [Wine 10's X11 drawing path](https://github.com/wine-mirror/wine/blob/wine-10.0/dlls/winex11.drv/bitblt.c#L1791-L1862), updating the color image and changing the window outline are separate operations. The experiment implicates the changing outline in this environment. It does not establish the exact ordering inside the display server or a defect in the Windows compositor.
3. The [revised page and cover](../crates/desktop/art/mod.rs) rise in front of the cape. The build rejects a single changed alpha byte across the 19 drawings. The isolated replay no longer produced the two black points. A first replay recorded a separate 11-read burst at seven lower positions. Further runs with and without topmost placement respectively recorded 5,091 and 7,594 clean reads. The cause of that burst remains unconfirmed.
4. The expanded observer checks all 1,178 changing pixels at 100% and all 4,293 at 200%. In a 15-set rehearsal while other tests were active, it found zero unrecognized samples and one skipped turn drawing. The next update arrived 206 ms after the request and selected the third drawing. The test clock uses the instant of the request for the 350 ms stall to avoid counting first-draw time twice.

**Two complete retests of the corrected drawings.** Each row includes 100 plays of each of the three clips. Each retest also covered a warm-up per clip, reduced motion and a forced stall. The second retest includes the stationary parts of the artwork. Both met the display criteria for each clip separately, including at least 99% of expected changes and p95 error at most 35 ms. At 200%, Saved had 800 of 800 visible changes in both tests. All readings, including warm-up, are in the unknown count.

| Test and scale | Pixels per read | Screen reads | Unknown | Submitted of 1,600 | Observed of 1,600 | Absolute error p95, ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `display7` changing, 100% | 1,178 | 38,925 | 0 | 1,600 | 1,597 | 12.00 |
| `display7` changing, 200% | 4,293 | 38,350 | 0 | 1,599 | 1,598 | 12.15 |
| `display8` all opaque, 100% | 13,483 | 38,073 | 0 | 1,599 | 1,599 | 14.81 |
| `display8` all opaque, 200% | 54,675 | 34,237 | 0 | 1,598 | 1,598 | 15.31 |

**Eight changes were missed across 6,400 expected.** In `display7` at 100%, a 301 ms gap in screen reads overlapped three changes on Saved play 16. At 200%, Turn 25 skipped a drawing and Turn 63 submitted consecutive drawings about 2 ms apart. Only the latter was seen. In `display8`, the application skipped one late drawing each on Saved 27 at 100% and Turn 24 and 78 at 200%. The corresponding submission gaps were 227, 224 and 200 ms. The app advances to the current pose after a delay. No out-of-order drawings were detected. A skip counts against the observed fraction. An unidentified drawing fails independently.

The observer reads the screen on a separate thread. It recognizes pixels within three channel levels and timestamps each read at completion. It records clocks, numeric drawing IDs and counts only. It never substitutes an expected drawing for an unreadable frame. The virtual desktop cannot establish what a physical panel displayed between samples. Repeat on an unobstructed physical Windows display before release.

**Separate rapid replay failed.** In a subsequent isolated Win32 replay of corrected drawings 11 and 12, trial 19 logged a black partial drawing at update 79. The test waited 3 ms between updates, well below the normal 100 ms. Of 54,675 opaque points, 44,880 were black and matched neither drawing. A window check returned the test window at the first mismatching point and found no overlapping window there. The check followed the read and cannot exclude a transient obstruction. Trial 29 recorded two further reads with 53,392 and 34,406 black points. Overall, three reads failed across two of the 30 trials. Both failing trials used 3 ms waits. The rapid replay used an independent window and no application timer. Its result is separate from both full retests. Both an independent X11 observer and GDI subsequently reproduced the black output. A forced full-window redraw also exposed mixed drawings that only the X11 observer detected. The [full investigation](animation-investigation.md) distinguishes each control, the change to partial redraw and the subsequent fix for the Wine shared-memory failure.

**Same test with the transfer wait switched off and on.** On the shared-memory display, switching off the wait reproduced 42 black reads via GDI and 24 via X11. Enabling it kept every read clean across three fresh runs, 10,500 forced updates in total. GDI recognized 8,451 / 8,660 / 8,185 reads and X11 recognized 6,264 / 7,101 / 6,669. The two readers can observe the same event. They use distinct clocks and their counts do not represent independent failures. The [test and evidence](animation-investigation.md#waiting-for-the-x-server) include a negative control built into the test executable only.

## B08 · Recovery and sampling

The first repeat series (`run5-repeat`) alternated 50 nine-page merges with 50 PNG jobs. All 100 saved files passed separate verification. Job p95 was 246 ms for merge and 773 ms for PNG. After 30 seconds of recovery the driver held five descriptors, no child process and 2.24 MiB RSS. The largest sampled tree RSS was 44.02 MiB. The slowest interval between samples was 497 ms. This trace cannot exclude brief memory spikes.

The subsequent driver schedules external observations on 50 ms boundaries. It records collection and scheduling latency separately. The Linux test session isolates worker selection from unrelated processes. On Windows, the [lab counter](../crates/broker/src/lab.rs) checks peak job commit at the end of every worker invocation. These counters are independent of external sampling.

In `run6-repeat`, all 100 outputs passed independent checks. The two job p95s were 219 and 712 ms. At the end of recovery, the driver held five descriptors, 2.26 MiB RSS and no child process. In 1,375 observations, the median interval was 50.2 ms, p95 was 69.3 ms, the maximum was 254.9 ms and 25 intervals exceeded 100 ms. Five snapshots were lost. Peak sampled tree RSS was 44.0 MiB. This remains a sampled lower bound.

In `run7-repeat`, the worker under test completed 50 merges and 50 PNG jobs. All 100 outputs passed independent verification. Job p95 was 172.29 ms for merge and 508.53 ms for PNG. After the 30-second recovery the process held three descriptors, 2.26 MiB RSS and no children. Of 1,294 intervals, two exceeded 100 ms. The median was 50.00 ms, p95 was 52.74 ms and the maximum was 102.90 ms. The sampler lost one snapshot. The 8.7 and 44.0 MiB sampled tree RSS peaks are Linux observations. Native peak worker commit remains unmeasured.

In `run8-endurance`, the Linux broker ran 48 scheduled jobs in eight hours followed by 100 recovery jobs. All 172 saved outputs passed the independent checks. Across 49 settled observations the broker held five file descriptors and used at most 2.223 MiB RSS. After the final 100 jobs and a 30-second recovery it held five descriptors and 2.141 MiB RSS. That was an increase of 0.035 MiB across the recovery batch. The longest scheduling delay for a job was 27.274 ms. Across 36,890 process observations 21 queries restarted after a child exited. The longest interval between samples was 1.829 s. Seven measurements of Windows worker or broker commit remain unavailable in this Linux run.

### What happens if a process exits during measurement?

The earlier observer could lose a whole sample when a selected child exited before the memory query. It also counted an access denial in the same way. A controlled [sampler test](../scripts/qa/test_sampler.py) reproduced both paths. The original count cannot tell us which one applied to an individual missing sample.

The [updated sampler](../scripts/qa/measure.py) restarts the process-tree query when a selected child exits, at most twice. All time spent rescanning counts toward collection time. Each row records the number of restarts. A persistently unstable process tree or permission refusal fails the trial. Previously completed results survive cleanup. A Windows invalid-parameter error qualifies for a rescan only if the child actually ended.

During Linux shutdown the OS can remove the process address space before the parent receives its exit code. In 96 short runs, the last descriptor query met this boundary 11 times. Twice, the immediate check for an exit code still returned nothing. Both processes had zero virtual memory and subsequently exited successfully. The updated observer requires a confirmed exit, preserves the actual status and reports that final query. A second set of 96 runs recorded 455 observations and 13 such shutdown notices. All exited successfully.

### B16 · When storage runs low during a split

The `restarted8` broker trial failed during the ninth scheduled cancellation, job 36 of 48, at about 5 h 50 min. The preceding 35 rows include eight cancellations and 54 reported saved files. This trial did not reach independent output verification or the 100 recovery jobs. The old assertion retained only the fact that the result differed from `Err(Code::Cancelled)`. Its exact return code was lost.

The work volume went from roughly 263 MiB free to 229 MiB around this failure. The broker protects 256 MiB plus the space needed for the next operation. Seven files in a concurrent package layout totaled 13,109,824 bytes. Their modification times fell within the final second before the last write to the resource trace. The trace shows two children followed by none, with the last sample at 21,002.097 seconds. These observations support an earlier refusal for insufficient space. They cannot establish the missing code or the time of the last free-space check.

In a [controlled broker test](../crates/broker/src/testing.rs), the first part reached validation. Simulating loss of the reserve while sealing it, or at the start of the next part, returned `NO_SPACE` before the cancellation callback. Both cases left the destination absent and the broker reusable. With the reserve intact the next run reached the second worker callback and returned `CANCELLED`. The [workload test](../crates/worker/tests/workloads.rs) now saves the actual result and the [sampler](../scripts/qa/measure.py) records storage throughout the run.

The replacement build completed `endurance16-short` with four six-second slots, 100 further jobs and a 30-second recovery. The cancelled split produced zero files. Independent checks verified all 106 published files. Minimum sampled free space was 752,975,872 bytes. The end count remained at five file descriptors. This 131.4-second rehearsal is separate from the full eight-hour test.

In `endurance16-full`, all 48 scheduled jobs completed over eight hours, including 12 cancellations. The broker then processed 100 alternating jobs and idled for 30 seconds. All 172 published files passed independent checks. Sampled free space stayed at or above 559,534,080 bytes. The largest recorded launch delay was 20.816 ms. All 49 quiet intervals had five descriptors and no worker. RSS rose by 52 KiB over the final 100 jobs and recovery.

The [counter check](../scripts/qa/budgets.py) failed on eight explicitly lost observations. The older sampler wrote 35,868 complete snapshots. It lost three queries during the scheduled phase and five during the final batch. Each job still had at least one complete reading. The earlier `run6-repeat` and `run7-repeat` also fail this check, with five and one lost respectively.

### B16 · What runs while the reader stays open?

The [shell trial](../scripts/qa/wine.py) starts the executable extracted from the portable ZIP in a new Wine prefix. After warm-up, each of 48 scheduled interactions opens the system picker, cancels it and checks that the reader returns. A separate one-second sampler checks the same process between interactions. This trial exercises a resident reader. The [mixed job workload](#b16--when-storage-runs-low-during-a-split) exercises processing, cancellation, publication and recovery.

The previous sampler kept a combined list of observed Windows modules. It could leave a gap in that list when the OS denied access. The revised sampler fails on access errors. It saves individual lists before opening the picker, after warm-up and after the final interval. The [audit](../scripts/qa/summarize.py) requires the reader in each snapshot, rejects the worker or qpdf, and recomputes the combined inventory. These snapshots cannot rule out a short-lived load between samples.

In `shell16-check`, the 48 four-second slots ran for 192.0005 seconds with 193 samples. The checkpoints saw 30, 34 and 34 modules, including the reader each time. No worker, qpdf module or child process was observed. The following 13 counter readings covered 12.01158 seconds. This short test rehearses the procedure without qualifying the eight-hour schedule.

### Missing seconds during picker interactions

`ship13-confirm` completed all 48 interactions over 28,800.0004 seconds. It **failed the one-second sampling check**. The earlier driver accepted 28,799 samples because it checked the ten-minute boundaries. Inspecting every second revealed no observations at seconds 25,409 and 25,801. The first gap ran from 25,408.88999 to 25,410.00307. During the other gap the picker closed at 25,801.0416 seconds. The previous loop skipped a sample whenever it reached the deadline late, even by a few milliseconds. The later idle trace had zero CPU and I/O growth, but covered only 599.99922 seconds between its endpoints.

The same older sampler missed second 8,698 in `ship14-shell` and second 4,914 in `ship16-shell`. In the latter run the adjacent timestamps were 4,913.20930 and 4,915.00610 seconds. None of the 48 picker interactions occurred in this gap. The eight-hour session ended normally, but the independent audit rejected its 28,800 readings. The 601 follow-up readings covered only 599.99556 seconds. Both the missing second and the short span count as failures.

A further run using the old sampling loop, `ship16-checked`, recorded 28,796 observations over 28,800.00129 seconds. It missed seconds 968, 1,245, 9,810, 10,801 and 28,119. All 48 picker cycles completed. The process kept 20 file descriptors and two threads and showed no children. The five missing seconds still fail the measurement. Across these four eight-hour runs the old loop missed nine observations.

After a 60-second warm-up on that same process, 601 independent idle samples spanned 600.01240 seconds. CPU time, I/O counts and the number of file descriptors stayed constant. Median resident size was 31.17 MiB. This successful idle measurement does not fill the five missing observations.

The [updated shell test](../scripts/qa/wine.py) now drives the picker on a separate thread. Counter readings keep their own absolute deadlines. The baseline completes before the clock for the remaining observations starts. A late wake-up still allows a real measurement within that second. An entire lost second stops the trial. The [offline check](../scripts/qa/summarize.py) compares actual timestamps with the expected seconds. It rejects a missing observation even if all 48 interactions and their boundary readings are present. An older record can be inspected without qualifying it.

[Tests with a controlled clock](../scripts/qa/test_wine.py) blocked the picker through the first sample and delayed another counter read past the next deadline by 41.6 ms. The test kept one actual reading per second and recovered the original schedule. Other tests removed a reading, substituted an observation in an occupied second and shortened the span. All three invalid recordings were rejected.

### Eight hours with an independent sampler

The new sampler completed all 48 scheduled interactions on the earlier portable build in `ship16-sampled`. The [replay](../scripts/qa/summarize.py) found 28,801 real readings at seconds 0 through 28,800. Elapsed time was 28,800.01739 s. The largest delay from a reading’s scheduled second was 366.03 ms. There were no missing seconds, child processes or changes to the counts of 20 file descriptors and two threads. The three snapshots listed 30, 33 and 34 Windows modules. None contained the worker or qpdf.

Three initial window listings failed when an X window disappeared. The [driver](../scripts/qa/wine.py) retried only those passive queries. It never repeated a click or an Escape action. The interval from dispatching the click through detecting the common picker had median 244.902 ms, p95 513.759 ms and maximum 544.608 ms. Three observations exceeded 500 ms. This interval includes the external click tool and polling delay on the same resident process. B01 measures 50 fresh launches with a separate client.

The independent idle check then warmed for 60 seconds and observed the same process 601 times over 600.02254 s. The counters showed no CPU growth, I/O or file descriptor change. Median RSS was 30.90 MiB. This Linux process measurement cannot establish the Windows private-memory limits.

## B09 · Page planning

Three independent optimized runs used 1,000 iterations of each input. The comparator expands a sequence. The planner also validates input, checks repeat policy and preserves spans. Each case must produce exactly the same page sequence before timings count.

| Case | Planner p95, µs | Expanded p95, µs | Planner allocations and bytes | Expanded allocations and bytes |
| --- | --- | --- | --- | --- |
| Three whole inputs, 10,000 pages | 0.180 / 0.164 / 0.308 | 4.291 / 4.279 / 4.822 | 4 · 136 | 3 · 176,000 |
| 1,000 short spans | 54.247 / 53.394 / 267.000 | 6.503 / 6.498 / 32.199 | 13 · 36,604 | 9 · 16,352 |

All six planner p95 values were under 5 ms. Three whole inputs produce three spans. The short case remains slower than simple expansion, with a maximum session p95 of 0.267 ms. The control’s smaller number does not include the planner’s policy decisions. Keep span planning and check the actual editor separately. Raw records are `planner-1.csv` through `planner-3.csv`.

## B10 · Packet operations

The [workload test](../crates/worker/tests/workloads.rs) ran three shuffled sessions of 30 measurements after one warm-up for each case. The job interval includes preparation and save. Elapsed time also covers intake and automated preview work as applicable. Neither includes independent verification or human review.

| Case | Job p95, ms | Elapsed p95, ms |
| --- | --- | --- |
| Merge the packet | 272 / 274 / 191 | 421 / 368 / 314 |
| Split after 1 and 7 | 372 / 467 / 403 | 469 / 523 / 440 |
| Extract 1,8–9 | 200 / 164 / 136 | 237 / 207 / 199 |
| Structural PDF | 173 / 214 / 137 | 223 / 255 / 182 |
| Lossy scan | 351 / 300 / 339 | 565 / 497 / 545 |
| Mixed PNG and JPEG | 80 / 69 / 65 | 195 / 176 / 140 |
| No saving at JPEG 100 | 29 / 30 / 29 | 40 / 41 / 63 |

All packet p95 times were under the two-second limit. In `run6-small`, verification included 651 attempts with 21 warm-ups and 837 published files. Cases without a smaller copy saved nothing. The independent reader checks page counts, order and the selected render and text properties. The evidence includes timings for worker, validation and save phases.

The two larger tasks ran five times after one warm-up each. The [reader](../scripts/qa/verify_workloads.py) checked 606 published files including warm-ups. The split creates 100 separate validated PDFs in one new folder. Raw data are under `run5-large`.

| Phase, seconds | 10,000-page merge | 100-part split |
| --- | --- | --- |
| Worker | 1.148 / 0.782 / 1.013 / 0.898 / 0.937 | 1.727 / 1.885 / 2.286 / 1.960 / 2.087 |
| Job | 4.755 / 3.382 / 3.863 / 4.160 / 4.122 | 9.493 / 9.614 / 12.457 / 10.114 / 10.755 |
| Elapsed | 6.469 / 4.543 / 5.005 / 6.229 / 5.401 | 9.535 / 9.645 / 12.489 / 10.150 / 10.805 |

The merge produced 2,988,520 bytes at 2,103–2,956 pages/s of job time. The split produced 73,082 bytes across 100 parts at 8.0–10.5 pages/s. Peak sampled process-tree RSS was 80.4 and 8.9 MiB respectively. A 50 ms sample interval can miss a short-lived child. Windows peak job commit remains a required independent measurement.

### Packet repeat with the revised worker

The `run7-small` trial used the same seven tasks in three fresh sessions. The independent reader checked 651 requests including 21 warm-ups, with 837 verified outputs. Each row lists p95 in milliseconds. All three merge, split and extraction sessions met both two-second budgets.

| Case | Job p95, ms | Elapsed p95, ms |
| --- | --- | --- |
| Merge the packet | 168 / 156 / 191 | 263 / 268 / 307 |
| Split after 1 and 7 | 297 / 275 / 430 | 341 / 306 / 498 |
| Extract 1,8–9 | 105 / 114 / 131 | 155 / 163 / 189 |
| Structural PDF | 121 / 125 / 139 | 153 / 161 / 190 |
| Lossy scan | 236 / 236 / 324 | 313 / 354 / 469 |
| Mixed PNG and JPEG | 67 / 50 / 70 | 144 / 121 / 174 |
| No saving at JPEG 100 | 24 / 26 / 26 | 32 / 36 / 41 |

The matching `run7-large` repetition checked all 606 outputs including warm-ups. The merge again produced 2,988,520 bytes and each split produced 73,082 bytes across 100 parts. Peak sampled process-tree RSS was 79.4 and 8.9 MiB respectively. With five measurements, all values are shown.

| Phase, seconds | 10,000-page merge | 100-part split |
| --- | --- | --- |
| Worker | 0.516 / 0.883 / 0.741 / 0.837 / 0.552 | 2.031 / 1.795 / 1.794 / 1.925 / 1.882 |
| Job | 4.272 / 3.101 / 2.836 / 4.232 / 2.637 | 10.686 / 9.533 / 9.768 / 10.941 / 9.372 |
| Elapsed | 5.737 / 4.139 / 4.103 / 5.803 / 4.178 | 10.746 / 9.577 / 9.809 / 10.990 / 9.429 |

## B11 · PDF compression

The CLI trials isolated qpdf 12.4.4 startup and processing. They included the packet, ledger, scan, line art, mixed page and already compact document. There were 30 measurements after one warm-up per input and mode in three sessions, 1,620 measured runs and 54 warm-ups. The input set totaled 9,775,861 bytes. The table reports a single set of candidate bytes, including the compact input before a skip decision. It also shows the slowest p95 of any individual case and session.

| Mode | Candidate bytes | Slowest p95, ms | No smaller copy | Lowest page SSIM | Lowest 300 dpi crop SSIM |
| --- | ---: | ---: | ---: | ---: | ---: |
| Standard | 391,081 | 132.4 | 90 of 540 | 1.0000 | 1.0000 |
| Flate level 9 | 361,519 | 227.3 | 90 of 540 | 1.0000 | 1.0000 |
| Lossy 75 | 223,316 | 141.0 | 90 of 540 | 0.9954 | 0.9895 |

At each mode the independent records contain 101 page comparisons and three fine-detail crops. Both structural settings preserved the sampled pixels. The compact document did not benefit. Keep structural default for speed and explicit consent for lossy output. These synthetic examples do not replace review of real-world small text, profiles, scans and diagrams. See `codec-series-pdf`.

## B12 · PNG compression

Oxipng 10.2.1 CLI, one thread, five original 2 MP textures and their optimized versions, three presets and three sessions. The 2 MP series contains 2,700 measurements plus 90 warm-ups. Independent checks included straight RGB and alpha, colors hidden under full transparency, dimensions and required metadata. The original five files totaled 32,017,482 bytes. The second column gives the candidate total over those originals. A separate run covered five 12 MP inputs, a 32 MP input and all six optimized counterparts, with one warm-up and one observation per case. Its single observations are unsuitable for a percentile.

| Preset | Candidate bytes | Worst 2 MP case p95, ms | No smaller copy, 2 MP | One 32 MP original, s |
| --- | ---: | ---: | ---: | ---: |
| **0** | **2,065,247** | **1,602** | **450 of 900** | **5.10** |
| 1 | 1,800,423 | 8,624 | 0 of 900 | 18.42 |
| 2 | 1,672,243 | 15,962 | 0 of 900 | 39.68 |

Keep preset 0. It met 3 s p95 on all 2 MP cases. Presets 1 and 2 saved additional bytes at substantially higher processing cost. A no-savings candidate never needs an output. See `codec-series-png` and `codec-series-large` for per-input timings and skip flags. The Windows worker must repeat pixel and memory checks close to both dimension limits.

## B13 · JPEG detail previews

An independent benchmark paired 30 full-decoding trials with 30 region-decoding trials in each of three sessions. The decoded 12 MP crops matched in every pair. The largest single intermediate raster fell from 36,000,000 to 371,712 bytes. The measured before/after pair was 524,288 bytes, within the 8 MiB pair cap. These sizes exclude decoder internals. See `pairs1` and the [driver](../scripts/qa/paired.py).

| Session | Median regional crop, ms | Paired median time saved | 95% interval for time saved |
| ---: | ---: | ---: | ---: |
| 1 | 80.32 | 70.54% | 68.27–83.83% |
| 2 | 80.25 | 70.09% | 64.17–83.30% |
| 3 | 79.37 | 71.39% | 64.22–80.41% |

The first set included concurrent compilation. The second used the same worker and fixtures. The third used the optimized worker and the same fixtures on a shared host. The cross-run comparison cannot isolate the code change. The initial comparison includes preparation and fit. The crop uses staged files. Human review time is excluded.

| 12 MP workload | Comparison p95, ms | Crop p95, ms |
| --- | --- | --- |
| Concurrent builds | 1,827 / 2,571 / 4,231 | 172 / 280 / 486 |
| Quieter repetition | 1,684 / 2,112 / 1,543 | 173 / 279 / 200 |
| Revised sampler | 1,809 / 4,870 / 1,704 | 163 / 574 / 199 |

In `run4-images`, `run5-images` and `run6-images`, each session measured 30 12 MP photo comparisons and 30 2 MP PNG jobs after warm-up. The targets were 2,000 ms to first comparison and 250 ms for a crop. The quieter session miss precludes attributing all variance to compilation. On the revised worker the middle session missed both targets. Its median CPU time across the full JPEG operation rose to 3.06 s, against 1.50 and 1.62 s in adjacent sessions. The 2 MP PNG p95s also varied at 693 / 1,682 / 535 ms. This pattern warrants a controlled repeat. It does not establish a single cause. These Linux timings include the host JPEG test adapter. The shipping worker uses WIC on Windows. Exercise the 20-row quality cases on that path and perform a separate two-person visual review.

The follow-up `crop-positions16` used three sessions of 180 pairs on the current Linux decoder. The full and regional crops agreed in all 540 comparisons. Regional decoding held the maximum temporary surface at 371,712 bytes. The corresponding full decode used 36,000,000 bytes. These paired timings measure the cost of decoding one region. The end-to-end worker trials below include additional steps.

| Session | Full decode p95, ms | Regional decode p95, ms | Median time saved | 95% interval |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 696.752 | 241.652 | 70.02% | 68.24–72.29% |
| 2 | 734.325 | 231.686 | 70.57% | 68.31–72.38% |
| 3 | 674.058 | 239.078 | 71.28% | 68.30–73.74% |

### Reducing preview cost

The [display sampler](../crates/worker/src/image/raster.rs) maps each opaque output box to an exact rectangle in the source. It averages consecutive source pixels and applies channel order once. A 1:1 request copies the oriented pixel directly. RGBA and keyed transparency keep the original premultiplied calculation. The encoder and the original bytes stay unchanged.

The [test](../crates/worker/src/image/raster/sampling.rs) compared 2,160 combinations of orientation, size, subregion, channel order and output scale. Separate checks cover half-up rounding, a color key, RGBA and invalid regions. Each of 540 timed pairs and 18 warm-up pairs produced exactly the same bytes. The table gives paired median time reductions by session. Every 95% interval excluded zero. The measured interval covers pixel sampling only. It excludes decode, encoding, validation, file I/O and UI drawing. See `sampling1`.

| Sampler workload | Session 1 | Session 2 | Session 3 |
| --- | ---: | ---: | ---: |
| Fit a 12 MP photo | 68.8% | 68.3% | 64.7% |
| Fit a rotated 12 MP photo | 55.6% | 53.2% | 52.7% |
| 256 × 256 region | 77.9% | 79.1% | 82.0% |
| Wide 2 MP downscale | 20.1% | 25.4% | 27.6% |
| Actual size at 1,024 | 79.5% | 80.0% | 78.5% |
| Rotated actual size | 73.6% | 74.7% | 73.0% |

### Which JPEG changes preserved the image?

A test of the optional AVX2 path in `jpeg-encoder` 0.7.1 produced different bytes in 158 of 210 comparisons with the current software encoder. Every different stream decoded to different RGB values. On the synthetic 12 MP image at quality 85, 137,430 pixels changed. The largest channel difference was nine levels. This experiment used the same RGB input and 4:2:0 sampling for both modes. It covered 100 qualities on the orientation fixture plus five qualities each on 22 other inputs. The application keeps its existing encoder. This was a comparison of two implementations, without a human preference score.

The [Linux test adapter](../crates/worker/src/image/turbo.rs) now reads the expected PNM header separately from the RGB data. This avoids moving a 36,000,000-byte raster just to remove the prefix. The adapter checks the dimensions and exact byte count. A truncated header, wrong header, invalid size or extra data fails the test. The Windows WIC implementation is unchanged.

The `transport12` experiment ran 30 paired 12 MP jobs per session plus a warm-up pair in each session. Within each pair the order was randomized. Both adapters used the same decoder, quality 85, crop, broker and original. All 186 outputs including warm-ups had identical SHA-256 digests. Comparison and crop values below are p95 in milliseconds. The last column reports the median paired change in comparison time with its bootstrap 95% interval. Negative values mean faster.

| Session | Original comparison | Revised comparison | Original crop | Revised crop | Change in comparison time |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 1,287 | 1,199 | 153 | 181 | −3.2% (−5.9 to +6.7%) |
| 2 | 1,304 | 1,329 | 150 | 179 | −4.8% (−9.1 to +2.3%) |
| 3 | 2,146 | 1,827 | 209 | 177 | −1.7% (−6.6 to +3.6%) |

The new adapter met both targets in these three sessions. All three intervals for comparison time included zero. In session 2 crop time increased by 5.55% at the paired median, with a 95% interval of +1.01% to +12.58%. The other two intervals for crop time included zero. These results support the removal of a known copy and stricter stream checks. They do not demonstrate a consistent speed improvement or qualify Windows.

### Repeating both image jobs with the updated adapter

In `run7-images` the worker completed three sessions with one warm-up and 30 measured jobs for each of two images. Independent verification covered all 186 outputs. The comparison includes preparation and fit. The crop uses a staged copy. The application keeps the original and candidate in separate panes. The paired preview occupied 524,288 bytes. All times are p95 in milliseconds.

| Session | JPEG comparison | JPEG crop | PNG job | PNG elapsed |
| --- | ---: | ---: | ---: | ---: |
| 1 | 1,912.299 | 215.101 | 675.918 | 800.717 |
| 2 | 1,229.508 | 142.980 | 597.272 | 664.464 |
| 3 | 1,362.063 | 164.131 | 499.680 | 597.937 |

All sessions met the JPEG comparison and crop limits and the 2 MP PNG limit. The improvement relative to `run6-images` combines the change of adapter with different scheduling conditions. The paired trial above estimates the effect of the adapter alone. On Windows, repeat these measurements with WIC and the installed worker.

### Why a crop near the left edge can take longer

The next three sessions (`run8-images`) checked 186 more outputs. One crop group missed 250 ms. All three comparison groups met 2,000 ms. The resource observer restarted five queries after a child exited and retained complete readings on each retry. Times in this table are p95 in milliseconds.

| Session | JPEG comparison | JPEG crop | PNG job | PNG elapsed |
| --- | ---: | ---: | ---: | ---: |
| 1 | 1,884.689 | **284.899** | 639.788 | 739.014 |
| 2 | 1,945.029 | 179.147 | 549.667 | 629.121 |
| 3 | 1,595.729 | 226.344 | 648.441 | 732.785 |

The separate `crop-positions16` comparison measured six locations 30 times per session. The source JPEG uses EXIF orientation 6. Its 4,000 × 3,000 stored raster appears 3,000 pixels wide and 4,000 high. The left edge of the displayed image lies at the bottom of the stored image. A scanline decoder must process the preceding compressed data before reaching those pixels. The following are regional decoding times in milliseconds at p95.

| Display position (x, y) | First stored row including padding | Session 1 | Session 2 | Session 3 |
| --- | ---: | ---: | ---: | ---: |
| 0, 0 | 2,688 | **265.7** | 238.5 | **365.5** |
| 5, 3,721 | 2,688 | 246.4 | **298.7** | **309.6** |
| 1,301, 1,999 | 1,408 | 244.2 | 220.4 | 196.5 |
| 1,372, 1,872 | 1,312 | 168.7 | 160.4 | 214.3 |
| 2,719, 19 | 0 | 48.8 | 68.2 | 55.5 |
| 2,744, 3,744 | 0 | 51.3 | 47.5 | 49.6 |

Nineteen individual comparisons exceeded 250 ms. Seventeen came from the two left-edge locations. Keeping all six locations separate exposes four slow groups that disappear when looking only at a whole session.

### Reusing the first comparison at actual size

The two paths through the [worker](../crates/worker/src/image/preview.rs) were compared on the rotated 12 MP JPEG. A bounded second decoder cut median crop time by 33.15%, 34.60% and 34.46% under Linux. The 540 paired regions matched byte for byte. One crop still exceeded 250 ms. All 540 WIC comparisons under Wine also matched, but every measured crop missed 250 ms. Peak sampled RSS rose from 63.711 to 100.461 MiB in that lane.

A follow-up isolated WIC test found 627.19 ms summed across decoder initialization medians in a 658.64 ms median crop. Copying pixels took 0.20 ms. In Wine 10, [decoder initialization](https://github.com/wine-mirror/wine/blob/wine-10.0/dlls/windowscodecs/decoder.c#L118-L142) can [decode all scanlines](https://github.com/wine-mirror/wine/blob/wine-10.0/dlls/windowscodecs/libjpeg.c#L249-L314) before the request for pixels. Native Windows uses its own implementation. Using a second decoder for every request also raised memory and left three Linux image sessions above both targets in `run9-images`.

The revised [review](../crates/broker/src/review/preview.rs) asks for a small actual-size center region during a complete fit. It checks file identity and content again before showing that region. Short pans reuse the same data. A row switch, resize that invalidates the fit, cancellation or a changed candidate invalidates the affected view. The result uses a maximum of 4,489,216 displayed and retained bytes in the 12 MP trial. Larger fits and PNG use the ordinary preview path.

| Paired study | What changed | Median time saved in sessions 1 / 2 / 3 |
| --- | --- | ---: |
| `zoom-job16` | Center available with the fit, first 100% view | 94.82% / 94.75% / 94.22% |
| `hybrid-job17` | Allow bounded simultaneous decoders, initial comparison | 14.06% / 12.38% / 11.59% |
| `first-job17-repeat` | Return the fit from the independent validator, initial comparison | 18.29% / 10.73% / 13.72% |

Each comparison matched 93 output pairs, including three warm-ups. The last study's first attempt produced all outputs, then its final identity check looked up an obsolete binary. After correcting the build references, all 93 pairs were repeated. On that repeat the 95% intervals for the median reduction were 14.79–21.59%, 8.63–15.82% and 9.87–19.31%. Every saved JPEG had SHA-256 `13b225fbf26236cd0a3dcc47a2ad0a6bb7e7ff2eb7a13081068ba8194d744a89`. Creation still runs in a separate worker. The validator reads the original and exact candidate, verifies metadata and fully decodes both images. No pixels from the encoder are accepted as verification.

The [pan test](../scripts/qa/pans.py) also opened 20 rows at each of qualities 75, 85 and 90. In `pans17-pilot` it checked 60 saved images and 558 sequences of an uncached jump followed by a 64-pixel pan and a return. Every short pan and return met the target. Four of 18 uncached position groups missed it, down from 13 of 18 with the serial decoder. An arbitrary uncached jump can still be slow.

A first repeat with the combined fit and validation executable, `pans18-first`, overlapped a separate animation measurement. The same 60 files and all 558 overlap and return sequences passed. All short pans and returns stayed within budget. Eleven of 18 uncached groups exceeded 250 ms at p95, with the slowest at 488.9 ms. Preserve this loaded trial separately from isolated measurements.

With the [timing lock](../scripts/qa/benchmark.py) in place, `pans18-quiet` used the same executable, photo, comparison rows, processor assignment and 30-sample groups. The desktop benchmark waited until panning finished. All 60 outputs and 558 overlap and return checks passed. The maximum group p95 was 21.13 ms for pans and 20.83 ms for returns. Six uncached groups missed 250 ms. At quality 75 the top left and lower left took 268.3 and 251.4 ms. At quality 90 the top left, center, near-center and lower left took 445.1, 262.6, 266.3 and 266.5 ms. All 18 uncached groups still require native WIC measurements.

### Checking the delivered preview path

`run12-images` and `run12-small` used the same optimized Linux worker and harness. The image sessions verified 186 outputs. The seven small cases verified 837 more outputs from 651 jobs. The small workloads met all measured timing limits. Each cell below reports p95 in milliseconds for 30 measured jobs. Warm-ups are verified separately.

| Session | JPEG initial fit | First 100% view | PNG job | Merge | Split | Extract |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1,693.043 | 25.477 | 901.858 | 557.84 | 1,002.45 | 419.75 |
| 2 | **2,101.596** | 57.674 | 994.490 | 617.96 | 930.56 | 354.46 |
| 3 | **2,134.207** | 20.590 | 1,172.744 | 497.86 | 733.73 | 293.18 |

The first zoom met 250 ms in every session. The initial fit missed 2,000 ms in the second and third sessions. Selected CPU steal was 34.06%, 36.89% and 38.24% over these image sessions. No time was subtracted. The packaged worker was exercised independently under Wine in 55 fresh processes. It produced the same fit and detail bytes through standalone preview and combined validation. All seven regions matched the corresponding pixels in both center views. The two invalid crops and a truncated candidate returned no pixels. That test checks correctness and leaves native Windows performance open.

### Repeat with processor counters

The same worker and fixtures in `run13-images` produced 186 independently verified files. Each session included one warm-up and 30 measured jobs per format. All three sessions met the limits for initial fit, first zoom and PNG compression. The earlier misses above remain part of the performance assessment.

| Session | JPEG initial fit p95 (ms) | First 100% view p95 (ms) | PNG job p95 (ms) |
| --- | ---: | ---: | ---: |
| 1 | 1,441.47 | 14.09 | 677.34 |
| 2 | 1,493.10 | 14.98 | 619.11 |
| 3 | 1,412.20 | 16.12 | 671.29 |

The `pans19` repeat verified 60 outputs and 558 jump, shift and return sequences with the same worker. The highest p95 for a 64-pixel shift was 16.00 ms and for a return was 23.99 ms. Two uncached jump groups exceeded 250 ms at p95. At quality 75 the position (5, 3721) took 275.215 ms. At quality 90 the origin took 285.902 ms. These wall times include scheduling delays. The accompanying worker CPU times sum across threads. They cannot be subtracted from elapsed time to isolate scheduling delays.

## B14 · Cancellation

The [40-boundary test](../crates/worker/tests/cancel.rs) used ten offsets per stage. Maximum time to terminal cancellation was 1.246 ms at intake, 0.255 ms during processing, 0.323 ms in validation and 1.754 ms before publication. Combined cleanup median 0.219 ms, p95 1.118 ms. Synchronous acknowledgement rounded down to zero whole microseconds. Each cancelled destination stayed absent and the next merge succeeded. This was a direct callback in a Linux test process. Input to visible acknowledgement still requires a timed desktop trial. See `cancel1.log`. The [fault cases](verification.md#failures-and-races) cover timeouts and recovery separately.

The `cancel13` repeat checked the same 40 boundaries and subsequent merges. Maximum cleanup time was 2.913 ms at intake, 1.546 ms during processing, 0.988 ms in validation and 0.332 ms before publication. Combined median was 0.214 ms and p95 was 1.150 ms. Acknowledgement stayed below the microsecond counter's resolution. This measures broker state and cleanup. Visible desktop feedback requires a separate Windows timing.

### D10 · Does logging slow the controls?

The [paired desktop test](../crates/desktop/src/win/app/tests/logging.rs) used 300 measured pairs in three sessions plus one warm-up pair per session. Each pair used both settings, with seeded order. A synthetic 20-file batch drove the normal progress handler, Cancel button and restoration of the previous draft on the Wine desktop. No worker ran during this timing. In detailed mode the test verified the exact 42-event sequence for every batch, searched for synthetic filenames and confirmed that disabling detail purged the entries. The default produced zero detail events.

| p95, ms | Detail off | Detail on |
| --- | --- | --- |
| Open working view | 45.32 / 44.06 / 40.31 | 40.18 / 44.81 / 36.05 |
| Dispatch 40 progress messages | 1.78 / 1.14 / 1.01 | 1.41 / 1.38 / 0.88 |
| Click Cancel and update controls | 8.11 / 6.02 / 5.07 | 5.65 / 6.25 / 7.16 |
| Restore the draft | 107.19 / 112.38 / 92.89 | 104.82 / 102.83 / 105.00 |

All three 95% intervals for paired total time included zero. Restoration dominated these UI trials. Keep the separate time to restore in the record. An acknowledgement can precede the return of the draft. Real worker cancellation and native screen presentation still need a joined trace with ETW. See `fault1/logging`.

## B15 · Power on battery

No measured power result exists. A virtual server cannot supply a valid battery reading. On a dedicated laptop, keep brightness, screen content, power policy, temperature, battery range, wireless state and background activity matched. Use separate matched runs for absent versus reading and reduced versus enabled motion. Run a fixed scripted workload for the latter. Record meter calibration, resolution and any interruption.

```powershell
python scripts\qa\energy.py target\energy.csv --template
# Fill the 20 prescribed readings on the lab system, then validate them.
python scripts\qa\energy.py target\energy.csv
```

Each of the five pairs per comparison needs at least 30 minutes per condition. The [analyzer](../scripts/qa/energy.py) uses actual discharged Wh over elapsed hours, paired differences, a Student interval and additional meter and drift bounds. It flags an inconclusive resolution or a possible 0.2 W regression and checks for recurring app work and lingering workers. Retain CPU and wakeup traces for manual attribution. A zero in an idle app counter cannot establish zero impact on battery life.

