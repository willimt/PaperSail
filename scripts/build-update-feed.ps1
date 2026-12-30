[CmdletBinding()]
param(
    [string]$PortableDirectory,
    [string]$OutputDirectory = (Join-Path $PSScriptRoot '../dist/update-site'),
    [string]$Version,
    [switch]$PruneUnusedBlocks,
    [string]$SigningKeyBase64,
    [switch]$RequireSignature,
    [string]$ReleaseNotes,
    [string]$PublishedAt
)
$ErrorActionPreference='Stop'
if ($RequireSignature -and [string]::IsNullOrWhiteSpace($SigningKeyBase64)) {
    throw 'SigningKeyBase64 is required when -RequireSignature is specified.'
}
if ($PSBoundParameters.ContainsKey('SigningKeyBase64') -and [string]::IsNullOrWhiteSpace($SigningKeyBase64)) {
    throw 'SigningKeyBase64 cannot be empty or whitespace when explicitly specified.'
}
if (!$Version) {
    $cargo = Get-Content -LiteralPath (Join-Path $PSScriptRoot '../Cargo.toml') -Raw
    $Version = [regex]::Match($cargo,'(?ms)^\[package\]\s+.*?^version\s*=\s*"([^"]+)"').Groups[1].Value
}
if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9a-zA-Z.-]+)?$') {throw 'Provide a valid release version.'}
# Use the notes from the matching tag when building offline or when the
# release service has returned an empty body.
if ([string]::IsNullOrWhiteSpace($ReleaseNotes)) {
    $notesPath = Join-Path $PSScriptRoot "../docs/releases/v$Version.md"
    if (Test-Path -LiteralPath $notesPath -PathType Leaf) {
        $ReleaseNotes = Get-Content -LiteralPath $notesPath -Encoding UTF8 -Raw
    }
}
if (!$PortableDirectory) {
    $PortableDirectory = Join-Path $PSScriptRoot "../dist/$Version/PaperSail"
    if (!(Test-Path -LiteralPath $PortableDirectory)) {
        $PortableDirectory = Join-Path $PSScriptRoot '../dist/PaperSail'
    }
}
$source=(Resolve-Path -LiteralPath $PortableDirectory).Path
$binaryVersion=(Get-Item -LiteralPath (Join-Path $source 'PaperSail.exe')).VersionInfo.ProductVersion
if ($binaryVersion -cne $Version) {throw "Expected release $Version but $source/PaperSail.exe is $binaryVersion. Build the matching portable package first."}
$out=[IO.Path]::GetFullPath($OutputDirectory)
$blocks=Join-Path $out 'blocks'
[void][IO.Directory]::CreateDirectory($blocks)
# Git on Windows must preserve the exact bytes addressed by each block hash.
[IO.File]::WriteAllText((Join-Path $out '.gitattributes'),"blocks/* -text`n",[Text.UTF8Encoding]::new($false))
$files=@('PaperSail.exe','pdfium.dll','vcruntime140.dll','PaperSail.portable','dictionaries/sumatra-text-v1.pack.gz','tools/mermaid.min.js.gz' | ForEach-Object {Get-Item -LiteralPath (Join-Path $source $_)})
$files+=@(Get-ChildItem -LiteralPath (Join-Path $source 'licenses') -File -Recurse | Sort-Object FullName)
$size=262144

function Write-Block([string]$Path,[byte[]]$Bytes,[string]$Hash) {
    if (Test-Path -LiteralPath $Path) {
        $stream=[IO.File]::OpenRead($Path)
        try {
            $decoder=[IO.Compression.GZipStream]::new($stream,[IO.Compression.CompressionMode]::Decompress)
            try {
                if ((Get-FileHash -InputStream $decoder).Hash.ToLowerInvariant() -ne $Hash) { throw "Invalid existing block $Hash" }
            } finally { $decoder.Dispose() }
        } finally { $stream.Dispose() }
        return
    }
    $temporary="$Path.$([guid]::NewGuid()).tmp"
    try {
        $stream=[IO.File]::Create($temporary)
        try {
            $encoder=[IO.Compression.GZipStream]::new($stream,[IO.Compression.CompressionLevel]::Optimal)
            try { $encoder.Write($Bytes,0,$Bytes.Length) } finally { $encoder.Dispose() }
        } finally { $stream.Dispose() }
        [IO.File]::Move($temporary,$Path)
    } finally { if (Test-Path -LiteralPath $temporary) {Remove-Item -LiteralPath $temporary} }
}
$sha256=[Security.Cryptography.SHA256]::Create()
try {
    $records=foreach($file in $files){
        $chunks=[Collections.Generic.List[string]]::new()
        $stream=[IO.File]::OpenRead($file.FullName)
        $reader=[IO.BinaryReader]::new($stream)
        try {
            while($stream.Position -lt $stream.Length){
                $bytes=$reader.ReadBytes($size)
                $sha=[BitConverter]::ToString($sha256.ComputeHash($bytes)).Replace('-','').ToLowerInvariant()
                Write-Block (Join-Path $blocks "$sha.gz") $bytes $sha
                $chunks.Add($sha)
            }
        }finally{$reader.Dispose();$stream.Dispose()}
        [ordered]@{path=$file.FullName.Substring($source.TrimEnd('\').Length+1).Replace('\','/');size=$file.Length;sha256=(Get-FileHash -LiteralPath $file.FullName).Hash.ToLowerInvariant();blocks=$chunks.ToArray()}
    }
} finally { $sha256.Dispose() }

function Write-AtomicUtf8([string]$Destination,[string]$Text) {
    $temp=Join-Path $out ([guid]::NewGuid().ToString()+'.tmp')
    try {
        [IO.File]::WriteAllText($temp,$Text,[Text.UTF8Encoding]::new($false))
        if ([IO.File]::Exists($Destination)) {
            [IO.File]::Replace($temp,$Destination,[NullString]::Value)
        } else {
            [IO.File]::Move($temp,$Destination)
        }
    } finally { if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp } }
}

if (![string]::IsNullOrWhiteSpace($SigningKeyBase64)) {
    if (!('UpdateFeedSigner' -as [type])) {
        Add-Type -LiteralPath (Join-Path $PSScriptRoot 'UpdateFeedSigner.cs')
    }
}

function Write-Manifest([string]$Name,[string]$Product,$Files) {
    $manifest=[ordered]@{format=2;product=$Product;target='windows-x64';version=$Version;block_size=$size}
    if (![string]::IsNullOrWhiteSpace($PublishedAt)) {
        $manifest.published_at=$PublishedAt.Trim()
    }
    if (![string]::IsNullOrWhiteSpace($ReleaseNotes)) {
        $manifest.notes=$ReleaseNotes.Trim()
    }
    $manifest.files=@($Files)
    $json=$manifest|ConvertTo-Json -Depth 5 -Compress
    $destination=Join-Path $out $Name
    Write-AtomicUtf8 $destination $json
    $sigPath="$destination.sig"
    if (![string]::IsNullOrWhiteSpace($SigningKeyBase64)) {
        [UpdateFeedSigner]::SignManifestFile($destination, $sigPath, $SigningKeyBase64)
        if (!(Test-Path -LiteralPath $sigPath -PathType Leaf)) {
            throw "Expected manifest signature file was not created: $sigPath"
        }
    } elseif (Test-Path -LiteralPath $sigPath -PathType Leaf) {
        Remove-Item -LiteralPath $sigPath
    }
}

$previousReferenced=[Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
if ($PruneUnusedBlocks) {
    foreach ($manifestName in @('papersail.json','folioferry.json','manifest.json')) {
        $existingPath=Join-Path $out $manifestName
        if (!(Test-Path -LiteralPath $existingPath -PathType Leaf)) { continue }
        try {
            $previousManifest=Get-Content -LiteralPath $existingPath -Raw | ConvertFrom-Json
            foreach ($previousFile in @($previousManifest.files)) {
                foreach ($hash in @($previousFile.blocks)) {
                    if (![string]::IsNullOrWhiteSpace($hash)) {
                        [void]$previousReferenced.Add("$hash.gz")
                    }
                }
            }
        } catch {
            Write-Warning "Could not parse existing manifest '$manifestName' before pruning blocks: $_"
        }
    }
}

Write-Manifest 'papersail.json' 'PaperSail' $records
# Previously installed launchers validate these exact names and allowlists
# (which exclude the external dictionary and tools directories).
$folioRecords=foreach ($record in $records) {
    if ($record.path -like 'dictionaries/*' -or $record.path -like 'tools/*') { continue }
    $legacyPath=switch ($record.path) {
        'PaperSail.exe' { 'FolioFerry.exe' }
        'PaperSail.portable' { 'FolioFerry.portable' }
        default { $record.path }
    }
    [ordered]@{path=$legacyPath;size=$record.size;sha256=$record.sha256;blocks=$record.blocks}
}
Write-Manifest 'folioferry.json' 'FolioFerry' $folioRecords

$rippleRecords=foreach ($record in $records) {
    if ($record.path -like 'dictionaries/*' -or $record.path -like 'tools/*') { continue }
    $legacyPath=switch ($record.path) {
        'PaperSail.exe' { 'PaperRipple.exe' }
        'PaperSail.portable' { 'PaperRipple.portable' }
        default { $record.path }
    }
    [ordered]@{path=$legacyPath;size=$record.size;sha256=$record.sha256;blocks=$record.blocks}
}
Write-Manifest 'manifest.json' 'PaperRipple' $rippleRecords

if ($PruneUnusedBlocks) {
    $referenced=[Collections.Generic.HashSet[string]]::new($previousReferenced, [StringComparer]::OrdinalIgnoreCase)
    foreach ($record in $records) {
        foreach ($hash in $record.blocks) {
            [void]$referenced.Add("$hash.gz")
        }
    }
    foreach ($file in Get-ChildItem -LiteralPath $blocks -Filter '*.gz' -File) {
        if (!$referenced.Contains($file.Name)) {
            Remove-Item -LiteralPath $file.FullName -Force
        }
    }
}
Write-Output "Update feed for $Version at $out"
