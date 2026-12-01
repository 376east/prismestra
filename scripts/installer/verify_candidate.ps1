[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][string]$Commit,
    [Parameter(Mandatory)][string]$SumsSha256,
    [string]$Archive,
    [string]$ArtifactSha256,
    [string]$InstallerVersion
)

$ErrorActionPreference = 'Stop'
$commandArgs = @('--directory', $Directory, '--commit', $Commit, '--sums-sha256', $SumsSha256)
if ($Archive -or $ArtifactSha256 -or $InstallerVersion) {
    $commandArgs += @('--archive', $Archive, '--artifact-sha256', $ArtifactSha256, '--installer-version', $InstallerVersion)
}
$result = python (Join-Path $PSScriptRoot ../verify_candidate.py) @commandArgs
if ($LASTEXITCODE -ne 0) { throw 'Candidate verification failed.' }
$result | ConvertFrom-Json
