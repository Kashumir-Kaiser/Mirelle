#requires -Version 5.1
# Pure checks for the installed diagnostics test. No application or desktop needed.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'support.ps1')
$header = '{"v":1,"build":"0.1.0","detailed":false,"dropped":0}' + "`n"
$enabled = $header.Replace('false','true')
$code = '{"code":"CODEC_FAILED","count":1}' + "`n"
$intake = '{"v":1,"seq":1,"attempt":1,"event":"intake.end","op":"none","result":"ok","code":"OK","elapsed":"lt100ms"}' + "`n"
$errorRow = '{"v":1,"seq":2,"attempt":1,"event":"inspect.end","op":"none","result":"error","code":"CODEC_FAILED","elapsed":"na"}' + "`n"
$value = $enabled + $code + $intake + $errorRow
Assert-MirellePreview $header Empty
Assert-MirellePreview $enabled Enabled
Assert-MirellePreview ($header + $code) Codes
Assert-MirellePreview ($enabled + $code) ClearedCodes
foreach ($duration in 'lt100ms','100ms-1s','1s-10s','10s-plus') {
    Assert-MirellePreview ($value.Replace('lt100ms',$duration)) Detailed
}
function Assert-MirelleRejection {
    param([scriptblock]$Probe)
    $rejected = $false
    try { & $Probe }
    catch { $rejected = $true }
    if (!$rejected) { throw 'A negative control unexpectedly passed.' }
}
$bad = @(
    ($value + $errorRow),
    ($value.Trim()),
    ($value.Replace('lt100ms','216ms')),
    ($value.Replace('intake.end','inspect.end')),
    ($value.Replace('OK','private.pdf')),
    ($value.Replace('"seq":2','"seq":1')),
    ($value.Replace('"count":1','"count":2')),
    ($value.Replace('"attempt":1','"attempt":-1')),
    ($value.Replace('"op":"none"','"op":"none","path":"private.pdf"')),
    ($value.Replace('CODEC_FAILED','ART')),
    ($value.Replace('true','false'))
)
foreach ($sample in $bad) { Assert-MirelleRejection { Assert-MirellePreview $sample Detailed } }
Assert-MirelleRejection { Assert-MirellePreview $value Empty }
Assert-MirelleRejection { Assert-MirellePreview ($enabled + $code) Codes }
Assert-MirelleRejection { Assert-MirellePreview ($header + [char]0) Empty }
$testFile = [IO.Path]::GetTempFileName()
try {
    [IO.File]::WriteAllBytes($testFile, [Text.Encoding]::UTF8.GetBytes($value))
    Assert-MirelleExport $testFile $value
    Assert-MirelleRejection { Assert-MirelleExport $testFile ($value + "`n") }
    [IO.File]::WriteAllBytes($testFile, [Text.Encoding]::Unicode.GetBytes($value))
    Assert-MirelleRejection { Assert-MirelleExport $testFile $value }
}
finally { [IO.File]::Delete($testFile) }
Write-Output 'Support schema, malformed records and exact UTF-8 comparisons passed.'
