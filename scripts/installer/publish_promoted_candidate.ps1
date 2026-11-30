#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$PromotionRecordPath,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [Parameter(Mandatory)][ValidatePattern('^v[0-9]+\.[0-9]+\.[0-9]+$')][string]$Tag,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$TagObject,
    [string]$ReserveArchive,
    [string]$ReserveUrl,
    [switch]$VerifyExisting
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot release_minimum_evidence.ps1)
$repository = '376east/prismestra'
$published = @(gh api --hostname github.com --paginate --method GET "repos/$repository/releases" -F per_page=100 `
    --jq ".[] | select(.tag_name == `"$Tag`" and .draft == false and .prerelease == false) | .id")
if ($LASTEXITCODE -ne 0 -or $published.Count -gt 1 -or
    ($published.Count -eq 1 -and $published[0] -cnotmatch '^[1-9][0-9]*$')) {
    throw 'Could not establish publication state for this stable tag.'
}
if ($VerifyExisting -and !$published.Count) { throw 'Expected an already published stable release.' }
$archiveReplay = $published.Count -eq 1
$record = & (Join-Path $PSScriptRoot verify_promotion_record.ps1) -Path $PromotionRecordPath -Tag $Tag `
    -Commit $Commit -TagObject $TagObject -VerifyExisting:$archiveReplay
$candidate = $record.candidate
$minimum = $record.schema -eq 2
$pins = @{
    ArtifactSha256 = $candidate.artifact_sha256
    Commit = $Commit
    InstallerVersion = $candidate.installer_version
    SumsSha256 = $candidate.sums_sha256
}
$tagCheck = @{
    Tag = $Tag; Commit = $Commit; Repository = $repository; ExpectedTagObject = $TagObject
    PromotionRecordPath = $PromotionRecordPath
}
$null = & (Join-Path $PSScriptRoot verify_release_tag.ps1) @tagCheck -VerifyExisting:$archiveReplay
$payloadArgs = @{}
$downloadedReserve = $null
try {
    if (!$archiveReplay) {
        if ($PSBoundParameters.ContainsKey('ReserveUrl')) {
            if ($ReserveArchive) { throw 'Choose one source for the reserved candidate ZIP.' }
            $uri = $null
            if (-not [uri]::TryCreate($ReserveUrl, [UriKind]::Absolute, [ref]$uri) -or
                $uri.Scheme -cne 'https' -or !$uri.IsDefaultPort -or $uri.IsLoopback -or
                $uri.HostNameType -ne [UriHostNameType]::Dns -or $uri.UserInfo -or $uri.Fragment) {
                throw 'Expected a protected direct HTTPS reserve URL.'
            }
            $downloadedReserve = [IO.Path]::GetTempFileName()
            try {
                Invoke-WebRequest -Uri $uri -MaximumRedirection 0 -TimeoutSec 480 -OutFile $downloadedReserve
            }
            catch { throw 'Could not download the protected reserve ZIP.' }
            $ReserveArchive = $downloadedReserve
        }

        if ($ReserveArchive) {
            # The protected record already contains the receipt issued against live
            # GitHub provenance. Recovery reuses its exact reserved archive bytes.
            $root = (New-Item -ItemType Directory -Path $OutputDirectory).FullName
            $payload = (New-Item -ItemType Directory -Path (Join-Path $root candidate)).FullName
            $verified = & (Join-Path $PSScriptRoot expand_promotion_archive.ps1) @pins -Archive $ReserveArchive -Directory $payload
            if ($minimum) {
                $evidence = Read-ReleaseMinimum (Join-Path $payload build-receipt.json) $verified $Commit $candidate.installer_version
                if ($evidence.baseline_setup_sha256 -cne $candidate.baseline_setup_sha256 -or
                    (Get-ReleaseMinimumDigest $evidence) -cne $candidate.release_minimum_sha256) {
                    throw 'Reserved archive release minimum evidence differs from the protected receipt.'
                }
            }
            $payloadArgs.Directory = $payload
        }
        else {
            $receiptPath = & (Join-Path $PSScriptRoot verify_promotion_candidate.ps1) @pins `
                -OutputDirectory $OutputDirectory -WorkflowId $candidate.workflow_id -RunId $candidate.run_id `
                -RunAttempt $candidate.run_attempt -ArtifactId $candidate.artifact_id -ReleaseMinimum:$minimum
            $observed = Get-Content -LiteralPath $receiptPath -Raw | ConvertFrom-Json -AsHashtable
            if ($observed.candidate_job_id -cne $candidate.candidate_job_id -or
                $observed.candidate_job_started_at -cne $candidate.candidate_job_started_at -or
                $observed.build_started_at -cne $candidate.build_started_at) {
                throw 'The current archive provenance differs from the protected receipt.'
            }
            if ($minimum -and ($observed.baseline_setup_sha256 -cne $candidate.baseline_setup_sha256 -or
                $observed.release_minimum_sha256 -cne $candidate.release_minimum_sha256)) {
                throw 'Downloaded candidate release minimum evidence differs from the protected receipt.'
            }
            $payloadArgs.Directory = Join-Path (Split-Path -Parent $receiptPath) candidate
        }
    }
    & (Join-Path $PSScriptRoot publish_release.ps1) @payloadArgs -Tag $Tag -Commit $Commit -Repository $repository `
        -TagObject $TagObject -SumsSha256 $candidate.sums_sha256 -RunId $candidate.run_id `
        -PromotionRecordPath $PromotionRecordPath -VerifyExisting:$archiveReplay
}
finally {
    if ($downloadedReserve) { Remove-Item -LiteralPath $downloadedReserve -Force }
}
