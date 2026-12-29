#requires -Version 5.1
<#
Native engineering gate for a disposable, interactive Windows 11 x64 developer
account. No elevation, package registration, firewall changes, or trust changes.
Use install.ps1 on a separate pristine guest to qualify the actual signed kit.
#>
[CmdletBinding()]
param(
    [string]$QpdfArchive,
    [string]$PerformanceCorpus,
    [switch]$Offline,
    [switch]$Extended,
    [switch]$Soak,
    [switch]$MeasureIdle,
    [switch]$MeasureSettled,
    [switch]$MeasurePresentation,
    [switch]$MeasureUi
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (![Environment]::Is64BitProcess -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64' -or
    [Environment]::OSVersion.Version.Build -lt 26100 -or ![Environment]::UserInteractive) {
    throw 'Use an interactive x64 Windows 11 24H2 or newer test account.'
}
$principal = New-Object Security.Principal.WindowsPrincipal -ArgumentList ([Security.Principal.WindowsIdentity]::GetCurrent())
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Open a non-elevated x64 MSVC developer shell.'
}
if (Get-Process -Name 'Mirelle','mirelle-worker' -ErrorAction SilentlyContinue) {
    throw 'Use a clean desktop without a running copy of Mirelle.'
}
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$run = Join-Path $root ('target\qa-' + [guid]::NewGuid().ToString('N'))
$evidence = Join-Path $run 'evidence'
$target = 'x86_64-pc-windows-msvc'
$release = Join-Path $run "$target\release"
$python = (Get-Command python.exe -CommandType Application).Source
$variables = @('PATH','CARGO_TARGET_DIR','CARGO_BUILD_TARGET','CARGO_NET_OFFLINE','MIRELLE_ART_DIR',
    'MIRELLE_PASTE_TEST','MIRELLE_FIELD_PAIR','MIRELLE_ATLAS_CACHE','MIRELLE_ATLAS_BENCH','MIRELLE_REGION_BENCH','MIRELLE_PROFILE_SET',
    'MIRELLE_PRESENTATION','MIRELLE_PRESENTATION_PLAYS','MIRELLE_DISPOSABLE_DESKTOP',
    'MIRELLE_PRESENTATION_ALL_SCALES','MIRELLE_RESULT_WINDOW',
    'MIRELLE_COVER_REPLAY','MIRELLE_X11_OBSERVER','MIRELLE_REPLAY_FULL_REDRAW','MIRELLE_REPLAY_NO_REPLY',
    'MIRELLE_SAMPLING_PAIRS','MIRELLE_SAMPLING_SEED',
    'MIRELLE_DIAGNOSTIC_TRIALS',
    'MIRELLE_RENDER','MIRELLE_PYTHON','MIRELLE_REQUIRE_NATIVE_WIC','MIRELLE_ISOLATION_PROBE',
    'MIRELLE_UI_CAPTURES','MIRELLE_TIMED_CLIPS','MIRELLE_UI_STRESS','MIRELLE_UI_NATIVE','MIRELLE_STARTUP','MIRELLE_DROP_TEST',
    'MIRELLE_STARTUP_EXE','MIRELLE_UI_KEYS','MIRELLE_SETTLED','MIRELLE_SETTLED_SECONDS','PROPTEST_CASES','PROPTEST_RNG_SEED')
$before = @{}
foreach ($k in $variables) { $before[$k] = [Environment]::GetEnvironmentVariable($k,'Process') }
function Invoke-MirelleGate {
    param([string]$Exe, [string[]]$Arguments, [string]$Name)
    Write-Host "Running $Name"
    & $Exe @Arguments | Tee-Object -FilePath (Join-Path $evidence "$Name.log")
    if ($LASTEXITCODE -ne 0) { throw "$Name failed with $LASTEXITCODE" }
}
if (!$QpdfArchive) {
    $QpdfArchive = Join-Path $root 'target\downloads\qpdf-12.4.4-msvc64.zip'
} else {
    $QpdfArchive = (Resolve-Path -LiteralPath $QpdfArchive).Path
}
if ($PerformanceCorpus) { $PerformanceCorpus = (Resolve-Path -LiteralPath $PerformanceCorpus).Path }
if ($Soak -and !$PerformanceCorpus) { throw 'Provide the --full synthetic corpus using -PerformanceCorpus for -Soak.' }
New-Item -ItemType Directory -Path $evidence | Out-Null
Write-Host "Evidence directory $evidence"
Push-Location -LiteralPath $root
try {
    & (Join-Path $PSScriptRoot 'test_support.ps1') | Tee-Object -FilePath (Join-Path $evidence 'support-schema.log')
    $env:CARGO_TARGET_DIR = $run
    $env:CARGO_BUILD_TARGET = $target
    if ($Offline) { $env:CARGO_NET_OFFLINE = 'true' }
    $env:MIRELLE_ART_DIR = Join-Path $run 'art'
    $env:MIRELLE_RENDER = '1'
    $env:MIRELLE_PYTHON = $python
    $env:MIRELLE_REQUIRE_NATIVE_WIC = '1'
    $env:PROPTEST_RNG_SEED = '41'
    $env:PROPTEST_CASES = if ($Extended) { '10000' } else { '512' }
    $env:MIRELLE_UI_NATIVE = '1'
    # Synthetic clipboard tests are opt-in on a throwaway display only.
    $env:MIRELLE_PASTE_TEST = $null
    $env:MIRELLE_FIELD_PAIR = $null
    $env:MIRELLE_ATLAS_CACHE = $null
    $env:MIRELLE_ATLAS_BENCH = $null
    $env:MIRELLE_REGION_BENCH = $null
    $env:MIRELLE_PROFILE_SET = $null
    $env:MIRELLE_RESULT_WINDOW = $null
    $env:MIRELLE_SAMPLING_PAIRS = $null
    $env:MIRELLE_SAMPLING_SEED = $null
    $env:MIRELLE_PRESENTATION = $null
    $env:MIRELLE_PRESENTATION_PLAYS = '100'
    $env:MIRELLE_PRESENTATION_ALL_SCALES = $null
    $env:MIRELLE_COVER_REPLAY = $null
    $env:MIRELLE_X11_OBSERVER = $null
    $env:MIRELLE_REPLAY_FULL_REDRAW = $null
    $env:MIRELLE_REPLAY_NO_REPLY = $null
    $env:MIRELLE_DISPOSABLE_DESKTOP = $null
    if ($MeasurePresentation) {
        $env:MIRELLE_PRESENTATION = Join-Path $evidence 'presentation'
        $env:MIRELLE_PRESENTATION_ALL_SCALES = '1'
        $env:MIRELLE_COVER_REPLAY = Join-Path $evidence 'replay'
        $env:MIRELLE_DISPOSABLE_DESKTOP = '1'
    }
    $env:MIRELLE_UI_CAPTURES = Join-Path $evidence 'controls'
    $env:MIRELLE_UI_STRESS = $null
    $env:MIRELLE_UI_KEYS = $null
    $env:MIRELLE_DROP_TEST = $null
    $env:MIRELLE_STARTUP = $null
    $env:MIRELLE_STARTUP_EXE = Join-Path $release 'Mirelle.exe'
    $env:MIRELLE_SETTLED = $null
    $env:MIRELLE_SETTLED_SECONDS = '600'
    if ($MeasureSettled) { $env:MIRELLE_SETTLED = Join-Path $evidence 'settled' }
    $env:MIRELLE_TIMED_CLIPS = $null
    $env:MIRELLE_DIAGNOSTIC_TRIALS = $null
    if ($MeasureUi) {
        $env:MIRELLE_DIAGNOSTIC_TRIALS = Join-Path $evidence 'logging'
        $env:MIRELLE_DROP_TEST = Join-Path $evidence 'drops'
        $env:MIRELLE_STARTUP = Join-Path $evidence 'startup'
        $env:MIRELLE_UI_STRESS = Join-Path $evidence 'ui'
        $env:MIRELLE_UI_KEYS = Join-Path $evidence 'keyboard'
        $env:MIRELLE_TIMED_CLIPS = Join-Path $evidence 'timing'
    }
    $env:MIRELLE_ISOLATION_PROBE = Join-Path $release 'examples\isolation_probe.exe'
    Invoke-MirelleGate $python @('-c','import PIL, pymupdf, numpy, scipy, psutil, sys; print(sys.version); sys.exit(int(sys.version_info < (3,11) or not __debug__))') 'dependencies'
    Invoke-MirelleGate 'rustc.exe' @('-Vv') 'rust'
    Invoke-MirelleGate $python @('-m','unittest','discover','-s','scripts\qa','-v') 'evidence-tests'
    Invoke-MirelleGate $python @('-m','unittest','discover','-s','scripts\pack','-v') 'packaging-tests'
    Invoke-MirelleGate 'cargo.exe' @('fmt','--all','--','--check') 'format'
    Invoke-MirelleGate 'cargo.exe' @('clippy','--workspace','--all-targets','--all-features','--locked','--','-D','warnings') 'clippy'
    Invoke-MirelleGate 'cargo.exe' @('build','--release','--locked','--workspace','--bins') 'build'
    Invoke-MirelleGate 'cargo.exe' @('build','--release','--locked','-p','mirelle-broker','--example','isolation_probe') 'probe'
    # Use the same verified runtime for the sandbox worker and the external oracle.
    $fetch = "import sys; from pathlib import Path; sys.path.insert(0,'scripts/pack'); from assemble import runtime; runtime(Path(sys.argv[1]),Path(sys.argv[2]),bool(int(sys.argv[3])))"
    Invoke-MirelleGate $python @('-c',$fetch,$QpdfArchive,$release,[string][int][bool]$Offline) 'runtime'
    $env:PATH = $release + ';' + $env:PATH
    Invoke-MirelleGate (Join-Path $release 'qpdf.exe') @('--version') 'qpdf'
    Invoke-MirelleGate 'cargo.exe' @('test','--release','--locked','-p','mirelle-broker','--lib','--','--ignored','i09_i10','--test-threads=1','--nocapture') 'worker-boundary'
    Invoke-MirelleGate 'cargo.exe' @('test','--release','--locked','-p','mirelle-broker','--lib','--','--ignored','i12_ntfs','--test-threads=1','--nocapture') 'publication'
    Invoke-MirelleGate 'cargo.exe' @('test','--release','--locked','--workspace','--','--test-threads=1','--nocapture') 'workspace'
    Invoke-MirelleGate 'cargo.exe' @('test','--release','--locked','-p','mirelle-broker','--lib','--features','lab-counters','--','lab::tests','--test-threads=1') 'counter-boundaries'
    $exclusions = @(& $python 'scripts\qa\selection.py')
    if ($LASTEXITCODE -ne 0) { throw 'Could not select desktop measurements.' }
    $controls = @('test','--release','--locked','-p','mirelle-desktop','--lib','--','--ignored','--test-threads=1','--nocapture')
    Invoke-MirelleGate 'cargo.exe' ($controls + $exclusions) 'controls'
    $auditOptions = @('scripts\qa\desktop.py',$evidence,'--native')
    if ($MeasureUi) { $auditOptions += '--ui' }
    if ($MeasureSettled) { $auditOptions += '--settled' }
    Invoke-MirelleGate $python $auditOptions 'desktop-evidence'
    if ($MeasurePresentation) {
        Invoke-MirelleGate $python @('scripts\qa\presentation.py',$env:MIRELLE_PRESENTATION,'--enforce','--all-scales') 'screen-evidence'
        Invoke-MirelleGate $python @('scripts\qa\replay.py',$env:MIRELLE_COVER_REPLAY,'--native') 'replay-evidence'
    }
    Invoke-MirelleGate 'cargo.exe' @('test','--release','--locked','-p','mirelle-desktop','--features','lab-trace','--lib','--','d10_etw_schema','--nocapture') 'lab-schema'
    $artOptions = @('scripts\qa\art.py',$env:MIRELLE_ART_DIR,'--scales')
    if ($MeasureUi) { $artOptions += @('--timings',(Join-Path $evidence 'renderer')) }
    Invoke-MirelleGate $python $artOptions 'art'
    if ($MeasureUi) {
        Invoke-MirelleGate $python @('scripts\qa\sampling.py',(Join-Path $evidence 'sampling')) 'image-sampling'
    }
    if ($MeasureIdle) {
        Invoke-MirelleGate $python @('scripts\qa\idle_suite.py',$env:MIRELLE_STARTUP_EXE,(Join-Path $evidence 'idle')) 'idle'
    }
    if ($Extended) {
        Invoke-MirelleGate 'cargo.exe' @('test','--release','--locked','-p','mirelle-worker','--bin','mirelle-worker','--','--ignored','--skip=b13_paired_','--nocapture') 'quality-sweep'
        foreach ($suite in 'cancel','exhaustive') {
            Invoke-MirelleGate 'cargo.exe' @('test','--release','--locked','-p','mirelle-worker','--test',$suite,'--','--ignored','--test-threads=1','--nocapture') $suite
        }
    }
    $budgets = @('scripts\qa\budgets.py','--native','--out',(Join-Path $evidence 'budgets.json'))
    if ($Extended) { $budgets += @('--cancel',(Join-Path $evidence 'cancel.log')) }
    if ($MeasureIdle) { $budgets += @('--idle',(Join-Path $evidence 'idle')) }
    if ($MeasureUi) { $budgets += @('--controls',$evidence) }
    if ($MeasureSettled) { $budgets += @('--settled',$env:MIRELLE_SETTLED) }
    if ($MeasurePresentation) { $budgets += @('--screen',$env:MIRELLE_PRESENTATION,'--replay',$env:MIRELLE_COVER_REPLAY) }
    if ($PerformanceCorpus) {
        Invoke-MirelleGate $python @('scripts\qa\paired.py',$PerformanceCorpus,(Join-Path $evidence 'paired'),'--runs','180') 'paired'
        $budgets += @('--regions',(Join-Path $evidence 'paired'))
        Invoke-MirelleGate $python @('scripts\qa\pans.py',$PerformanceCorpus,(Join-Path $evidence 'pans')) 'pans'
        $budgets += @('--pans',(Join-Path $evidence 'pans'))
        $sets = @('small 30 3','large 5 1','images 30 3','repeat 50 1','corpus 1 1')
        if ($Soak) { $sets += 'endurance 12 1' }
        foreach ($set in $sets) {
            $suite,$runs,$sessions = $set.Split(' ')
            $options = @('scripts\qa\measure.py',$PerformanceCorpus,(Join-Path $evidence $suite),'--suite',$suite,'--runs',$runs,'--sessions',$sessions)
            if ($suite -in @('small','large','images')) { $options += '--warmup' }
            Invoke-MirelleGate $python $options "bench-$suite"
            $budgets += @('--workloads',(Join-Path $evidence $suite))
        }
    }
    if ($budgets.Length -gt 4) {
        Invoke-MirelleGate $python $budgets 'budgets'
    }
    Write-Output 'Native engineering checks finished. Use separate clean guests for installation and the signed-package tests.'
}
finally {
    foreach ($k in $variables) { [Environment]::SetEnvironmentVariable($k,$before[$k],'Process') }
    Pop-Location
}
