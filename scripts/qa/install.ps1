#requires -Version 5.1
<#
Run in the standard user's 64-bit Windows PowerShell on a disposable clean
Windows 11 x64 image. Use an independently authenticated SHA-256, never
one copied from the same untrusted media. Only Install changes registration.
Preflight stages a new copy of the fixture kit. No trust policy is changed.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('Preflight','Install','Check','Launch','Fresh','Reboot','Warm','Packet','Soak','Support','Results','Removed')]
    [string]$Mode,
    [ValidateRange(30,600)][int]$IntervalSeconds = 600,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedPackageSha256,
    [string]$Kit = $PSScriptRoot,
    [string]$Work = (Join-Path $env:USERPROFILE 'Mirelle QA')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (![Environment]::Is64BitProcess -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64' -or
    [Environment]::OSVersion.Version.Build -lt 26100) {
    throw 'Use 64-bit Windows PowerShell on a supported Windows 11 x64 guest.'
}
$id = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = New-Object Security.Principal.WindowsPrincipal -ArgumentList $id
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Use the non-elevated standard test account.'
}
$name = 'Mirelle.Desktop'
$package = Join-Path $Kit 'Mirelle.msix'
$expected = Get-Content -LiteralPath (Join-Path $Kit 'candidate.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$hash = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash
if ($hash -ne $ExpectedPackageSha256 -or $hash -ne $expected.sha256 -or $expected.name -cne $name) {
    throw 'Candidate identity or hash mismatch.'
}
$signature = Get-AuthenticodeSignature -LiteralPath $package
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -cne $expected.publisher -or
    $null -eq $signature.TimeStamperCertificate) {
    throw 'Stop and record an offline signature, timestamp or trust failure.'
}
$inputDir = Join-Path $Work 'inputs'
$outputDir = Join-Path $Work 'outputs'
$before = Join-Path $Work 'before.json'
$results = Join-Path $Work 'results.json'
function Get-MirelleInventory {
    param([string]$Folder)
    $items = @(Get-ChildItem -LiteralPath $Folder -Recurse -Force | Sort-Object FullName)
    foreach ($item in $items) {
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Redirected QA item.' }
        $sha = $null
        if (!$item.PSIsContainer) { $sha = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash }
        [ordered]@{
            path = $item.FullName.Substring($Folder.Length)
            sha256 = $sha
            attributes = [int]$item.Attributes
            lastWriteUtc = $item.LastWriteTimeUtc.Ticks.ToString()
            permissions = (Get-Acl -LiteralPath $item.FullName).Sddl
        }
    }
}
function Assert-MirelleInventory {
    param([string]$Folder, [string]$Record)
    $prior = (Get-Content -LiteralPath $Record -Encoding UTF8 -Raw).Trim()
    $now = ConvertTo-Json -InputObject @(Get-MirelleInventory -Folder $Folder) -Depth 5 -Compress
    if ($prior -cne $now) { throw "Fixture or result inventory changed. See $Record" }
}
function Test-MirelleInstalled {
    $registrations = @(Get-AppxPackage -Name $name)
    if ($registrations.Count -ne 1) { throw 'Expected a single package for this account.' }
    $app = $registrations[0]
    if ($app.Publisher -cne $expected.publisher -or $app.Version.ToString() -ne $expected.version -or
        $app.Architecture.ToString() -ne 'X64' -or $app.Status.ToString() -ne 'Ok') {
        throw 'Unexpected package identity, version, architecture or deployment state.'
    }
    $entries = @(Get-StartApps | Where-Object { $_.AppID -like "$($app.PackageFamilyName)!*" })
    if ($entries.Count -ne 1 -or $entries[0].AppID -cne "$($app.PackageFamilyName)!Mirelle") {
        throw 'Missing or duplicate Start entry.'
    }
    $xml = Get-AppxPackageManifest -Package $app.PackageFullName
    if ($xml.SelectNodes("//*[local-name()='Extension']").Count -ne 0) { throw 'Unexpected extension.' }
    $app
}
function Assert-MirelleStopped {
    if (@(Get-Process -Name 'Mirelle','mirelle-worker' -ErrorAction SilentlyContinue).Count -ne 0) {
        throw 'Mirelle is running in the clean guest.'
    }
}
function Assert-MirelleAbsent {
    Assert-MirelleStopped
    if (@(Get-AppxPackage -Name $name).Count -ne 0) { throw 'Registration already present.' }
    if (@(Get-StartApps | Where-Object { $_.AppID -like 'Mirelle.Desktop_*!*' }).Count) {
        throw 'Unexpected Start entry.'
    }
}
if ($Mode -eq 'Preflight') {
    Assert-MirelleAbsent
    if (Test-Path -LiteralPath $Work) { throw 'Use a fresh, unused local NTFS test folder.' }
    $drive = New-Object System.IO.DriveInfo -ArgumentList ([IO.Path]::GetPathRoot($Work))
    if ($drive.DriveType -ne 'Fixed' -or $drive.DriveFormat -ne 'NTFS' -or
        $drive.Name -ne [IO.Path]::GetPathRoot($env:LOCALAPPDATA)) { throw 'Use local profile NTFS.' }
    New-Item -Path $Work -ItemType Directory | Out-Null
    New-Item -Path $outputDir -ItemType Directory | Out-Null
    Copy-Item -LiteralPath (Join-Path $Kit 'inputs') -Destination $inputDir -Recurse
    $meta = Get-Content -LiteralPath (Join-Path $inputDir 'manifest.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    foreach ($item in $meta.files.PSObject.Properties) {
        if ([IO.Path]::GetFileName($item.Name) -cne $item.Name -or
            (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $inputDir $item.Name)).Hash -ne $item.Value.sha256) {
            throw 'Fixture validation failed.'
        }
    }
    # Synthetic refusal fixture, recorded before any app interaction.
    [IO.File]::WriteAllText((Join-Path $inputDir 'invalid.pdf'), '%PDF-1.7 truncated', [Text.Encoding]::ASCII)
    ConvertTo-Json -InputObject @(Get-MirelleInventory -Folder $inputDir) -Depth 5 -Compress |
        Set-Content -LiteralPath $before -Encoding UTF8
    $os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    [ordered]@{ edition=$os.EditionID; build=$os.CurrentBuild; revision=$os.UBR; sha256=$hash;
        version=$expected.version; freeBytes=$drive.AvailableFreeSpace } | ConvertTo-Json |
        Set-Content -LiteralPath (Join-Path $Work 'host.json') -Encoding UTF8
    Write-Output 'Preflight passed for this account. Verify the clean machine snapshot separately.'
    return
}
Assert-MirelleInventory -Folder $inputDir -Record $before
if ($Mode -eq 'Fresh' -and (Test-Path -LiteralPath (Join-Path $Work 'already-used'))) {
    throw 'An earlier interactive run on this test image precludes a first-launch measurement.'
}
if ($Mode -eq 'Removed') {
    Assert-MirelleAbsent
    Assert-MirelleInventory -Folder $outputDir -Record $results
    Write-Output 'Registration removed. Saved copies and originals match their recorded inventories.'
    return
}
if ($Mode -eq 'Install') {
    Assert-MirelleAbsent
    Add-AppxPackage -Path $package -ErrorAction Stop
}
$found = Test-MirelleInstalled
$found | Select-Object PackageFamilyName, Version, Architecture, Status
if ($Mode -in 'Launch','Packet','Soak','Support' -and !(Test-Path -LiteralPath (Join-Path $Work 'startup'))) {
    $marker = Join-Path $Work 'already-used'
    if (!(Test-Path -LiteralPath $marker)) { New-Item -ItemType File -Path $marker | Out-Null }
}
if ($Mode -in 'Launch','Fresh','Reboot','Warm') {
    . (Join-Path $Kit 'startup.ps1')
    Invoke-MirelleStartup -Phase $Mode -Digest $hash -App $found -Root $Work -Sources $Kit
    Assert-MirelleInventory -Folder $inputDir -Record $before
}
if ($Mode -eq 'Support') {
    Assert-MirelleStopped
    $support = Join-Path $Work 'support'
    if (Test-Path -LiteralPath $support) { throw 'Use a fresh support test folder.' }
    New-Item -ItemType Directory -Path $support | Out-Null
    . (Join-Path $Kit 'startup.ps1')
    foreach ($phase in 'Exercise','Reopen') {
        Invoke-MirelleStartup -Phase Launch -Digest $hash -App $found -Root $Work -Sources $Kit
        $apps = @(Get-Process -Name Mirelle -ErrorAction SilentlyContinue)
        $path = Join-Path $found.InstallLocation 'Mirelle.exe'
        if ($apps.Count -ne 1 -or $apps[0].Path -ne $path) { throw 'Missing the verified app.' }
        $argsForTest = @{ ReaderProcessId=$apps[0].Id; Inputs=$inputDir; Outputs=$support; Support=$phase
            PackageFullName=$found.PackageFullName; Executable=$path }
        & (Join-Path $Kit 'packet.ps1') @argsForTest
        Assert-MirelleStopped
        Assert-MirelleInventory -Folder $inputDir -Record $before
        if ($phase -eq 'Exercise') { $exported = (Get-FileHash -LiteralPath (Join-Path $support 'review.jsonl')).Hash }
    }
    if ((Get-FileHash -LiteralPath (Join-Path $support 'review.jsonl')).Hash -ne $exported) {
        throw 'Export changed across sessions.'
    }
    Write-MirelleTrial (Join-Path $support 'verified.json') ([ordered]@{
        sha256=$hash; export_sha256=$exported; sessions=2; preview_equal=$true; relaunch_empty=$true })
}
if ($Mode -in 'Packet','Soak') {
    $apps = @(Get-Process -Name Mirelle -ErrorAction SilentlyContinue)
    if ($apps.Count -ne 1 -or $apps[0].Path -ne (Join-Path $found.InstallLocation 'Mirelle.exe')) {
        throw 'Launch the single verified candidate on the test desktop first.'
    }
    $params = @{ ReaderProcessId=$apps[0].Id; Inputs=$inputDir; Outputs=$outputDir }
    if ($Mode -eq 'Soak') {
        $params.Outputs = Join-Path $Work 'endurance'
        $params.IntervalSeconds = $IntervalSeconds
        $params.Soak = $true
    }
    & (Join-Path $Kit 'packet.ps1') @params
    Assert-MirelleInventory -Folder $inputDir -Record $before
}
if ($Mode -eq 'Results') {
    Assert-MirelleStopped
    if (@(Get-ChildItem -LiteralPath $outputDir -Recurse -File).Count -eq 0) { throw 'No workflow results.' }
    if (Test-Path -LiteralPath $results) {
        Assert-MirelleInventory -Folder $outputDir -Record $results
    } else {
        ConvertTo-Json -InputObject @(Get-MirelleInventory -Folder $outputDir) -Depth 5 -Compress |
            Set-Content -LiteralPath $results -Encoding UTF8
    }
    Write-Output 'Originals unchanged. Transfer only synthetic results to the independent QA host for comparison.'
}
