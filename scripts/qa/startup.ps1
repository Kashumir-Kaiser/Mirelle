#requires -Version 5.1
# Dot-sourced after install.ps1 verifies the signed candidate. Timing starts
# in the observer immediately before each call to Explorer. This script
# never requests a reboot or stops an existing application.
function Write-MirelleTrial {
    param([string]$Path,[object]$Record)
    $text = ConvertTo-Json -InputObject $Record -Depth 5 -Compress
    $bytes = [Text.Encoding]::UTF8.GetBytes($text)
    $stream = [IO.File]::Open($Path, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
    try { $stream.Write($bytes, 0, $bytes.Length) }
    finally { $stream.Dispose() }
}

function Get-MirelleBoot {
    $time = (Get-CimInstance -ClassName Win32_OperatingSystem -Property LastBootUpTime).LastBootUpTime
    if ($null -eq $time) { throw 'Cannot identify the boot session.' }
    $time.ToUniversalTime().ToString('yyyyMMddHHmmss',[Globalization.CultureInfo]::InvariantCulture)
}

function Invoke-MirelleStartup {
    param(
        [ValidateSet('Launch','Fresh','Reboot','Warm')][string]$Phase,
        [string]$Digest, [object]$App, [string]$Root, [string]$Sources
    )
    Assert-MirelleStopped
    $Phase = ([Globalization.CultureInfo]::InvariantCulture.TextInfo).ToTitleCase($Phase.ToLowerInvariant())
    $executable = Join-Path $App.InstallLocation 'Mirelle.exe'
    $folder = Join-Path $Root 'startup'
    $ticket = Join-Path $folder 'fresh.json'
    $boot = Get-MirelleBoot
    $series = @()
    $first = $last = 1
    $keep = $Phase -in 'Fresh','Launch'
    if ($Phase -ne 'Launch') {
        if ($Phase -eq 'Fresh') {
            if (Test-Path -LiteralPath $folder) { throw 'This image already has startup evidence.' }
            New-Item -Path $folder -ItemType Directory | Out-Null
            $target = $ticket
        }
        else {
            $fresh = Get-Content -LiteralPath $ticket -Raw -Encoding UTF8 | ConvertFrom-Json
            if ($fresh.sha256 -ne $Digest -or $fresh.phase -ne 'Fresh') {
                throw 'Collect the first launch of the same verified package first.'
            }
            if ($Phase -eq 'Reboot') {
                if ($boot -eq $fresh.boot) { throw 'Restart Windows after the clean launch first.' }
                $existing = @(Get-ChildItem -LiteralPath $folder -File -Filter 'boot-*.json')
                if ($existing.Count -ge 10) { throw 'Ten post-reboot records already exist.' }
                $first = $last = 1 + $existing.Count
                $target = Join-Path $folder "boot-$boot.json"
            }
            else {
                $first = 0
                $last = 50
                $target = Join-Path $folder 'warm.json'
            }
        }
        if (Test-Path -LiteralPath $target) { throw 'Already recorded. Preserve the original evidence.' }
        # A failed trial remains visible to the auditor even if no app window appears.
        Write-MirelleTrial "$target.started" ([ordered]@{ sha256=$Digest; boot=$boot; phase=$Phase })
    }
    if (!('MirelleLab.Activation' -as [type])) { Add-Type -Path (Join-Path $Sources 'activation.cs') }
    for ($i=$first; $i -le $last; $i++) {
        Assert-MirelleStopped
        $sample = [MirelleLab.Activation]::Run($App.PackageFamilyName, $App.PackageFullName,
            $executable, (($i % 2) -eq 0), $keep)
        $series += [ordered]@{ iteration=$i; route=$sample.route; reader_us=$sample.reader_us;
                               tray_us=$sample.tray_us; picker_us=$sample.picker_us }
        if (!$keep) { Assert-MirelleStopped }
    }
    if ($keep) {
        $again = @(Get-Process -Name Mirelle -ErrorAction SilentlyContinue)
        if ($again.Count -ne 1 -or $again[0].Path -ne $executable -or
            @(Get-Process -Name mirelle-worker -ErrorAction SilentlyContinue).Count -ne 0) {
            throw 'Failed the single-reader or idle worker check.'
        }
    }
    $record = [ordered]@{ sha256=$Digest; boot=$boot; phase=$Phase; trials=$series }
    if ($Phase -ne 'Launch') { Write-MirelleTrial $target $record }
    foreach ($item in $series) { [pscustomobject]$item }
}
