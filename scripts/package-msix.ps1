[CmdletBinding()]
param(
    [Parameter(Mandatory)][version]$Version,
    [Parameter(Mandatory)][ValidateNotNullOrEmpty()][string]$Publisher,
    [Parameter(Mandatory)][uri]$UpdateBaseUri,
    [ValidatePattern('^[0-9A-Fa-f]{40}$')][string]$CertificateThumbprint,
    [string]$TimestampUrl = 'http://timestamp.digicert.com',
    [string]$InputDirectory = (Join-Path (& (Join-Path $PSScriptRoot 'get-release-directory.ps1')) 'PaperSail'),
    [string]$OutputDirectory = (Join-Path $PSScriptRoot '..\dist\msix')
)

$ErrorActionPreference = 'Stop'
if ($Version.Revision -lt 0 -or ($Version.Major,$Version.Minor,$Version.Build,$Version.Revision | Measure-Object -Maximum).Maximum -gt 65535) {
    throw 'Use four version components between 0 and 65535 (e.g. 0.1.0.0).'
}
if (!$UpdateBaseUri.IsAbsoluteUri -or $UpdateBaseUri.Scheme -ne 'https' -or $UpdateBaseUri.UserInfo -or $UpdateBaseUri.Query -or $UpdateBaseUri.Fragment) {
    throw 'UpdateBaseUri must be an HTTPS directory URL without credentials, a query or a fragment.'
}
$baseUri = [uri]($UpdateBaseUri.AbsoluteUri.TrimEnd('/') + '/')
$root = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
$payload = (Get-Item -LiteralPath $InputDirectory).FullName.TrimEnd('\')
$requiredFiles = @('PaperSail.exe','pdfium.dll','vcruntime140.dll','dictionaries\sumatra-text-v1.pack.gz','tools\mermaid.min.js.gz','licenses\SumatraDict-NOTICE.txt')
foreach ($file in $requiredFiles) {
    if (!(Test-Path -LiteralPath (Join-Path $payload $file) -PathType Leaf)) {
        throw "Missing $file in $payload. Build the Windows distribution first."
    }
}
$out = [IO.Path]::GetFullPath($OutputDirectory).TrimEnd('\')
if ($out -eq $payload -or $out.StartsWith($payload+'\',[StringComparison]::OrdinalIgnoreCase)) {
    throw 'OutputDirectory must be outside the input payload.'
}
$sdkRoot = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots').KitsRoot10
$sdk = Get-ChildItem -LiteralPath (Join-Path $sdkRoot 'bin') -Directory |
    Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' -and (Test-Path -LiteralPath (Join-Path $_.FullName 'x64\makeappx.exe')) } |
    Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
if (!$sdk) { throw 'The Windows 10/11 SDK with x64 MakeAppx.exe is required.' }
$packageName = "PaperSail-$Version-x64.msix"
$feedName = 'PaperSail.appinstaller'
$scratch = [IO.Directory]::CreateDirectory((Join-Path $root '.build\msix')).FullName
$stage = [IO.Directory]::CreateDirectory((Join-Path $scratch ([guid]::NewGuid().ToString('N')))).FullName
try {
    $resources = Join-Path $root 'packaging\windows'
    $manifest = [xml][IO.File]::ReadAllText((Join-Path $resources 'AppxManifest.xml'))
    $identity = $manifest.Package.Identity
    $identity.SetAttribute('Version', $Version.ToString())
    $identity.SetAttribute('Publisher', $Publisher)
    $manifestPath = Join-Path $stage 'AppxManifest.xml'
    $manifest.Save($manifestPath)

    $mapping = [Collections.Generic.List[string]]::new()
    $mapping.Add('[Files]')
    $mapping.Add(('"{0}" "AppxManifest.xml"' -f $manifestPath))
    foreach ($logo in Get-ChildItem -LiteralPath (Join-Path $resources 'PackageAssets') -File) {
        $mapping.Add(('"{0}" "PackageAssets\{1}"' -f $logo.FullName,$logo.Name))
    }
    $files = @($requiredFiles | Where-Object { $_ -notlike 'licenses\*' } | ForEach-Object { Get-Item -LiteralPath (Join-Path $payload $_) })
    $licenses = Join-Path $payload 'licenses'
    if (Test-Path -LiteralPath $licenses -PathType Container) { $files += @(Get-ChildItem -LiteralPath $licenses -Recurse -File) }
    foreach ($item in $files | Sort-Object FullName) {
        $relative = $item.FullName.Substring($payload.Length+1)
        $mapping.Add(('"{0}" "{1}"' -f $item.FullName,$relative))
    }
    $map = Join-Path $stage 'files.txt'
    [IO.File]::WriteAllLines($map,$mapping,[Text.UTF8Encoding]::new($true))
    $packagePath = Join-Path $stage $packageName
    & (Join-Path $sdk.FullName 'x64\makeappx.exe') pack /f $map /p $packagePath /h SHA256 /o
    if ($LASTEXITCODE -ne 0) { throw "MakeAppx failed ($LASTEXITCODE)." }
    if ($CertificateThumbprint) {
        $signArgs = @('sign', '/fd', 'SHA256', '/s', 'My', '/sha1', $CertificateThumbprint)
        if (![string]::IsNullOrWhiteSpace($TimestampUrl)) {
            $signArgs += @('/tr', $TimestampUrl, '/td', 'SHA256')
        }
        $signArgs += $packagePath
        & (Join-Path $sdk.FullName 'x64\signtool.exe') @signArgs
        if ($LASTEXITCODE -ne 0) { throw "SignTool failed ($LASTEXITCODE). Verify the signing certificate and Publisher." }
    }

    $feed = [xml]@'
<?xml version="1.0" encoding="utf-8"?>
<AppInstaller xmlns="http://schemas.microsoft.com/appx/appinstaller/2021">
  <MainPackage />
  <UpdateSettings>
    <OnLaunch HoursBetweenUpdateChecks="12" ShowPrompt="true" UpdateBlocksActivation="false" />
    <AutomaticBackgroundTask />
  </UpdateSettings>
</AppInstaller>
'@
    $feed.AppInstaller.SetAttribute('Version', $Version.ToString())
    $feed.AppInstaller.SetAttribute('Uri', [uri]::new($baseUri,$feedName).AbsoluteUri)
    $main = $feed.DocumentElement.FirstChild
    foreach ($field in 'Name','Publisher','Version','ProcessorArchitecture') {
        $main.SetAttribute($field,$identity.GetAttribute($field))
    }
    $main.SetAttribute('Uri', [uri]::new($baseUri,$packageName).AbsoluteUri)
    $feedPath = Join-Path $stage $feedName
    $feed.Save($feedPath)

    [void][IO.Directory]::CreateDirectory($out)
    [IO.File]::Copy($packagePath,(Join-Path $out $packageName),$true)
    [IO.File]::Copy($feedPath,(Join-Path $out $feedName),$true)
    # Windows may still poll the URL recorded by an earlier installation.
    foreach ($legacyFeedName in 'FolioFerry.appinstaller', 'PaperRipple.appinstaller') {
        $feed.AppInstaller.SetAttribute('Uri', [uri]::new($baseUri,$legacyFeedName).AbsoluteUri)
        $feed.Save((Join-Path $out $legacyFeedName))
    }
    Write-Output "Created $packageName and $feedName in $out."
    if (!$CertificateThumbprint) {
        Write-Output 'Unsigned package for inspection. Sign with a trusted publisher certificate before installing or serving this feed.'
    }
} finally {
    if ($stage -and [IO.Directory]::GetParent($stage).FullName -eq $scratch) {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
}
