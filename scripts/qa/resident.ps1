#requires -Version 5.1
<#
B16. Dot-sourced by packet.ps1 only after install.ps1 has verified the
signed candidate and its single running process. No setup or registration.
-PlanOnly prints an inert schedule that can be tested on either OS.
#>
[CmdletBinding()]
param([switch]$PlanOnly)

function Get-MirelleTrialPlan {
    $operations = @('merge','images','split','cancel')
    $files = @(1,2,3,0)
    for ($n=0; $n -lt 48; $n++) {
        [pscustomobject]@{ slot=$n; operation=$operations[$n%4]; files=$files[$n%4] }
    }
}

function Confirm-MirelleLabChoice {
    param([string]$Caption)
    $null = Get-MirelleField 'Keep' -Enabled
    $choice = Get-MirelleField 'Main' -Enabled
    if ($choice.Current.Name -cne $Caption) { throw 'Unexpected confirmation. Leaving the draft intact.' }
    Invoke-MirelleElement $choice
}

function Invoke-MirelleTrial {
    # The shared dialog helpers resolve $Outputs from this invocation.
    param([string]$Operation,[string]$Outputs)
    switch ($Operation) {
        'merge' {
            Open-MirelleTestInput 'cover.pdf'
            Open-MirelleTestInput 'report.pdf' 1
            Open-MirelleTestInput 'appendix.pdf' 2
            Invoke-MirelleButton 'Merge'
            Test-MirelleSave 'packet.pdf'
        }
        'images' {
            Open-MirelleTestInput 'ramp.png'
            Open-MirelleTestInput 'arrow.jpg' 1
            Invoke-MirelleButton 'Optimize'
            if ((Get-MirelleValue 'Quality') -cne '85') { throw 'Unexpected quality.' }
            Set-MirelleConsent
            Test-MirelleSave 'Mirelle copies' -Directory -Review
        }
        'split' {
            Open-MirelleTestInput 'packet.pdf' -Reference
            Invoke-MirelleButton 'Split'
            foreach ($cut in @('7','1')) {
                Set-MirelleField 'Cut' $cut
                Invoke-MirelleButton 'AddCut'
                $null = Wait-MirelleElement 'accepted cut' { (Get-MirelleValue 'Cut') -ceq '' }
            }
            if (@(Get-MirelleRows 'Cuts').Count -ne 3) { throw 'Unexpected cut inventory.' }
            Test-MirelleSave 'packet-parts' -Directory
        }
        'cancel' {
            # Stop at a deterministic point after validation and before Save.
            # B14 separately races cancellation against actual processing.
            Open-MirelleTestInput 'packet.pdf' -Reference
            Invoke-MirelleButton 'Compress'
            $cancelled = Join-Path $Outputs 'cancelled.pdf'
            Invoke-MirelleButton 'Main'
            Set-MirellePicker $save $cancelled
            $null = Get-MirelleField 'Save' -Enabled
            if ((Test-Path -LiteralPath $cancelled) -or
                    (Get-MirelleValue 'Destination') -cne $cancelled) {
                throw 'Unexpected result before approval.'
            }
            Invoke-MirelleButton 'Change'
            Confirm-MirelleLabChoice 'Change settings'
            Invoke-MirelleButton 'Discard'
            Confirm-MirelleLabChoice 'Discard all files'
            $null = Wait-MirelleElement 'idle' { $null -eq (Get-MirelleTop 'Mirelle.Paper.v1') }
        }
        default { throw 'Unknown trial.' }
    }
}

function Wait-MirelleClock {
    param([Diagnostics.Stopwatch]$Timer, [long]$UntilMs)
    while ($Timer.ElapsedMilliseconds -lt $UntilMs) {
        $remaining = $UntilMs - $Timer.ElapsedMilliseconds
        if ($remaining -gt 0) { Start-Sleep -Milliseconds ([int][Math]::Min([long]30000, $remaining)) }
    }
}

function Invoke-MirelleEndurance {
    param([string]$Root, [ValidateRange(30,600)][int]$Seconds, [int]$PidOfShell)
    if (Test-Path -LiteralPath $Root) { throw 'Use a new endurance folder.' }
    New-Item -ItemType Directory -Path $Root | Out-Null
    $plan = @(Get-MirelleTrialPlan)
    $process = Get-Process -Id $PidOfShell
    $started = $process.StartTime
    # Keep the same process object for the entire test. Do not reactivate a replacement.
    $interval = [long]$Seconds * 1000
    $output = Join-Path $Root 'resident.csv'
    $stream = [IO.File]::Open($output, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::Read)
    try {
        $csv = [IO.StreamWriter]::new($stream, [Text.Encoding]::ASCII)
        $csv.AutoFlush = $true
        $csv.WriteLine('slot,interval_s,operation,start_ms,finish_ms,sampled_ms,cpu_ticks,handles,threads,working_set,private_bytes,qpdf_loaded,system_wic_loaded,files')
        $timer = [Diagnostics.Stopwatch]::StartNew()
        foreach ($trial in $plan) {
            $slot = $trial.slot
            $folder = Join-Path $Root ('slot-{0:00}' -f $slot)
            $due = $interval * $slot
            $end = $due + $interval
            Wait-MirelleClock $timer $due
            $start = $timer.ElapsedMilliseconds
            if ($start -gt $due + 2000 -or $process.HasExited) { throw 'Missed a slot or lost the shell.' }
            New-Item -ItemType Directory -Path $folder | Out-Null
            Invoke-MirelleTrial -Operation $trial.operation -Outputs $folder
            $finish = $timer.ElapsedMilliseconds
            if ($finish -ge $end - 3000) { throw 'No settled interval left. Preserve the trace.' }
            Wait-MirelleClock $timer ($end - 2000)
            $process.Refresh()
            if ($process.HasExited -or $process.StartTime -ne $started -or
                    @(Get-Process -Name Mirelle -ErrorAction SilentlyContinue).Count -ne 1) {
                throw 'Shell identity or process count changed.'
            }
            if (@(Get-Process -Name mirelle-worker,qpdf -ErrorAction SilentlyContinue).Count) {
                throw 'A file process was present at rest.'
            }
            $items = @(Get-ChildItem -LiteralPath $folder -Recurse -Force)
            $count = @($items | Where-Object { !$_.PSIsContainer }).Count
            if ($count -ne $trial.files -or ($trial.files -eq 0 -and $items.Count -ne 0)) {
                throw 'Unexpected saved inventory.'
            }
            $names = @($process.Modules | ForEach-Object { $_.ModuleName })
            $engine = [int][bool]@($names | Where-Object { $_ -match '^qpdf.*\.dll$' }).Count
            $wic = [int]($names -contains 'WindowsCodecs.dll')
            $sampled = $timer.ElapsedMilliseconds
            $row = @($slot,$Seconds,$trial.operation,$start,$finish,$sampled,
                $process.TotalProcessorTime.Ticks,$process.HandleCount,$process.Threads.Count,
                $process.WorkingSet64,$process.PrivateMemorySize64,$engine,$wic,$count)
            $csv.WriteLine(($row -join ','))
            if ($sampled -ge $end -or $engine -or !$names.Count) { throw 'Overrun or invalid module inventory.' }
        }
        Wait-MirelleClock $timer ($interval * $plan.Count)
        if ($process.HasExited) { throw 'Shell exited before the final observation.' }
        [ordered]@{ slots=$plan.Count; interval_s=$Seconds; elapsed_ms=$timer.ElapsedMilliseconds;
                    complete=$true } | ConvertTo-Json |
            Set-Content -LiteralPath (Join-Path $Root 'end.json') -Encoding UTF8
    }
    finally {
        if (Get-Variable -Name csv -Scope Local -ErrorAction SilentlyContinue) { $csv.Dispose() }
        $stream.Dispose()
        $process.Dispose()
    }
    Write-Output 'Verify the complete endurance tree on the independent QA host. Keep the shell running for idle checks.'
}

if ($PlanOnly) { @(Get-MirelleTrialPlan) | ConvertTo-Json }
