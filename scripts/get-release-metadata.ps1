[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^v?\d+\.\d+\.\d+$')][string]$Tag,
    [Parameter(Mandatory)][string]$Repository
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

# The release workflow and the standalone feed workflow must publish the
# same UTC date. A missing body falls back to the tagged notes in the builder.
$body = $null
$published = $null
try {
    $json = gh release view $Tag --repo $Repository --json body,publishedAt
    $release = $json | ConvertFrom-Json
    $body = $release.body
    $published = $release.publishedAt
} catch {
    Write-Warning "Could not read $Tag with gh release view. Trying the releases API."
}
if ([string]::IsNullOrWhiteSpace($published)) {
    $json = gh api "repos/$Repository/releases/tags/$Tag"
    $release = $json | ConvertFrom-Json
    $published = $release.published_at
    $body = $release.body
}
if ([string]::IsNullOrWhiteSpace($published)) {
    throw "GitHub did not return a publication date for $Tag."
}

# ConvertFrom-Json may have turned the ISO timestamp into a DateTime already.
$culture = [Globalization.CultureInfo]::InvariantCulture
$utc = if ($published -is [datetime]) {
    $published.ToUniversalTime()
} else {
    [DateTimeOffset]::Parse($published, $culture).UtcDateTime
}
@{
    PublishedAt = $utc.ToString('yyyy-MM-dd', $culture)
    ReleaseNotes = $body
}
