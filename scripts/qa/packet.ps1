#requires -Version 5.1
using namespace System.Windows.Automation
<#
N03 UI Automation. Called by the installed and portable checks on a disposable, unlocked
standard-user guest with a verified test kit and synthetic fixtures.
No global keystrokes, clipboard, UI coordinates or external helpers.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][Alias('ShellId')][int]$ReaderProcessId,
    [Parameter(Mandatory)][string]$Inputs,
    [Parameter(Mandatory)][string]$Outputs,
    [ValidateSet('Exercise','Reopen')][string]$Support,
    [string]$PackageFullName,
    [string]$Executable,
    [switch]$BindingOnly,
    [switch]$Soak,
    [ValidateRange(30,600)][int]$IntervalSeconds = 600
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($BindingOnly) { return $ReaderProcessId }
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$picker = 'Choose local PDFs, PNGs or JPEGs'
$save = 'Choose a new name'
$folder = 'Choose a parent for the new folder'
$ids = @{
    Close = 102
    Detail = 148
    Log = 149
    Export = 150
    Clear = 151
    Back = 103
    Discard = 104
    Main = 105
    Sources = 108
    Up = 110
    Down = 111
    Add = 113
    Merge = 114
    Compress = 115
    Split = 116
    Extract = 117
    Optimize = 118
    Cuts = 119
    Cut = 120
    AddCut = 121
    Range = 123
    Quality = 124
    Consent = 127
    Repeat = 128
    Keep = 133
    Done = 138
    Change = 139
    Save = 140
    CompareList = 141
    Skipped = 147
    Destination = 153
}
$owned = [PropertyCondition]::new([AutomationElement]::ProcessIdProperty, $ReaderProcessId)
function Wait-MirelleElement {
    param([string]$What, [scriptblock]$Probe, [int]$Seconds = 65)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        if (!(Get-Process -Id $ReaderProcessId -ErrorAction SilentlyContinue)) { throw 'Mirelle exited.' }
        try {
            $match = & $Probe
            if ($null -ne $match -and $false -ne $match) { return $match }
        } catch [ElementNotAvailableException] {
            # The screen just changed. Read the live tree on the next pass.
        }
        Start-Sleep -Milliseconds 60
    } until ($clock.Elapsed.TotalSeconds -gt $Seconds)
    throw "Timed out waiting for $What. Preserve the guest for diagnosis."
}
function Get-MirelleTop {
    param([string]$Class, [string]$Title = '')
    $items = [AutomationElement]::RootElement.FindAll([TreeScope]::Children, $owned)
    foreach ($item in $items) {
        $info = $item.Current
        if ($info.ClassName -ceq $Class -and (!$Title -or $info.Name -ceq $Title) -and !$info.IsOffscreen) {
            return $item
        }
    }
}
function Find-MirelleChild {
    param([AutomationElement]$Parent, [string]$Number)
    if ($null -eq $Parent) { return }
    $condition = [PropertyCondition]::new([AutomationElement]::AutomationIdProperty, $Number)
    $Parent.FindFirst([TreeScope]::Descendants, $condition)
}
function Get-MirelleField {
    param([string]$Key, [switch]$Enabled)
    if (!$ids.ContainsKey($Key)) { throw "Unknown QA control $Key" }
    Wait-MirelleElement $Key {
        $paper = Get-MirelleTop 'Mirelle.Paper.v1'
        if ($null -ne $paper -and $paper.Current.IsEnabled) {
            $item = Find-MirelleChild $paper ([string]$ids[$Key])
            if ($null -ne $item -and (!$Enabled -or $item.Current.IsEnabled)) { $item }
        }
    }
}
function Invoke-MirelleElement {
    param([AutomationElement]$Element)
    if ($Element.Current.ProcessId -ne $ReaderProcessId -or !$Element.Current.IsEnabled) {
        throw 'Lost the intended UI Automation target.'
    }
    $Element.GetCurrentPattern([InvokePattern]::Pattern).Invoke()
}
function Invoke-MirelleButton {
    param([string]$Key)
    Invoke-MirelleElement (Get-MirelleField $Key -Enabled)
}
function Set-MirelleField {
    param([string]$Key, [string]$Text)
    $element = Get-MirelleField $Key -Enabled
    $element.GetCurrentPattern([ValuePattern]::Pattern).SetValue($Text)
}
function Get-MirelleValue {
    param([string]$Key)
    $element = Get-MirelleField $Key
    $element.GetCurrentPattern([ValuePattern]::Pattern).Current.Value
}
function Get-MirelleRows {
    param([string]$Key)
    $element = Get-MirelleField $Key
    $condition = [PropertyCondition]::new([AutomationElement]::ControlTypeProperty, [ControlType]::ListItem)
    $element.FindAll([TreeScope]::Children, $condition)
}
function Assert-MirelleRow {
    param([int]$Index, [string]$Name)
    $null = Wait-MirelleElement "row $Index" {
        $list = @(Get-MirelleRows 'Sources')
        $list.Count -gt $Index -and $list[$Index].Current.Name.Contains($Name)
    }
}
function Set-MirelleRow {
    param([int]$Index)
    $row = @(Get-MirelleRows 'Sources')[$Index]
    $row.GetCurrentPattern([SelectionItemPattern]::Pattern).Select()
}
function Set-MirellePicker {
    param([string]$Title, [string]$Path, [switch]$Cancel)
    $window = Wait-MirelleElement 'file dialog' { Get-MirelleTop '#32770' $Title }
    if (!$Cancel) {
        # Use the standard file name / folder combo, never the search box.
        $field = Wait-MirelleElement 'file name field' {
            $combo = Find-MirelleChild $window '1148'
            if ($null -ne $combo) {
                $edit = $combo.FindFirst([TreeScope]::Descendants,
                    [PropertyCondition]::new([AutomationElement]::ControlTypeProperty, [ControlType]::Edit))
                if ($null -ne $edit) { $edit } else { $combo }
            } else {
                $edit = Find-MirelleChild $window '1001'
                if ($null -ne $edit -and $edit.Current.ControlType -eq [ControlType]::Edit) { $edit }
            }
        }
        $pattern = $field.GetCurrentPattern([ValuePattern]::Pattern)
        $pattern.SetValue($Path)
        if ($pattern.Current.Value -cne $Path) { throw 'Dialog did not accept the complete path.' }
    }
    $button = if ($Cancel) { '2' } else { '1' }
    Invoke-MirelleElement (Wait-MirelleElement 'file dialog action' {
        $b = Find-MirelleChild $window $button
        if ($null -ne $b -and $b.Current.IsEnabled) { $b }
    })
    $null = Wait-MirelleElement 'dialog dismissal' { $null -eq (Get-MirelleTop '#32770' $Title) }
}
function Open-MirelleTestInput {
    param([string]$Leaf, [int]$Row = 0, [switch]$Reference)
    if ($Row -gt 0) {
        Invoke-MirelleButton 'Add'
    } elseif ($null -eq (Get-MirelleTop '#32770' $picker)) {
        $pet = Wait-MirelleElement 'reader' { Get-MirelleTop 'Mirelle.Archivist.v1' }
        if ($pet.Current.AutomationId -cne 'Mirelle.Choose') { throw 'Reader automation identity changed.' }
        Invoke-MirelleElement $pet
    }
    # The kit also carries a reference packet. Every operation following
    # Merge must reopen the file just published by this running instance.
    $base = if ($Leaf -ceq 'packet.pdf' -and !$Reference) { $Outputs } else { $Inputs }
    Set-MirellePicker $picker (Join-Path $base $Leaf)
    if ($Leaf -ne 'invalid.pdf') { Assert-MirelleRow $Row $Leaf }
}
function Set-MirelleConsent {
    if ((Get-MirelleField 'Main').Current.IsEnabled) { throw 'Missing loss warning.' }
    (Get-MirelleField 'Consent' -Enabled).GetCurrentPattern([TogglePattern]::Pattern).Toggle()
}
function Test-MirelleSave {
    param([string]$Leaf, [switch]$Directory, [switch]$Review)
    $target = Join-Path $Outputs $Leaf
    if (Test-Path -LiteralPath $target) { throw 'Output already exists.' }
    Invoke-MirelleButton 'Main'
    if ($Directory) {
        Set-MirellePicker $folder $Outputs
        if ((Get-MirelleValue 'Destination') -cne $target) { throw 'Unexpected folder destination.' }
        Invoke-MirelleButton 'Main'
    } else {
        Set-MirellePicker $save $target
    }
    if ($Review) {
        $null = Get-MirelleField 'Save' -Enabled
        if (Test-Path -LiteralPath $target) { throw 'A candidate escaped private review.' }
        if ((Get-MirelleValue 'Destination') -cne $target) { throw 'Unexpected review destination.' }
        Invoke-MirelleButton 'Save'
    }
    $null = Get-MirelleField 'Done' -Enabled
    if (!(Test-Path -LiteralPath $target) -or (Get-MirelleValue 'Destination') -cne $target) {
        throw 'Result is missing or differs from the approved destination.'
    }
    Invoke-MirelleButton 'Done'
    $null = Wait-MirelleElement 'idle' { $null -eq (Get-MirelleTop 'Mirelle.Paper.v1') }
    Write-Output "Saved and dismissed $Leaf"
}
if ($Support) {
    if ($Soak -or !$PackageFullName -or !$Executable) { throw 'Use the verified support lane.' }
    . (Join-Path $PSScriptRoot 'support.ps1')
    Invoke-MirelleSupport -Phase $Support
    return
}
if ($Soak) {
    . (Join-Path $PSScriptRoot 'resident.ps1')
    Invoke-MirelleEndurance -Root $Outputs -Seconds $IntervalSeconds -PidOfShell $ReaderProcessId
    return
}
if (@(Get-ChildItem -LiteralPath $Outputs -Force).Count) { throw 'Use a fresh output directory.' }
Open-MirelleTestInput 'appendix.pdf'
Open-MirelleTestInput 'report.pdf' 1
Open-MirelleTestInput 'cover.pdf' 2
Invoke-MirelleButton 'Merge'
Set-MirelleRow 2
Invoke-MirelleButton 'Up'
Assert-MirelleRow 1 'cover.pdf'
Invoke-MirelleButton 'Up'
Assert-MirelleRow 0 'cover.pdf'
Set-MirelleRow 1
Invoke-MirelleButton 'Down'
Assert-MirelleRow 2 'appendix.pdf'
Assert-MirelleRow 1 'report.pdf'
Invoke-MirelleButton 'Main'
Set-MirellePicker $save '' -Cancel
Assert-MirelleRow 0 'cover.pdf'
Test-MirelleSave 'packet.pdf'
$originalPacket = (Get-FileHash -LiteralPath (Join-Path $Outputs 'packet.pdf')).Hash
Open-MirelleTestInput 'packet.pdf'
Invoke-MirelleButton 'Split'
foreach ($cut in @('7','1')) {
    Set-MirelleField 'Cut' $cut
    Invoke-MirelleButton 'AddCut'
    $null = Wait-MirelleElement 'accepted cut' { (Get-MirelleValue 'Cut') -ceq '' }
}
if (@(Get-MirelleRows 'Cuts').Count -ne 3) { throw 'Split preview should contain three parts.' }
Test-MirelleSave 'packet-parts' -Directory
Open-MirelleTestInput 'packet.pdf'
Invoke-MirelleButton 'Extract'
Set-MirelleField 'Range' '9-1'
if ((Get-MirelleField 'Main').Current.IsEnabled) { throw 'Invalid range enabled save.' }
Set-MirelleField 'Range' '1,8-9'
Test-MirelleSave 'packet-extract.pdf'
Open-MirelleTestInput 'packet.pdf'
Invoke-MirelleButton 'Extract'
Set-MirelleField 'Range' '8-9,1,8'
$repeat = Get-MirelleField 'Repeat' -Enabled
if ((Get-MirelleField 'Main').Current.IsEnabled) { throw 'Repeat did not require approval.' }
$repeat.GetCurrentPattern([TogglePattern]::Pattern).Toggle()
Test-MirelleSave 'repeat.pdf'
Open-MirelleTestInput 'packet.pdf'
Invoke-MirelleButton 'Compress'
Test-MirelleSave 'packet-compressed.pdf' -Review
Open-MirelleTestInput 'ramp.png'
Open-MirelleTestInput 'arrow.jpg' 1
Invoke-MirelleButton 'Optimize'
if ((Get-MirelleValue 'Quality') -cne '85') { throw 'Unexpected quality.' }
Set-MirelleConsent
Test-MirelleSave 'Mirelle copies' -Directory -Review
Open-MirelleTestInput 'invalid.pdf'
if (@(Get-MirelleRows 'Skipped').Count -ne 1) { throw 'Invalid PDF was accepted.' }
Invoke-MirelleButton 'Back'
if ($originalPacket -ne (Get-FileHash -LiteralPath (Join-Path $Outputs 'packet.pdf')).Hash) {
    throw 'Packet changed after publication.'
}
Write-Output 'UI paths finished. Wait for the caller to finish verification before quitting from the tray.'
