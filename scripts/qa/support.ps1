#requires -Version 5.1
using namespace System.Windows.Automation
# UX18, D01, D05 and D06. Dot-sourced only after the kit verifies the exact
# installed package. The text checker can also be exercised without Windows.

function Assert-MirellePreview {
    param([string]$Preview, [ValidateSet('Empty','Enabled','Detailed','Codes','ClearedCodes')][string]$State)
    $detail = if ($State -in 'Enabled','Detailed','ClearedCodes') { 'true' } else { 'false' }
    $header = '{"v":1,"build":"0.1.1","detailed":' + $detail + ',"dropped":0}'
    $code = '{"code":"CODEC_FAILED","count":1}'
    $start = $header + "`n"
    if ($State -in 'Detailed','Codes','ClearedCodes') { $start += $code + "`n" }
    if ($State -ne 'Detailed') {
        if (![string]::Equals($Preview,$start,[StringComparison]::Ordinal)) { throw 'Unexpected log header, count or detail history.' }
        return
    }
    # The intake completed. Its only item was skipped by the PDF reader.
    $first = '{"v":1,"seq":1,"attempt":1,"event":"intake.end","op":"none","result":"ok","code":"OK","elapsed":"'
    $second = '{"v":1,"seq":2,"attempt":1,"event":"inspect.end","op":"none","result":"error","code":"CODEC_FAILED","elapsed":"na"}'
    $pattern = '\A' + [regex]::Escape($start + $first) + '(lt100ms|100ms-1s|1s-10s|10s-plus)' +
        [regex]::Escape('"}' + "`n" + $second + "`n") + '\z'
    if ($Preview -cnotmatch $pattern) { throw 'Unexpected log schema, private content or event order.' }
}

function Get-MirellePreview {
    $element = Get-MirelleField 'Log'
    $pattern = $null
    if ($element.TryGetCurrentPattern([ValuePattern]::Pattern, [ref]$pattern)) {
        $value = $pattern.Current.Value
    } else {
        $value = $element.GetCurrentPattern([TextPattern]::Pattern).DocumentRange.GetText(-1)
    }
    # The Windows EDIT shows CRLF. The log and the file use LF.
    $value.Replace("`r`n","`n").Replace("`r","`n")
}

function Open-MirelleSupport {
    if ($null -ne (Get-MirelleTop 'Mirelle.Paper.v1')) { throw 'Reader was not idle.' }
    [MirelleLab.Activation]::Support($ReaderProcessId,$PackageFullName,$Executable,$false)
    $entry = Wait-MirelleElement 'Diagnostics menu item' {
        $menu = Get-MirelleTop '#32768'
        if ($null -ne $menu) {
            $title = 'Diagnostics' + [char]0x2026
            $item = $menu.FindFirst([TreeScope]::Descendants,
                [PropertyCondition]::new([AutomationElement]::NameProperty,$title))
            if ($null -ne $item -and $item.Current.ControlType -eq [ControlType]::MenuItem) { $item }
        }
    }
    Invoke-MirelleElement $entry
    $null = Get-MirelleField 'Detail' -Enabled
}

function Close-MirelleSupport {
    Invoke-MirelleButton 'Close'
    $null = Wait-MirelleElement 'closed paper' { $null -eq (Get-MirelleTop 'Mirelle.Paper.v1') }
}

function Set-MirelleDetail {
    param([bool]$On)
    $expected = if ($On) { [ToggleState]::On } else { [ToggleState]::Off }
    $check = (Get-MirelleField 'Detail' -Enabled).GetCurrentPattern([TogglePattern]::Pattern)
    if ($check.Current.ToggleState -eq $expected) { throw 'Incorrect initial detail choice.' }
    $check.Toggle()
    $null = Wait-MirelleElement 'detail setting' {
        (Get-MirelleField 'Detail' -Enabled).GetCurrentPattern([TogglePattern]::Pattern).Current.ToggleState -eq $expected
    }
}

function Assert-MirelleExport {
    param([string]$Path, [string]$Preview)
    $expected = [Text.Encoding]::UTF8.GetBytes($Preview)
    $actual = [IO.File]::ReadAllBytes($Path)
    if ([Convert]::ToBase64String($actual) -cne [Convert]::ToBase64String($expected)) {
        throw 'Export differs from the reviewed UTF-8 bytes.'
    }
}

function Invoke-MirelleSupport {
    param([ValidateSet('Exercise','Reopen')][string]$Phase)
    $export = Join-Path $Outputs 'review.jsonl'
    Open-MirelleSupport
    Assert-MirellePreview (Get-MirellePreview) Empty
    if ((Get-MirelleField 'Detail').GetCurrentPattern([TogglePattern]::Pattern).Current.ToggleState -ne [ToggleState]::Off) {
        throw 'Detail must start off on each launch.'
    }
    if ($Phase -eq 'Exercise') {
        if (@(Get-ChildItem -LiteralPath $Outputs -Force).Count) { throw 'Support folder is not empty.' }
        Set-MirelleDetail $true
        Assert-MirellePreview (Get-MirellePreview) Enabled
        Close-MirelleSupport
        Open-MirelleTestInput 'invalid.pdf'
        if (@(Get-MirelleRows 'Skipped').Count -ne 1) { throw 'Expected the truncated test PDF to be skipped.' }
        Invoke-MirelleButton 'Back'
        $null = Wait-MirelleElement 'idle after refusal' { $null -eq (Get-MirelleTop 'Mirelle.Paper.v1') }
        Open-MirelleSupport
        $before = Get-MirellePreview
        Assert-MirellePreview $before Detailed
        Invoke-MirelleButton 'Export'
        Set-MirellePicker $save '' -Cancel
        if ((Get-MirellePreview) -cne $before -or @(Get-ChildItem -LiteralPath $Outputs -Force).Count) {
            throw 'Cancelling changed the reviewed data or created an output.'
        }
        Invoke-MirelleButton 'Export'
        Set-MirellePicker $save $export
        $null = Get-MirelleField 'Export' -Enabled
        $null = Wait-MirelleElement 'diagnostic file' { Test-Path -LiteralPath $export -PathType Leaf }
        Assert-MirelleExport $export $before
        Invoke-MirelleButton 'Clear'
        $keep = Get-MirelleField 'Keep' -Enabled
        if ($keep.Current.Name -cne 'Keep diagnostics') { throw 'Missing safe confirmation.' }
        Invoke-MirelleElement $keep
        if ((Get-MirellePreview) -cne $before) { throw 'Keep discarded the log.' }
        Set-MirelleDetail $false
        Assert-MirellePreview (Get-MirellePreview) Codes
        Set-MirelleDetail $true
        Assert-MirellePreview (Get-MirellePreview) ClearedCodes
        Invoke-MirelleButton 'Clear'
        $keep = Get-MirelleField 'Keep' -Enabled
        $clear = Get-MirelleField 'Main' -Enabled
        if ($keep.Current.Name -cne 'Keep diagnostics' -or $clear.Current.Name -cne 'Clear') {
            throw 'Unexpected confirmation. No action taken.'
        }
        Invoke-MirelleElement $clear
        Assert-MirellePreview (Get-MirellePreview) Enabled
        Assert-MirelleExport $export $before
        Close-MirelleSupport
        Open-MirelleSupport
        Assert-MirellePreview (Get-MirellePreview) Enabled
    }
    Close-MirelleSupport
    [MirelleLab.Activation]::Support($ReaderProcessId,$PackageFullName,$Executable,$true)
}
