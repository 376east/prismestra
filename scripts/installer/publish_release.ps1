[CmdletBinding()]
param(
    [string]$Directory,
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][string]$Commit,
    [Parameter(Mandatory)][string]$Repository,
    [Parameter(Mandatory)][string]$TagObject,
    [Parameter(Mandatory)][string]$SumsSha256,
    [Parameter(Mandatory)][ValidatePattern('^[0-9]+$')][string]$RunId,
    [string]$PromotionRecordPath,
    [switch]$VerifyExisting
)

$ErrorActionPreference = 'Stop'
if ($Repository -ieq '376east/prismestra' -and !$VerifyExisting -and !$PromotionRecordPath) {
    throw 'Publication requires the protected candidate and acceptance record.'
}
$promoted = if ($PromotionRecordPath) {
    (& (Join-Path $PSScriptRoot verify_promotion_record.ps1) -Path $PromotionRecordPath -Tag $Tag `
        -Commit $Commit -TagObject $TagObject -VerifyExisting:$VerifyExisting).candidate
}
$recordHash = if ($promoted) { (Get-FileHash -LiteralPath $PromotionRecordPath -Algorithm SHA256).Hash }
$verifier = Join-Path $PSScriptRoot verify_release_tag.ps1
$tagInputs = @{ Tag = $Tag; Commit = $Commit; Repository = $Repository; ExpectedTagObject = $TagObject }
if ($PromotionRecordPath) { $tagInputs.PromotionRecordPath = $PromotionRecordPath }
function Confirm-CurrentPromotionRecord {
    if (!$promoted) { return }
    if ((Get-FileHash -LiteralPath $PromotionRecordPath -Algorithm SHA256).Hash -cne $recordHash) {
        throw 'The protected record changed during publication.'
    }
    $null = & (Join-Path $PSScriptRoot verify_promotion_record.ps1) -Path $PromotionRecordPath -Tag $Tag `
        -Commit $Commit -TagObject $TagObject
}
function Confirm-Publishable {
    if ($promoted) {
        Confirm-CurrentPromotionRecord
        $pin = Get-Content -LiteralPath (Join-Path $PSScriptRoot stable-upgrade-baseline.lock.json) -Raw | ConvertFrom-Json
        $reply = gh api --hostname github.com "repos/$Repository/releases/latest"
        if ($LASTEXITCODE -ne 0) { throw 'Could not confirm the live upgrade baseline.' }
        $stable = $reply | ConvertFrom-Json
        $light = @($stable.assets | Where-Object { $_.name -ceq $pin.file })
        if ($stable.tag_name -cne ('v' + $pin.version.Substring(0, $pin.version.Length - 2)) -or
            $stable.draft -ne $false -or $stable.prerelease -ne $false -or $light.Count -ne 1 -or
            $light[0].digest -cne "sha256:$($pin.sha256)" -or $light[0].state -cne 'uploaded' -or
            $light[0].browser_download_url -cne $pin.source -or $light[0].size -ne $pin.size) {
            throw 'The live stable upgrade baseline changed. The accepted upgrade no longer covers Latest.'
        }
    }
    & $verifier @tagInputs
}
$release = & $verifier @tagInputs -VerifyExisting:$VerifyExisting
$setupName = "Prismestra-Setup-$($release.Version)-x64.exe"
$offlineName = "Prismestra-Setup-Offline-$($release.Version)-x64.exe"
$sourceName = "Prismestra-Sources-$($release.Version).zip"
if ($Directory) {
    $candidate = & (Join-Path $PSScriptRoot verify_candidate.ps1) -Directory $Directory -Commit $Commit -SumsSha256 $SumsSha256
    if ((Split-Path -Leaf $candidate.Setup) -cne $setupName) {
        throw 'The tested installer version differs from the release tag.'
    }
    $sources = Join-Path $Directory $sourceName
}
elseif ($VerifyExisting -and $promoted) {
    # Published assets can be checked after GitHub removes the build artifact.
    $candidate = [pscustomobject]@{
        SetupSha256 = $promoted.setup_sha256
        OfflineSetupSha256 = $promoted.offline_setup_sha256
        ManifestSha256 = $promoted.install_manifest_sha256
        OfflineManifestSha256 = $promoted.offline_install_manifest_sha256
        SourcesSha256 = $promoted.sources_sha256
        BuildReceiptSha256 = $promoted.build_receipt_sha256
        AppSha256 = $promoted.app_sha256
        BackendSha256 = $promoted.backend_sha256
    }
}
else { throw 'Publication requires the verified candidate files.' }
if ($promoted -and ($Repository -cne $promoted.repository -or $RunId -cne $promoted.run_id -or
    $SumsSha256 -cne $promoted.sums_sha256 -or $candidate.SetupSha256 -cne $promoted.setup_sha256 -or
    $candidate.OfflineSetupSha256 -cne $promoted.offline_setup_sha256 -or
    $candidate.ManifestSha256 -cne $promoted.install_manifest_sha256 -or
    $candidate.OfflineManifestSha256 -cne $promoted.offline_install_manifest_sha256 -or
    $candidate.SourcesSha256 -cne $promoted.sources_sha256 -or
    ($promoted.ContainsKey('build_receipt_sha256') -and $candidate.BuildReceiptSha256 -cne $promoted.build_receipt_sha256) -or
    $candidate.AppSha256 -cne $promoted.app_sha256 -or $candidate.BackendSha256 -cne $promoted.backend_sha256)) {
    throw 'Publication payload differs from the protected candidate.'
}
$expected = @{}
$expected[$setupName] = @{ Path = $candidate.Setup; Sha256 = $candidate.SetupSha256 }
$expected[$offlineName] = @{ Path = $candidate.OfflineSetup; Sha256 = $candidate.OfflineSetupSha256 }
$expected[$sourceName] = @{ Path = $sources; Sha256 = $candidate.SourcesSha256 }

$title = "Prismestra $($Tag.Substring(1))"
$setupUrl = "https://github.com/$Repository/releases/download/$Tag/$setupName"
$offlineUrl = "https://github.com/$Repository/releases/download/$Tag/$offlineName"
$setupLine = "**[Download Windows x64 Setup]($setupUrl)** · Windows 10 version 1903 or later, or Windows 11 (x64)."
$offlineLine = "Setup includes OpenRGB and downloads Microsoft WebView2 only if needed. [Offline Setup]($offlineUrl) includes the full runtime. The ZIP contains the corresponding sources."
$unsignedNote = 'The Setup is unsigned.'
$runUrl = "https://github.com/$Repository/actions/runs/$RunId"
$sourceUrl = "https://github.com/$Repository/blob/$Commit"
$provenance = if ($promoted) {
    ", attempt $($promoted.run_attempt), artifact $($promoted.artifact_id) sha256:$($promoted.artifact_sha256)"
}
$marker = "<!-- Prismestra release run $RunId, commit $Commit, tag $TagObject$provenance -->"
$api = "repos/$Repository/releases"

function Find-ReleaseId {
    $ids = @(gh api --hostname github.com --paginate --method GET $api -F per_page=100 `
        --jq ".[] | select(.tag_name == `"$Tag`") | .id")
    if ($LASTEXITCODE -ne 0 -or $ids.Count -gt 1 -or ($ids.Count -eq 1 -and $ids[0] -cnotmatch '^[1-9][0-9]*$')) {
        throw 'Could not identify a unique release for this tag.'
    }
    $ids
}

function Get-Release([string]$ReleaseId) {
    $data = gh api --hostname github.com "$api/$ReleaseId"
    if ($LASTEXITCODE -ne 0) { throw 'Could not load the release by ID.' }
    $data | ConvertFrom-Json -NoEnumerate
}

function Test-EmptyStarter($Asset) {
    $Asset.name -is [string] -and $Asset.state -is [string] -and $Asset.state -ceq 'starter' -and
    ($Asset.id -is [int] -or $Asset.id -is [long]) -and $Asset.id -gt 0 -and
    ($Asset.size -is [int] -or $Asset.size -is [long]) -and $Asset.size -eq 0 -and
    ($null -eq $Asset.digest -or ($Asset.digest -is [string] -and $Asset.digest -ceq ''))
}

function Confirm-AdvertisedDigest([string]$Body, [string]$Label, [string]$Sha256) {
    # Accept the same exact line and paired backticks as the Pages snapshot check.
    $pattern = '(?m)^' + [regex]::Escape($Label) + ': (`?)([a-f0-9]{64})\1\r?$'
    $lines = [regex]::Matches($Body, $pattern)
    if ($lines.Count -ne 1 -or $lines[0].Groups[2].Value -cne $Sha256) {
        throw "Release notes must advertise the exact candidate hash for $Label."
    }
}

function Get-MissingAssets($Data, [string]$ReleaseId, [bool]$Draft, [hashtable]$Starters) {
    $state = if ($Draft) { 'Draft' } else { 'Published release' }
    $markers = [regex]::Matches([string]$Data.body, '<!-- Prismestra release [^>\r\n]* -->')
    if ($Data -isnot [pscustomobject] -or $Data -is [array] -or
        ($Data.id -isnot [int] -and $Data.id -isnot [long]) -or [string]$Data.id -cne $ReleaseId -or
        $Data.tag_name -isnot [string] -or $Data.tag_name -cne $Tag -or
        $Data.draft -isnot [bool] -or $Data.draft -ne $Draft -or
        $Data.prerelease -isnot [bool] -or $Data.prerelease -or
        $Data.name -isnot [string] -or $Data.name -cne $title -or
        $Data.body -isnot [string] -or $markers.Count -ne 1 -or
        $markers[0].Value -cne $marker -or $Data.assets -isnot [array]) {
        throw "$state does not belong to this verified tag and workflow run."
    }
    Confirm-AdvertisedDigest $Data.body 'Setup SHA-256' $candidate.SetupSha256
    Confirm-AdvertisedDigest $Data.body 'Offline Setup SHA-256' $candidate.OfflineSetupSha256
    if (!$VerifyExisting) {
        $lines = $Data.body -csplit '\r?\n', 4
        if ($lines.Count -lt 3 -or $lines[0] -cne $setupLine -or $lines[1] -cne '' -or
            $lines[2].TrimEnd() -cnotin @($offlineLine, "$offlineLine $unsignedNote")) {
            throw "$state notes must link directly to the verified Light and Offline Setup downloads."
        }
    }
    $remaining = $expected.Clone()
    foreach ($asset in $Data.assets) {
        if ($asset -isnot [pscustomobject] -or $asset -is [array] -or $asset.name -isnot [string] -or
            $asset.name -cnotin $remaining.Keys -or $asset.state -isnot [string]) {
            throw "$state asset does not match the verified candidate: $($asset.name)"
        }
        if ($Draft -and $null -ne $Starters -and $asset.state -ceq 'starter') {
            if (!(Test-EmptyStarter $asset) -or $Starters.Count -or
                @($Data.assets | Where-Object { [string]$_.id -ceq [string]$asset.id }).Count -ne 1) {
                throw "Draft starter asset is ambiguous: $($asset.name), ID $($asset.id)"
            }
            $Starters[$asset.name] = $asset.id
        }
        elseif ($asset.state -cne 'uploaded' -or $asset.digest -isnot [string] -or
            $asset.digest -cne "sha256:$($remaining[$asset.name].Sha256)") {
            throw "$state asset does not match the verified candidate: $($asset.name)"
        }
        $remaining.Remove($asset.name)
    }
    $remaining.Keys | Sort-Object
}

function Confirm-PublishedRelease($Data, [string]$ReleaseId) {
    if (@(Get-MissingAssets $Data $ReleaseId $false).Count -or
        $Data.html_url -isnot [string] -or [string]::IsNullOrWhiteSpace($Data.html_url)) {
        throw 'The published release is missing verified assets or its URL.'
    }
    $Data.html_url
}

if ($VerifyExisting) {
    $id = $release.PublishedReleaseId
    return (Confirm-PublishedRelease (Get-Release $id) $id)
}

$id = Find-ReleaseId
if (!$id) {
    $coverage = ''
    if ($promoted -and $promoted.scope -ceq 'github_minimum_candidate_provenance_and_bytes') {
        . (Join-Path $PSScriptRoot release_minimum_evidence.ps1)
        Assert-ReleaseMinimumPins $candidate $promoted
        $coverage = @"


### Verified

- Light and Offline Setup installed and launched under ordinary accounts on GitHub-hosted Windows.
- Updating from the pinned Stable Light Setup preserved the profile and local device bindings byte for byte.

### Deferred

The full Windows 10/11 client matrix, physical device checks, uncommon upgrade paths, and signed-out legacy startup cleanup.
"@
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $candidate.Setup
    $signatureNote = if ($signature.Status -eq 'NotSigned') { " $unsignedNote" }
    $notes = @"
$setupLine

$offlineLine$signatureNote

[Changelog]($sourceUrl/CHANGELOG.md) · [Device compatibility](https://376east.github.io/prismestra/devices/) · [Windows release checks]($runUrl)$coverage

Setup SHA-256: $($candidate.SetupSha256)
Offline Setup SHA-256: $($candidate.OfflineSetupSha256)
$marker
"@
    $null = Confirm-Publishable
    $null = gh release create $Tag --repo "github.com/$Repository" --verify-tag --draft --title $title --notes $notes
    if ($LASTEXITCODE -ne 0) { throw 'Could not create the release draft.' }
    # A successful create may take time to appear in the release list.
    foreach ($seconds in 0, 1, 2, 4, 8) {
        if ($seconds) { Start-Sleep -Seconds $seconds }
        $id = Find-ReleaseId
        if ($id) { break }
    }
    if (!$id) { throw 'The new release draft was not found.' }
}

$starters = @{}
$missing = @(Get-MissingAssets (Get-Release $id) $id $true $starters)
if ($starters.Count) {
    # A failed upload stops the run, so only one placeholder may be recovered.
    $starterName = @($starters.Keys)[0]
    $assetId = $starters[$starterName]
    if ((Find-ReleaseId) -cne $id) { throw 'The draft ID changed before starter recovery.' }
    $freshStarters = @{}
    $null = Get-MissingAssets (Get-Release $id) $id $true $freshStarters
    if ($starterName -cnotin $freshStarters.Keys -or $freshStarters[$starterName] -ne $assetId) {
        throw "Draft starter asset changed: $starterName, ID $assetId"
    }
    $assetRoute = "$api/assets/$assetId"
    $data = gh api --hostname github.com "$assetRoute" --header 'Accept: application/vnd.github+json'
    if ($LASTEXITCODE -ne 0) { throw "Could not confirm draft starter asset: $starterName, ID $assetId" }
    $confirmed = $data | ConvertFrom-Json
    if (!(Test-EmptyStarter $confirmed) -or $confirmed.id -ne $assetId -or $confirmed.name -cne $starterName) {
        throw "Draft starter asset differs from its direct record: $starterName, ID $assetId"
    }
    $null = Confirm-Publishable
    $null = gh api --hostname github.com --method DELETE "$assetRoute"
    if ($LASTEXITCODE -ne 0) { throw "Could not remove the empty draft starter asset: $starterName, ID $assetId" }
    $missing = @(Get-MissingAssets (Get-Release $id) $id $true)
}
foreach ($asset in $missing) {
    if ($asset -cnotin @(Get-MissingAssets (Get-Release $id) $id $true)) { continue }
    $file = Get-Item -LiteralPath $expected[$asset].Path
    $name = [uri]::EscapeDataString($asset)
    $null = Confirm-Publishable
    $null = gh api --hostname github.com --method POST "https://uploads.github.com/$api/$id/assets?name=$name" `
        --input $file.FullName --header 'Content-Type: application/octet-stream' --header "Content-Length: $($file.Length)"
    if ($LASTEXITCODE -ne 0) { throw "Could not upload the verified release asset: $asset" }
}

$verifiedRelease = Confirm-Publishable
if ((Find-ReleaseId) -cne $id) { throw 'The release draft ID changed before publication.' }
if (@(Get-MissingAssets (Get-Release $id) $id $true).Count) {
    throw 'The release draft is missing verified assets.'
}
Confirm-CurrentPromotionRecord
$liveTag = gh api --hostname github.com "repos/$Repository/git/ref/tags/$Tag" --jq .object.sha
if ($LASTEXITCODE -ne 0 -or $liveTag -cne $TagObject) {
    throw 'The live release tag differs from the expected tag object.'
}
# Keep the final draft inspection and PATCH tied to the head whose ancestry was checked.
$liveMaster = gh api --hostname github.com "repos/$Repository/git/ref/heads/master" --header 'Cache-Control: no-cache' --jq .object.sha
if ($LASTEXITCODE -ne 0 -or $liveMaster -isnot [string] -or $liveMaster -cne $verifiedRelease.MasterCommit) {
    throw 'The live master ref changed or could not be confirmed immediately before publication.'
}
$reply = gh api --hostname github.com --method PATCH "$api/$id" -F draft=false -F prerelease=false -f make_latest=true
if ($LASTEXITCODE -ne 0 -or !$reply) { throw 'Could not publish the verified release draft.' }
# A successful mutation still has to return the exact published release.
Confirm-PublishedRelease ($reply | ConvertFrom-Json -NoEnumerate) $id
