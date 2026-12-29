#requires -Version 5.1
# Extract a trusted QA kit on a clean, interactive Windows 11 test desktop.
# Inventory-only mode works without Windows and never runs a candidate.
[CmdletBinding()]
param([switch]$InventoryOnly)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$tree = Join-Path $PSScriptRoot 'Mirelle-0.1.0-win64'
$inputs = Join-Path $PSScriptRoot 'Inputs'
function Assert-MirellePortableInventory {
    $expected = @(Get-Content -LiteralPath (Join-Path $PSScriptRoot 'inventory.json') -Raw | ConvertFrom-Json)
    $files = @()
    foreach ($folder in @($tree, $inputs)) {
        if ((Get-Item -LiteralPath $folder -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw 'Unexpected redirected folder.'
        }
        foreach ($item in Get-ChildItem -LiteralPath $folder -Recurse -Force) {
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unexpected redirection.' }
            if (!$item.PSIsContainer) { $files += $item }
        }
    }
    foreach ($name in @('activation.cs','packet.ps1')) {
        $files += Get-Item -LiteralPath (Join-Path $PSScriptRoot $name)
    }
    if ($files.Count -ne $expected.Count -or $files.Count -ne 32) { throw 'Incomplete test kit.' }
    foreach ($file in $files) {
        $relative = $file.FullName.Substring($PSScriptRoot.Length + 1).Replace('\','/')
        $entry = @($expected | Where-Object { $_.path -ceq $relative })
        if ($entry.Count -ne 1 -or (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash -ne $entry[0].sha256) {
            throw 'Different test kit contents.'
        }
    }
}
Assert-MirellePortableInventory
if ($InventoryOnly) {
    # Bind the real script parameters without launching Mirelle or loading UI Automation.
    $bound = & (Join-Path $PSScriptRoot 'packet.ps1') -ReaderProcessId $PID -Inputs $inputs -Outputs $tree -BindingOnly
    if ($bound -ne $PID) { throw 'Incorrect reader process binding.' }
    Write-Output 'Verified portable contents, fixtures and workflow binding.'
    return
}
if ([Environment]::OSVersion.Version.Build -lt 26100 -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64' -or
    ![Environment]::Is64BitProcess -or ![Environment]::UserInteractive) { throw 'Use interactive Windows 11 24H2 x64 or later.' }
$principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Use a standard user.' }
$drive = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($tree))
if ($drive.DriveType -ne 'Fixed' -or $drive.DriveFormat -ne 'NTFS' -or
    $drive.Name -ne [IO.Path]::GetPathRoot($env:LOCALAPPDATA)) { throw 'Use local profile NTFS.' }
if ((Get-Process -Name 'Mirelle','mirelle-worker' -ErrorAction SilentlyContinue) -or
    (Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA 'Mirelle')) -or
    (Get-AppxPackage -Name Mirelle.Desktop)) { throw 'Use a clean test account.' }
$results = Join-Path $PSScriptRoot 'Results'
New-Item -ItemType Directory -Path $results | Out-Null
$out = Join-Path $results 'Output'
New-Item -ItemType Directory -Path $out | Out-Null
Add-Type -Path (Join-Path $PSScriptRoot 'activation.cs')
$exe = Join-Path $tree 'Mirelle.exe'
$rows = @()
for ($i=0; $i -le 50; $i++) {
    $trial = [MirelleLab.Activation]::Portable($exe, ($i % 2 -eq 1), ($i -eq 50))
    $record = [pscustomobject]@{iteration=$i; route=$trial.route; reader_us=$trial.reader_us
        tray_us=$trial.tray_us; picker_us=$trial.picker_us}
    $record | Export-Csv -LiteralPath (Join-Path $results 'startup.csv') -Append -NoTypeInformation
    $rows += $record
}
$warm = @($rows[1..50] | Sort-Object picker_us)
Write-Output "First picker $($rows[0].picker_us) us. Warm p95 $($warm[47].picker_us) us."
$apps = @(Get-Process -Name Mirelle)
if ($apps.Count -ne 1 -or $apps[0].Path -ne $exe) { throw 'Unexpected running application.' }
& (Join-Path $PSScriptRoot 'packet.ps1') -ReaderProcessId $apps[0].Id -Inputs $inputs -Outputs $out
Assert-MirellePortableInventory
if ($rows[0].picker_us -gt 2000000 -or $warm[47].picker_us -gt 500000) { throw 'B01 time limit exceeded.' }
# Emit the completion record only after both the UI workflow and timing gate.
$completion = [ordered]@{
    version = 1
    windows_build = [Environment]::OSVersion.Version.Build
    inventory = (Get-FileHash -LiteralPath (Join-Path $PSScriptRoot 'inventory.json') -Algorithm SHA256).Hash
    driver = (Get-FileHash -LiteralPath $PSCommandPath -Algorithm SHA256).Hash
    timings = (Get-FileHash -LiteralPath (Join-Path $results 'startup.csv') -Algorithm SHA256).Hash
}
$completion | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $results 'complete.json') -Encoding ASCII
Write-Output 'Portable UI checks finished. Keep the entire Results folder for independent verification.'
