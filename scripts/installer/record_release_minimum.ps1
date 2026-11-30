#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{40}\z')][string]$Commit,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{64}\z')][string]$SumsSha256,
    [Parameter(Mandatory)][string]$LightReport,
    [Parameter(Mandatory)][string]$OfflineReport,
    [Parameter(Mandatory)][string]$UpgradeReport
)

$ErrorActionPreference = 'Stop'
$candidate = & (Join-Path $PSScriptRoot verify_candidate.ps1) -Directory $Directory -Commit $Commit -SumsSha256 $SumsSha256
$baseline = Get-Content -LiteralPath (Join-Path $PSScriptRoot stable-upgrade-baseline.lock.json) -Raw | ConvertFrom-Json -AsHashtable
if ([version]$candidate.InstallerVersion -le [version]$baseline.version -or !$candidate.InstallerVersion.EndsWith('.0')) {
    throw 'The release candidate must be a .0 installer newer than the upgrade baseline.'
}

function Read-ScenarioReport([string]$Path, [string]$SetupSha256, [string]$ManifestSha256) {
    $item = Get-Item -LiteralPath $Path -Force
    if ($item -isnot [IO.FileInfo] -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $item.Length -gt 64KB) {
        throw 'Expected a small regular scenario report.'
    }
    $bytes = [IO.File]::ReadAllBytes($item.FullName)
    $json = [Text.UTF8Encoding]::new($false, $true).GetString($bytes).TrimStart([char]0xFEFF)
    $report = ConvertFrom-Json -InputObject $json -AsHashtable -NoEnumerate
    if ($report -isnot [Collections.IDictionary] -or $report.commit -cne $Commit -or
        $report.installer_version -cne $candidate.InstallerVersion -or $report.installer_sha256 -cne $SetupSha256 -or
        $report.manifest_sha256 -cne $ManifestSha256) {
        throw "Scenario report does not describe the exact tested installer: $($item.Name)."
    }
    @{
        Evidence = $report
        Sha256 = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
    }
}

$light = Read-ScenarioReport $LightReport $candidate.SetupSha256 $candidate.ManifestSha256
$offline = Read-ScenarioReport $OfflineReport $candidate.OfflineSetupSha256 $candidate.OfflineManifestSha256
foreach ($launch in $light.Evidence, $offline.Evidence) {
    if ($launch.standard_user -isnot [bool] -or !$launch.standard_user -or
        $launch.automatic_setup -isnot [bool] -or !$launch.automatic_setup -or
        $launch.first_run.native_outputs -isnot [bool] -or !$launch.first_run.native_outputs -or
        $launch.first_run.phase -cnotin @('applied', 'discovered', 'complete') -or
        $launch.resident_shell -cne 'process_drained_by_shutdown') {
        throw 'Expected an installed standard-user process to initialize, discover and drain.'
    }
}

$upgrade = Read-ScenarioReport $UpgradeReport $candidate.SetupSha256 $candidate.ManifestSha256
$observed = $upgrade.Evidence
if ($observed.scope -cne 'release_minimum_upgrade' -or $observed.result -cne 'passed' -or
    $observed.upgrade_verified -isnot [bool] -or !$observed.upgrade_verified -or
    $observed.previous.installer_sha256 -cne $baseline.sha256 -or
    $observed.saved_data_before -isnot [Collections.IDictionary] -or $observed.saved_data_after -isnot [Collections.IDictionary]) {
    throw 'Expected a completed upgrade from the pinned Stable Setup.'
}
foreach ($name in 'profile.json', 'state/lighting-local.json') {
    $before = $observed.saved_data_before[$name]
    if ($before -isnot [string] -or $before -cnotmatch '\A[0-9a-f]{64}\z' -or $observed.saved_data_after[$name] -cne $before) {
        throw "The upgrade did not preserve $name."
    }
}

$receiptPath = Join-Path (Resolve-Path -LiteralPath $Directory).Path build-receipt.json
$receipt = Get-Content -LiteralPath $receiptPath -Raw | ConvertFrom-Json -AsHashtable
if ($receipt.Contains('release_minimum')) { throw 'The candidate already has release acceptance evidence.' }
$receipt.release_minimum = [ordered]@{
    commit = $Commit
    installer_version = $candidate.InstallerVersion
    baseline_setup_sha256 = $baseline.sha256
    setup_sha256 = $candidate.SetupSha256
    offline_setup_sha256 = $candidate.OfflineSetupSha256
    sources_sha256 = $candidate.SourcesSha256
    light_report_sha256 = $light.Sha256
    offline_report_sha256 = $offline.Sha256
    upgrade_report_sha256 = $upgrade.Sha256
}
$receipt | ConvertTo-Json -Depth 16 -Compress | Set-Content -LiteralPath $receiptPath -Encoding utf8NoBOM
