# From a clean Windows image to the first saved file

[Plan index](README.md) · [Processing rules](processing.md) · [Interaction](interaction.md) · [Verification](verification.md) · [Diagnostics](diagnostics.md) · [Benchmarks](benchmarks.md)

**Release recommendation.** Ship one signed, self-contained, per-user x64 MSIX. A standard user should be able to install from local media, launch Mirelle from Start, merge the sample packet and quit while disconnected. Keep updates manual. A clean installation starts from an OS image that has never seen Mirelle. An uninstall followed by a reinstall answers a different question.

This is the original clean-install specification. The [engineering preview](../engineering.md) now builds executables, a portable folder and an MSIX layout. See [current evidence](../verification.md) for the remaining signing, deployment and Windows checks.

## First engineering decision

1. Package a minimal tray shell, a worker and the real file engines. Use the [Win32 manifest model](https://learn.microsoft.com/en-us/windows/msix/desktop/desktop-to-uwp-manual-conversion) with `packagedClassicApp`, `mediumIL`, `runFullTrust` and an `asInvoker` executable. Keep the shell at Explorer's integrity level. Declare one Start entry. Exclude startup tasks, services, shell extensions, file associations, network capabilities and background updaters.
2. Use a separate [AppContainer process](https://learn.microsoft.com/en-us/windows/win32/secauthz/implementing-an-appcontainer) for parsers. Validate its token, restricted job membership and access to the actual packaged qpdf dependencies, WIC codecs, Oxipng, snapshots, scratch and broker channel. Package identity alone gives no such assurance for a medium-integrity process. Verify N04 before adopting this route.
3. If activation, ACLs or packaged path redirection prevent that separation, stop distribution. Prototype a signed per-user Win32 installer with the same isolated worker and rerun the complete matrix. Keep background parsing disabled until isolation passes. Never retry a document in the shell.

## Release inputs

| Decision | How to verify |
| --- | --- |
| Proposed identity `Mirelle.Desktop`, application ID `Mirelle`, architecture x64. Target Windows.Desktop, minimum `10.0.26100.0` (Windows 11 24H2). | Support [serviced releases and editions](https://learn.microsoft.com/en-us/windows/release-health/windows11-release-information) only. Track the floor as servicing changes. Pin the actual publisher before beta, keep the package family stable and increment the four-part version. Set MaxVersionTested to a tested build. |
| Build with pinned MSVC and SDK, locked Rust dependencies and reviewed codec binaries. | Inventory the shell, worker, qpdf, transitive DLLs, embedded PNG engine, clip data, icons and third-party notices. Prefer a static CRT where supported, otherwise bundle the licensed app-local runtime. Audit both imports and loaded modules in N04. Prove no Store download, global qpdf, Visual C++ installer, WebView or developer PATH is required. |
| Sign in a protected release job. | Validate manifest and assets with MakeAppx. Match Publisher exactly to the certificate subject. Use a [publicly trusted signer](https://learn.microsoft.com/en-us/windows/msix/package/sign-msix-package-guide), SHA-256 [matching the block map](https://learn.microsoft.com/en-us/windows/msix/package/sign-app-package-using-signtool) and an RFC 3161 SHA-256 timestamp. Verify the final bytes with `signtool verify /pa /v Mirelle.msix` and check signer and timestamp. Fail on warnings. Keep keys out of packages and guests. Test certificates belong only in separate lab images. |
| Freeze one release candidate. | Archive the source revision, lockfile and compiler versions, SBOM, license and advisory review, package size, SHA-256, signing evidence, manifest and fixture revision. Retest any repack or re-sign. Publish the hash through an authenticated release record. A digest stored beside an untrusted download cannot authenticate it. |
| Separate user state from user work. | Put nonsensitive preferences in `ApplicationData.Current.LocalFolder`. Use a private subtree of [LocalCacheFolder](https://learn.microsoft.com/en-us/uwp/api/windows.storage.applicationdata.localcachefolder) for snapshots and staging on the same volume. Windows excludes this location from backup and restore. Keep confirmed outputs outside package storage. |

For a different destination volume, test a private, opaque temporary sibling in the chosen parent. Keep a bounded per-user recovery index in a separate broker-only subtree of LocalCacheFolder. Record the minimum required parent locator, opaque staging name and file identities before writing document data. Remove each entry promptly after cleanup or publication. Verify same-volume rename and the resulting permissions with the installed package. Include any separately provisioned worker profile in the cleanup inventory.

**Release decision.** If crash and removal tests leave sensitive staging behind on another volume, restrict destinations to local NTFS on the package cache volume at launch. Explain the restriction before starting work and retest with that limit. Do not copy directly into a final path as a fallback.

## Clean-room setup

**QA owns the image.** Capture a patched, activated Windows installation before installing Mirelle, any previous package, developer tools, test certificates or QA agents. Keep default security controls and a correct clock. Record edition, build plus revision, user type, disk space, installed runtimes, App Installer version and policy. Check all users and provisioning at image creation. Create a standard local account with a writable, unsynced NTFS test folder. Restore the entire image for each independent run.

| Lane | Required coverage per release candidate |
| --- | --- |
| Oldest supported x64 build on a serviced edition, newest supported Home and Pro | Three independent offline restores per image. First use App Installer, then Windows PowerShell, then App Installer again. Run N01–N03 each time. Cover 100%, 150% and 200% scaling across runs. Repeat on one physical laptop from a clean image. |
| Managed Enterprise, standard user, non-ASCII profile, restricted folders | Run N01–N08 under permitted policy. Use a second image with non-admin installation blocked for N07. Include one installation from an actual browser download with its origin mark intact. |
| Instrumented clones of oldest and newest supported builds | N04–N15. Use synthetic documents exclusively. Enable networking on a controlled lab network for request attribution and keep another clone disconnected. Include a second local user and a second NTFS volume. |

Release engineering prepares read-only media mounted as `D:\MirelleQA` with `Mirelle.msix`, a host-verified `candidate.json` containing string fields `sha256`, `publisher` and `version`, and an `inputs` directory of synthetic files with documented expected results. Compare the media to the authenticated record on the host. Disconnect the guest **before** attaching the media. Use the same signed package as the connected test.

### N01 · Install with no prior state

Use the built-in 64-bit Windows PowerShell in the standard account. Run this preflight in both lanes. Keep the window open.

```powershell
$ErrorActionPreference = 'Stop'
$kit = 'D:\MirelleQA'
$name = 'Mirelle.Desktop'
$package = Join-Path $kit 'Mirelle.msix'
$expected = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $kit 'candidate.json') | ConvertFrom-Json
if (Get-AppxPackage -Name $name) { throw 'Restore a clean image' }
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $package).Hash -ne $expected.sha256) {
    throw 'Candidate hash mismatch'
}
$work = Join-Path $env:USERPROFILE 'Mirelle QA'
New-Item -ItemType Directory -Path $work | Out-Null
Copy-Item -LiteralPath (Join-Path $kit 'inputs') -Destination $work -Recurse
$inputs = Join-Path $work 'inputs'
$out = Join-Path $work 'outputs'
New-Item -ItemType Directory -Path $out | Out-Null
function Get-MirelleFixtureState {
    Get-ChildItem -LiteralPath $inputs -File -Recurse -Force | Sort-Object FullName |
        ForEach-Object { Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName } |
        Select-Object Path, Hash
}
$before = @(Get-MirelleFixtureState)
if ($before.Count -eq 0) { throw 'Empty fixture kit' }
```

In the graphical lane, double-click the MSIX, verify publisher and version, clear **Launch when ready** if offered and install. In the [PowerShell lane](https://learn.microsoft.com/en-us/windows/msix/desktop/powershell-msix-cmdlets) use only `Add-AppxPackage -Path $package -ErrorAction Stop`. Once the selected method finishes, check registration in the same PowerShell window.

```powershell
$app = @(Get-AppxPackage -Name $name)
if ($app.Count -ne 1 -or $app[0].Publisher -cne $expected.publisher -or
    $app[0].Version.ToString() -ne $expected.version -or
    $app[0].Architecture.ToString() -ne 'X64' -or $app[0].Status.ToString() -ne 'Ok') {
    throw 'Unexpected registration'
}
$app[0] | Select-Object PackageFamilyName, Version, Architecture, Status
```

**Pass** requires a single correct registration and Start entry, no UAC, trust import, runtime download, reboot or startup entry. A missing trust chain, blocked policy or unavailable App Installer is a distinct observed failure of that route. Keep its evidence. Use the other route only as a separate run. Preserve Windows security settings.

### N02 · First launch

Launch once from Start. Record activation to the first visible, responsive pose and first picker. Confirm one pet at the work-area edge, one tray icon and no prompts, persistent worker or stolen typing focus. In the instrumented clone verify no clipboard access or disk scanning. Activate again. Expect the existing instance's controls. Use the tray to choose files by keyboard, cancel and start the next test from Explorer. Record first-use latency separately from warm launches in the [benchmark plan](benchmarks.md).

### N03 · First real work, still offline

1. Drop the three labeled PDFs, arrange cover, report, appendix. Review 1 + 6 + 2 pages and save `packet.pdf` in the new outputs folder. Verify C, R1–R6, A1, A2 in order and check that **Open folder** opens the intended location. Repeat to the occupied name, cancel, and confirm the first packet is unchanged.
2. Split the packet after 1 and 7. Verify one new directory with exactly three PDFs of lengths 1, 6 and 2. Extract `1,8-9` into one file. Check for C, A1, A2. Structurally compress a known compressible text PDF and confirm a smaller validated copy.
3. Optimize a deliberately uncompressed transparent PNG and compress a high-quality rotated JPEG as a batch. Review the lossy change explicitly. Verify invisible RGB and alpha on the PNG, JPEG orientation and profile, byte savings, and the approved preview's file identity by digest in the instrumented lane.
4. Decline a malformed PDF. Cancel a long split before publication. Verify no partial result, then merge again successfully. Quit and launch manually. Verify Mirelle restores no previous names, draft, queued jobs or document history. Complete the input check below, reboot and confirm no login launch.

Before reboot, verify originals in the same PowerShell window. Compare outputs to the [independent fixture oracles](verification.md) on the QA host. Include an inventory check for extra files. Keep developer tools off the clean guest.

```powershell
if (Compare-Object -ReferenceObject $before -DifferenceObject @(Get-MirelleFixtureState) -Property Path,Hash) {
    throw 'An input changed'
}
```

## Additional release cases

Each case starts on a separate restored clone unless its steps specify an upgrade. Exercise faults at least once per indicated phase. Record the Windows deployment result independently of app behavior.

| ID | Action | Required observable result |
| --- | --- | --- |
| N04 | Trace the installed N03 workflows. Inspect shell, worker and qpdf tokens, job membership, loaded modules, IPC and actual staging ACLs. In a separate test build with the same isolation settings, try reading an unrelated private file, writing a source or final folder, and contacting a reachable lab endpoint. | Shell stays non-elevated. Worker and descendants stay in the job and AppContainer with no network capabilities. All prohibited probes fail. A control proves the endpoint was reachable. Real workflows load only intended dependencies. No production Mirelle process attempts network access. Distinguish Windows certificate or reputation checks by process. |
| N05 | On throwaway clones submit a corrupted signed package and a separate untrusted test-signed package directly to Windows deployment. Test a mismatched publisher during build validation. | Rejection before first launch, no usable registration or trust-store modification. Verify each failure reason. The preflight digest check alone cannot test Windows enforcement. |
| N06 | Exhaust guest disk with a lab quota, cancel setup, and power off a disposable VM during deployment in separate trials. Restore space or boot normally. | Windows settles to absent or one complete valid version. No half-working activation. A clean retry and N03 succeed. |
| N07 | Test below-minimum build, blocked non-admin package policy and absent App Installer on separate clones. Then on supported Windows try a denied destination and low space while saving. | Record the OS block or missing graphical handler. Document [policy prerequisites](https://learn.microsoft.com/en-us/windows/msix/group-policy-msix). On supported systems preserve the draft, offer a writable folder and leave inputs untouched. |
| N08 | Switch users, install independently in B, change preferences in B, restart Explorer in A and hide/show from the tray. | No registration or private state leaks from A to B. Each has its own settings and one tray icon after Explorer recovery. |
| N09 | Install the previous signed release, change preferences, save a packet, quit, apply the new higher version and repeat N03 in a fresh output folder. Include signing certificate rotation with the same publisher. | One family and Start entry. Preserve valid preferences and outputs. Migrate preferences once, reject invalid fields safely and resume no old draft. For the first release use a signed lower-version rehearsal build. |
| N10 | Attempt update during an open draft and during a split. Exercise normal close, user cancellation and an interrupted update. | Document close-first instructions. Allow OS refusal or deferral. If terminated, apply N14. No mixed worker versions, silent republishing or forced shutdown by Mirelle. The surviving complete version launches and processes a new job. |
| N11 | Attempt ordinary downgrade. Rehearse withdrawing a faulty release and installing the last known good code rebuilt with a higher version. | Ordinary downgrade blocked. Recovery build reads or safely defaults newer preferences and passes N03. Never force downgrade or erase user work. |
| N12 | With synthetic settings and outputs, run **Repair**, then separately **Reset** from Installed apps → Advanced options where available. Test reset through [Windows PowerShell](https://learn.microsoft.com/en-us/windows/msix/desktop/managing-your-msix-reset-and-repair) as well. | Repair retains preferences. Reset clears app data and restores defaults. Both preserve user files and allow N03. Record missing UI actions and document reinstall as recovery where necessary. |
| N13 | Start with N08's two registered users. Confirm a save inside package data is refused. Quit, uninstall through Settings as A, sign out and back in, then reinstall offline. Repeat separately with `Remove-AppxPackage` for the exact current-user package full name. | A loses registration, shortcuts, app data and tray entry. No worker or autostart survives. B still works. User files remain byte-identical. Reinstall starts with defaults. [Windows may retain staged package files](https://learn.microsoft.com/en-us/windows/msix/package/package-lifetime) while referenced. |
| N14 | Terminate during snapshot, encode, verification, immediately before rename and immediately after rename. Restart with an unrelated look-alike folder alongside staging. Separately remove or corrupt the recovery index on a disposable clone. | Only a complete published result can survive as output. Clean verified abandoned temporary data only. Preserve the look-alike folder. Without ownership evidence, report cleanup uncertainty and leave unrelated paths untouched. Never replay a job. A new job succeeds. |
| N15 | After a crash, reset or uninstall **without relaunching**. Inspect both NTFS volumes, worker profile, package-local data and access grants from the lab host. Repeat after an ordinary quit. | No private payload remnants on normal exit. Block release on exposed data or unexplained leftovers. MSIX cannot guarantee removal of arbitrary external staging. Apply the volume restriction above if necessary and prove blocked destinations create no staging. |

**Exit rule.** QA signs off each build and lane only after every required positive trial passes, each negative case fails safely for its intended reason, and no evidence is missing. Keep build hash, image ID, OS revision, case, elapsed times, before/after package identity, fixture manifest verdicts, sanitized deployment code, outcome and reproduction steps. Investigate failures with the local AppXDeployment-Server Operational log and activity ID. Restrict raw logs to the synthetic lab. Follow the [diagnostics policy](diagnostics.md) for exports. A package change restarts candidate qualification.

## N16 · Fresh developer environment, separate CI job

For each of `core` and `full`, start a separate blank Ubuntu 24.04 or Debian 13 x86-64 VM with the [setup prerequisites](../../README.md#codex-cloud-environment), a clean home, no restored Cargo, rustup or Mirelle cache, and the repository checked out. From its root run the following with the selected profile exported throughout.

```bash
export MIRELLE_PROFILE=full   # use core in the other job
bash setup.sh
bash maintenance.sh --check
bash scripts/cloud/check.sh
```

Record cold duration, disk growth, tool versions and probe results. Disconnect networking and run `bash maintenance.sh` then `bash maintenance.sh --check` to prove reuse. On a disposable clone simulate a missing cached tool, require the check to fail, reconnect and run `bash maintenance.sh --repair` followed by the full check. Also interrupt a cold installation and confirm a rerun recovers without a false ready stamp. Report any unavailable Wine, profiler or proof step explicitly. These jobs qualify the development cache and disposable probes. Windows qualification still requires N01–N15.
