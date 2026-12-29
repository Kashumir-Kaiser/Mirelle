#requires -Version 5.1
<#
  Package on the Windows x64 build host with the Windows 11 SDK on PATH.
  Signing is opt-in and uses a code-signing certificate in CurrentUser\My.
  No private keys are read into this script or copied to the test kit.
#>
[CmdletBinding()]
param(
    [string]$CertificateThumbprint,
    [uri]$TimestampUrl,
    [string]$QpdfArchive,
    [string]$PackageVersion,
    [switch]$Offline,
    [string]$Out = 'dist'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
function Invoke-MirelleProgram {
    param([string]$Exe, [string[]]$Arguments)
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Exe returned $LASTEXITCODE" }
}
Push-Location -LiteralPath $root
try {
    $argsForPython = @('scripts\pack\assemble.py','--out',$Out,'--target','x86_64-pc-windows-msvc')
    if ($QpdfArchive) { $argsForPython += @('--qpdf',$QpdfArchive) }
    if ($PackageVersion) { $argsForPython += @('--version',$PackageVersion) }
    if ($Offline) { $argsForPython += '--offline' }
    if ($CertificateThumbprint) {
        if ($CertificateThumbprint -notmatch '^[0-9a-f]{40}$' -or !$TimestampUrl -or
            !$TimestampUrl.IsAbsoluteUri -or $TimestampUrl.Scheme -notin @('http','https')) {
            throw 'Supply the SHA-1 certificate identifier and a trusted RFC 3161 timestamp service.'
        }
        $cert = Get-Item -LiteralPath "Cert:\CurrentUser\My\$CertificateThumbprint"
        $usage = @($cert.Extensions | Where-Object { $_.Oid.Value -eq '2.5.29.37' } |
            ForEach-Object { $_.EnhancedKeyUsages | ForEach-Object { $_.Value } })
        if (!$cert.HasPrivateKey -or !$cert.Verify() -or '1.3.6.1.5.5.7.3.3' -notin $usage) {
            throw 'A trusted, current code-signing certificate with a private key is required.'
        }
        $argsForPython += @('--publisher',$cert.Subject)
    }
    Invoke-MirelleProgram -Exe python.exe -Arguments $argsForPython
    $folder = (Resolve-Path -LiteralPath $Out).Path
    $layout = Join-Path $folder 'layout'
    $scratch = Join-Path $folder ('pack-' + [guid]::NewGuid().ToString('N'))
    New-Item -Path $scratch -ItemType Directory | Out-Null
    $package = Join-Path $scratch 'Mirelle.msix'
    Invoke-MirelleProgram -Exe MakeAppx.exe -Arguments @('pack','/d',$layout,'/p',$package,'/h','SHA256')
    $check = @('scripts\pack\check.py','--out',$folder,'--msix',$package)
    if ($PackageVersion) { $check += @('--version',$PackageVersion) }
    if ($CertificateThumbprint) { $check += @('--publisher',$cert.Subject) }
    # Do not sign an unexpected payload, manifest or publisher.
    Invoke-MirelleProgram -Exe python.exe -Arguments $check
    if (!$CertificateThumbprint) {
        Write-Output "Unsigned development package at $package"
        return
    }
    Invoke-MirelleProgram -Exe signtool.exe -Arguments @(
        'sign','/v','/fd','SHA256','/sha1',$CertificateThumbprint,
        '/tr',$TimestampUrl.AbsoluteUri,'/td','SHA256',$package)
    Invoke-MirelleProgram -Exe python.exe -Arguments ($check + '--signed')
    Invoke-MirelleProgram -Exe signtool.exe -Arguments @('verify','/pa','/all','/tw','/v',$package)
    $signature = Get-AuthenticodeSignature -LiteralPath $package
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $CertificateThumbprint -or
        $null -eq $signature.TimeStamperCertificate) {
        throw 'Verify the MSIX signature and timestamp before making a test kit.'
    }
    [xml]$manifest = Get-Content -LiteralPath (Join-Path $layout 'AppxManifest.xml') -Raw -Encoding UTF8
    $candidate = [ordered]@{
        sha256 = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash
        publisher = $cert.Subject
        version = $manifest.Package.Identity.Version
        name = $manifest.Package.Identity.Name
        architecture = 'x64'
    }
    $candidate | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $scratch 'candidate.json') -Encoding UTF8
    Copy-Item -LiteralPath 'tests\fixtures\reference' -Destination (Join-Path $scratch 'inputs') -Recurse
    Copy-Item -LiteralPath 'scripts\qa\install.ps1','scripts\qa\packet.ps1','scripts\qa\support.ps1','scripts\qa\resident.ps1','scripts\qa\startup.ps1','scripts\qa\activation.cs' -Destination $scratch
    Write-Output "Signed test kit at $scratch"
    Write-Output ("Verify this SHA-256 independently on the clean image host. " + $candidate.sha256)
}
finally {
    Pop-Location
}
