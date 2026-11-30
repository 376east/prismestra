#Requires -Version 7.4
[CmdletBinding(DefaultParameterSetName = 'Run')]
param(
    [Parameter(Mandatory)][string]$CandidateDirectory,
    [Parameter(Mandatory)][string]$CandidateReceipt,
    [Parameter(Mandatory)][string]$Scenario,
    [Parameter(Mandatory)][string]$EvidenceDirectory,
    [Parameter(Mandatory, ParameterSetName = 'Complete')][switch]$Complete,
    [Parameter(Mandatory, ParameterSetName = 'Complete')][string]$WitnessPath,
    [Parameter(Mandatory, ParameterSetName = 'Complete')][string]$NetworkMeasurement
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot setup_client_acceptance.ps1)
. (Join-Path $PSScriptRoot setup_client_observations.ps1)
. (Join-Path $PSScriptRoot setup_runtime_facts.ps1)

function Write-SetupEvidence([string]$Path, $Value) {
    $bytes = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json -InputObject $Value -Depth 16))
    $stream = [IO.File]::Open($Path, 'CreateNew', 'Write', 'None')
    try {
        try { $stream.Write($bytes, 0, $bytes.Length) } finally { $stream.Dispose() }
    } catch {
        [IO.File]::Delete($Path)
        throw
    }
    Get-SetupDigest $bytes
}

function Invoke-ClientSetup($Candidate, [string]$LogPath) {
    # Keep the verified EXE open for reading until the ordinary launcher's actual exit.
    $item = Get-Item -LiteralPath $Candidate.file -Force
    if ($item -isnot [IO.FileInfo] -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Expected the regular verified Setup EXE.'
    }
    $stream = [IO.File]::Open($item.FullName, 'Open', 'Read', 'Read')
    try {
        $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)).ToLowerInvariant()
        if ($digest -cne $Candidate.pins.installer_sha256) { throw 'The Setup file changed before launch.' }
        $launch = [Diagnostics.ProcessStartInfo]::new($item.FullName)
        $launch.UseShellExecute = $true
        foreach ($argument in '/NORESTART', '/RESTARTEXITCODE=3010', '/TASKS=', "/LOG=$LogPath") {
            $launch.ArgumentList.Add($argument)
        }
        $started = [datetimeoffset]::UtcNow
        $process = [Diagnostics.Process]::Start($launch)
        if ($null -eq $process) { throw 'Could not observe the original Setup launcher.' }
        try {
            if (!$process.WaitForExit(1800000)) { throw 'Setup did not exit within the 30-minute observation window.' }
            $code = [long]$process.ExitCode
        } finally { $process.Dispose() }
        $finished = [datetimeoffset]::UtcNow
    } finally { $stream.Dispose() }
    $log = Read-SetupEvidenceBytes $LogPath 4MB
    @{
        setup_sha256 = $digest; started_at = $started.ToString('o'); finished_at = $finished.ToString('o')
        exit_code = $code; setup_log_sha256 = Get-SetupDigest $log
        log_facts = Get-ClientSetupLogFacts $code ([Text.Encoding]::UTF8.GetString($log))
    }
}

$rule = Get-CleanSetupRule $Scenario
$hostFacts = Get-ClientSetupHost
$candidate = Get-ClientCandidate $CandidateDirectory $CandidateReceipt $rule
$provider = $drive = $null
$evidenceRoot = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($EvidenceDirectory, [ref]$provider, [ref]$drive)
if ($provider.Name -cne 'FileSystem') { throw 'Expected a filesystem evidence directory.' }
if ($IsWindows) {
    $evidenceRoot = [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($evidenceRoot))
    foreach ($folder in 'ProgramFiles', 'CommonApplicationData', 'LocalApplicationData') {
        $productRoot = Join-Path ([Environment]::GetFolderPath($folder)) 'Prismestra'
        if ($evidenceRoot -ieq $productRoot -or
            $evidenceRoot.StartsWith($productRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Keep the evidence directory outside Prismestra installation and data folders.'
        }
    }
}
$beforePath = Join-Path $evidenceRoot 'setup-before.json'
$attemptPath = Join-Path $evidenceRoot 'setup-attempt.json'
$logPath = Join-Path $evidenceRoot 'setup.log'

if ($PSCmdlet.ParameterSetName -ceq 'Run') {
    if (Test-Path -LiteralPath $evidenceRoot) { throw 'Use a new evidence directory for the clean Setup trial.' }
    $runtimes = Get-SetupRuntimeFacts
    $prerequisites = Get-SetupPrerequisiteState $runtimes $candidate.minimum_vc
    $product = Get-ClientSetupProductFacts
    Assert-ClientSetupBaseline $rule $hostFacts $prerequisites $product
    $null = [IO.Directory]::CreateDirectory($evidenceRoot)
    $trial = [guid]::NewGuid().ToString('D')
    $before = [ordered]@{
        trial_id = $trial; scenario = $Scenario; candidate = $candidate.pins
        host = $hostFacts; runtimes = $runtimes; prerequisites = $prerequisites; product = $product
        observed_at = [datetimeoffset]::UtcNow.ToString('o')
    }
    $beforeSha256 = Write-SetupEvidence $beforePath $before
    Write-Host "Observing Setup trial $trial."
    $attempt = Invoke-ClientSetup $candidate $logPath
    $attempt.trial_id = $trial
    $attempt.before_sha256 = $beforeSha256
    $null = Write-SetupEvidence $attemptPath $attempt
    if ($attempt.log_facts.reboot_required) { Write-Host 'Setup requested a restart. Resume after reboot and sign-in.' }
    else { Write-Host 'Setup exited. Complete when the result is ready to observe.' }
    return
}

$stored = Read-SetupJsonEvidence $beforePath
$before = $stored.data
$attempt = (Read-SetupJsonEvidence $attemptPath).data
$log = Read-SetupEvidenceBytes $logPath 4MB
if ($before.scenario -cne $Scenario -or $attempt.before_sha256 -cne $stored.sha256 -or
    $attempt.setup_log_sha256 -cne (Get-SetupDigest $log) -or $attempt.exit_code -isnot [long]) {
    throw 'The selected trial, original observation or Setup log differs.'
}
$attempt.log_facts = Get-ClientSetupLogFacts $attempt.exit_code ([Text.Encoding]::UTF8.GetString($log))
foreach ($key in $candidate.pins.Keys) {
    if ($before.candidate[$key] -cne $candidate.pins[$key]) { throw "The candidate changed since Setup ($key)." }
}
$witness = Read-SetupJsonEvidence $WitnessPath
$measurement = Get-Item -LiteralPath $NetworkMeasurement -Force
if ($measurement -isnot [IO.FileInfo] -or ($measurement.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
    $measurement.Length -lt 1 -or (Get-FileHash -LiteralPath $measurement.FullName -Algorithm SHA256).Hash.ToLowerInvariant() -cne
    $witness.data.measurement_sha256) {
    throw 'Expected the original matching egress measurement.'
}
$runtimes = Get-SetupRuntimeFacts
$after = [ordered]@{
    host = $hostFacts; runtimes = $runtimes; product = Get-ClientSetupProductFacts
    prerequisites = Get-SetupPrerequisiteState $runtimes $candidate.minimum_vc
}
if ($rule.outcome -ceq 'installed') {
    $finished = Read-ClientSetupTime $attempt.finished_at
    $boot = Read-ClientSetupTime $hostFacts.boot_at
    if ($attempt.log_facts.reboot_required -and $boot -le $finished) {
        throw 'Setup requested a restart. Complete the check after reboot and sign-in.'
    }
    $since = if ($boot -gt $finished) { $boot } else { $finished }
    $after.payload = Get-ClientSetupInstalledPayload
    $after.app_start = Get-ClientSetupAppStart $hostFacts $since
}
$after.observed_at = [datetimeoffset]::UtcNow.ToString('o')
$report = New-ClientSetupReport $before $attempt $after $witness.data $witness.sha256
$resultPath = Join-Path $evidenceRoot "$Scenario.json"
$null = Write-SetupEvidence $resultPath $report
$resultPath
