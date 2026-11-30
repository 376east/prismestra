#Requires -Version 7.4
[CmdletBinding(DefaultParameterSetName = 'Download')]
param(
    [ValidatePattern('\A[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+\z')][string]$Repository = '376east/prismestra',
    [Parameter(Mandatory)][ValidatePattern('\A[1-9][0-9]*\z')][string]$WorkflowId,
    [Parameter(Mandatory)][ValidatePattern('\A[1-9][0-9]*\z')][string]$RunId,
    [Parameter(Mandatory)][ValidatePattern('\A[1-9][0-9]*\z')][string]$RunAttempt,
    [Parameter(Mandatory)][ValidatePattern('\A[1-9][0-9]*\z')][string]$ArtifactId,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{64}\z')][string]$ArtifactSha256,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{40}\z')][string]$Commit,
    [Parameter(Mandatory)][ValidatePattern('\A(0|[1-9][0-9]{0,4})(?:\.(0|[1-9][0-9]{0,4})){3}\z')]
    [string]$InstallerVersion,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{64}\z')][string]$SumsSha256,
    [switch]$ForRecovery,
    [switch]$ReleaseMinimum,
    [ValidatePattern('\A[^\x00-\x20\x7f]+\z')][string]$HeadBranch = 'master',
    [Parameter(Mandatory, ParameterSetName = 'Download')][string]$OutputDirectory,
    [Parameter(Mandatory, ParameterSetName = 'Provenance')][switch]$ProvenanceOnly
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot release_minimum_evidence.ps1)
if ($ReleaseMinimum -and $ForRecovery) { throw 'Release minimum and recovery modes are mutually exclusive.' }
if ($InstallerVersion.Split('.').Where({ [int]$_ -gt 65535 }).Count) {
    throw 'Installer version fields must fit in 16 bits.'
}
$stableArtifact = $HeadBranch -ceq 'master' -and $InstallerVersion.EndsWith('.0', [StringComparison]::Ordinal)
if (!$ForRecovery -and !$stableArtifact) {
    throw 'A Stable candidate must use a .0 installer version and master.'
}

function Get-GitHubObject([string]$Route) {
    $reply = gh api --hostname github.com --method GET $Route
    if ($LASTEXITCODE -ne 0) { throw "GitHub did not return $Route." }
    $data = $reply | ConvertFrom-Json -NoEnumerate
    if ($data -isnot [pscustomobject] -or $data -is [array]) { throw "Invalid GitHub response for $Route." }
    $data
}

function Test-ExactText([object]$Value, [string]$Expected) {
    $Value -is [string] -and [string]::Equals($Value, $Expected, [StringComparison]::Ordinal)
}

function Test-GitHubId([object]$Value, [string]$Expected = '') {
    ($Value -is [long] -or $Value -is [int]) -and $Value -gt 0 -and
        (!$Expected -or (Test-ExactText ([string]$Value) $Expected))
}

function Read-CompletedStep($Job, [string]$Name) {
    $steps = @($Job.steps | Where-Object { Test-ExactText $_.name $Name })
    if ($Job.steps -isnot [array] -or $steps.Count -ne 1 -or
        -not (Test-ExactText $steps[0].status 'completed') -or
        -not (Test-ExactText $steps[0].conclusion 'success') -or
        !$steps[0].started_at -or !$steps[0].completed_at) {
        throw "Required candidate step did not succeed in the pinned attempt: $Name."
    }
    $start = [DateTimeOffset]$steps[0].started_at
    $end = [DateTimeOffset]$steps[0].completed_at
    if ($start -lt [DateTimeOffset]$Job.started_at -or $end -lt $start -or $end -gt [DateTimeOffset]$Job.completed_at) {
        throw "Candidate step times do not match the pinned job: $Name."
    }
    [pscustomobject]@{ start = $start; end = $end }
}

$repositoryId = '1450402221'
$workflowPath = '.github/workflows/windows.yml'
$attemptRoute = "repos/$Repository/actions/runs/$RunId/attempts/$RunAttempt"
$event = if ($ReleaseMinimum) { 'push' } else { 'workflow_dispatch' }

function Test-PinnedAttempt($Run, [string]$Attempt) {
    (Test-GitHubId $Run.id $RunId) -and (Test-GitHubId $Run.run_attempt $Attempt) -and
        (Test-GitHubId $Run.workflow_id $WorkflowId) -and (Test-ExactText $Run.path $workflowPath) -and
        (Test-GitHubId $Run.repository.id $repositoryId) -and (Test-GitHubId $Run.head_repository.id $repositoryId) -and
        (Test-ExactText $Run.event $event) -and (Test-ExactText $Run.head_branch $HeadBranch) -and
        (Test-ExactText $Run.head_sha $Commit) -and (Test-ExactText $Run.status 'completed')
}

function Confirm-MinimumJob($Job, [long]$Attempt, [string]$Name) {
    if (-not (Test-GitHubId $Job.run_id $RunId) -or -not (Test-GitHubId $Job.run_attempt) -or
        $Job.run_attempt -gt $Attempt -or -not (Test-GitHubId $Job.id) -or
        -not (Test-ExactText $Job.head_sha $Commit) -or -not (Test-ExactText $Job.head_branch $HeadBranch) -or
        !$Job.started_at -or !$Job.completed_at -or
        -not (Test-ExactText $Job.status 'completed') -or -not (Test-ExactText $Job.conclusion 'success') -or
        [DateTimeOffset]$Job.completed_at -lt [DateTimeOffset]$Job.started_at) {
        throw "Required release minimum job did not succeed in the pinned run: $Name."
    }
}

$run = Get-GitHubObject $attemptRoute
if (!(Test-PinnedAttempt $run $RunAttempt) -or !(Test-ExactText $run.conclusion 'success')) {
    if ($ReleaseMinimum) { throw 'Expected the pinned successful Windows CI attempt from the exact master push.' }
    throw "Expected the pinned successful Windows CI attempt dispatched from $HeadBranch for this commit."
}
if (!$run.run_started_at) { throw 'Missing the pinned Windows CI attempt start time.' }
$attemptStart = [DateTimeOffset]$run.run_started_at

# GitHub attaches artifacts to the run, so bind the artifact to the retained
# candidate job within the requested attempt as well.
$attemptJobs = Get-GitHubObject "$attemptRoute/jobs?per_page=100"
if ($attemptJobs.jobs -isnot [array]) { throw 'Invalid GitHub job list for the pinned attempt.' }
if ($ReleaseMinimum) {
    $lifecycleJobs = 'Release minimum (light-launch)', 'Release minimum (offline-launch)', 'Release minimum (stable-upgrade)'
    $retentionJob = 'Retain verified release minimum'
    $byteCheckName = 'Verify tested bytes and release minimum'
} else {
    $lifecycleJobs = 'Windows lifecycle (offline-setup)', 'Windows lifecycle (standard-user)',
        'Windows lifecycle (first-scene-one-ddp)', 'Windows lifecycle (first-scene-two-ddp)',
        'Windows lifecycle (stable-upgrade)', 'Windows lifecycle (upgrade-fixtures)'
    $retentionJob = 'Retain verified Windows candidate'
    $byteCheckName = 'Verify the tested bytes'
}
$required = @('Quick checks', 'Full software checks', 'Build Windows Setup candidate') + $lifecycleJobs + $retentionJob
$jobs = @{}
$inherited = @{}
foreach ($name in $required) {
    $matching = @($attemptJobs.jobs | Where-Object { Test-ExactText $_.name $name })
    if ($matching.Count -ne 1) { throw "Expected one required job in the pinned attempt: $name." }
    $job = $matching[0]
    if ($ReleaseMinimum) {
        Confirm-MinimumJob $job ([long]$RunAttempt) $name
        if ([DateTimeOffset]$job.started_at -lt $attemptStart -or !(Test-GitHubId $job.run_attempt $RunAttempt)) {
            if ($name -ceq $retentionJob -or [DateTimeOffset]$job.completed_at -gt $attemptStart) {
                throw "Release minimum job must run in the pinned attempt: $name."
            }
            $inherited[$name] = $job
        }
    } else {
        if (-not (Test-GitHubId $job.run_id $RunId) -or -not (Test-GitHubId $job.run_attempt $RunAttempt) -or
            -not (Test-GitHubId $job.id) -or !$job.started_at -or !$job.completed_at -or
            -not (Test-ExactText $job.status 'completed') -or -not (Test-ExactText $job.conclusion 'success')) {
            throw "Required candidate job did not succeed in the pinned attempt: $name."
        }
        # A selective retry can report reused jobs with the current run_attempt.
        $jobStart = [DateTimeOffset]$job.started_at
        if ($jobStart -lt $attemptStart -or [DateTimeOffset]$job.completed_at -lt $jobStart) {
            throw "Required candidate job timing is outside the pinned attempt: $name. Re-run all jobs."
        }
    }
    $jobs[$name] = $job
}
if ($inherited.Count) {
    # GitHub re-labels inherited successful jobs in the selected attempt's list
    # while preserving their original timestamps. The retry has its own start.
    $original = if ($RunAttempt -ceq '1') { $run } else {
        Get-GitHubObject "repos/$Repository/actions/runs/$RunId/attempts/1"
    }
    if (!(Test-PinnedAttempt $original '1') -or !$original.run_started_at -or
        [DateTimeOffset]$original.run_started_at -gt $attemptStart) {
        throw 'Could not authenticate the start of the original release minimum run.'
    }
    foreach ($name in $inherited.Keys) {
        if ([DateTimeOffset]$inherited[$name].started_at -lt [DateTimeOffset]$original.run_started_at) {
            throw "Inherited release minimum job started before the original run: $name."
        }
    }
}
$job = $jobs[$retentionJob]
$buildJob = $jobs['Build Windows Setup candidate']
$buildStarted = [DateTimeOffset]$buildJob.started_at
$build = Read-CompletedStep $buildJob 'Build the installer and lifecycle inputs'
$byteCheck = Read-CompletedStep $job $byteCheckName
$upload = Read-CompletedStep $job 'Archive the exact verified candidate'
if ($ReleaseMinimum) {
    foreach ($name in $lifecycleJobs) {
        $lifecycle = Read-CompletedStep $jobs[$name] 'Verify exact release installation'
        if ($build.end -gt [DateTimeOffset]$jobs[$name].started_at -or
            [DateTimeOffset]$buildJob.completed_at -gt $lifecycle.start -or
            [DateTimeOffset]$jobs[$name].completed_at -gt [DateTimeOffset]$job.started_at -or
            $lifecycle.end -gt $byteCheck.start) {
            throw "Release minimum timing does not follow build and precede retention: $name."
        }
    }
    foreach ($name in 'Quick checks', 'Full software checks') {
        if ([DateTimeOffset]$jobs[$name].completed_at -gt [DateTimeOffset]$job.started_at) {
            throw "Release minimum retention must follow $name."
        }
    }
    if ($byteCheck.end -gt $upload.start) { throw 'Release minimum artifact upload preceded byte verification.' }
} else {
    $editorStand = Read-CompletedStep $buildJob 'Self-test the staged Prismestra GUI'
    if ($build.end -gt $editorStand.start) {
        throw 'The native editor stand started before candidate build completion.'
    }
    foreach ($name in $lifecycleJobs + $retentionJob) {
        if ($editorStand.end -gt [DateTimeOffset]$jobs[$name].started_at) {
            throw "The native editor stand had not completed before $name."
        }
    }
    $offline = Read-CompletedStep $jobs['Windows lifecycle (offline-setup)'] 'Verify Offline Setup and uninstall without a pending restart'
    $recovery = Read-CompletedStep $jobs['Windows lifecycle (stable-upgrade)'] 'Verify interrupted Stable update recovery and pinned runtime repair'
    if ($buildStarted -gt $offline.start -or $offline.end -gt $byteCheck.start -or
        $buildStarted -gt $recovery.start -or $recovery.end -gt $byteCheck.start -or $byteCheck.end -gt $upload.start) {
        throw 'Candidate retention preceded the completed Offline lifecycle, Stable recovery or byte verification.'
    }
}

$artifactRoute = "repos/$Repository/actions/artifacts/$ArtifactId"
$artifact = Get-GitHubObject $artifactRoute
$artifactName = if ($ReleaseMinimum) {
    "prismestra-minimum-candidate-$RunAttempt-$InstallerVersion"
} elseif ($stableArtifact) {
    "prismestra-promotion-candidate-$RunAttempt-$InstallerVersion"
} else { "prismestra-verified-candidate-$RunAttempt" }
$provenance = $artifact.workflow_run
if (-not (Test-GitHubId $artifact.id $ArtifactId) -or -not (Test-ExactText $artifact.name $artifactName) -or
    -not (Test-ExactText $artifact.digest "sha256:$ArtifactSha256") -or
    -not (Test-GitHubId $provenance.id $RunId) -or -not (Test-GitHubId $provenance.repository_id $repositoryId) -or
    -not (Test-GitHubId $provenance.head_repository_id $repositoryId) -or
    -not (Test-ExactText $provenance.head_branch $HeadBranch) -or -not (Test-ExactText $provenance.head_sha $Commit)) {
    throw 'Artifact metadata does not match the pinned candidate in this run and attempt.'
}
$expires = [DateTimeOffset]$artifact.expires_at
$created = [DateTimeOffset]$artifact.created_at
if ($artifact.expired -isnot [bool] -or (!$ProvenanceOnly -and
    ($artifact.expired -or $expires -le [DateTimeOffset]::UtcNow))) {
    throw 'Candidate artifact provenance has expired.'
}
if ($created -lt $upload.start -or $created -gt $upload.end) {
    throw 'Candidate artifact was created outside the pinned attempt job.'
}
$candidateJobStartedAt = ([DateTimeOffset]$job.started_at).ToUniversalTime().ToString('o')
$buildStartedAt = $buildStarted.ToUniversalTime().ToString('o')
$expiresAt = $expires.ToUniversalTime().ToString('o')
# A retained ZIP can still be checked against authenticated metadata after its
# download expires. The caller verifies the archive against this exact digest.
if ($ProvenanceOnly) {
    if ($ReleaseMinimum) {
        [pscustomobject]@{
            candidate_job_id = [string]$job.id
            candidate_job_started_at = $candidateJobStartedAt
            build_started_at = $buildStartedAt
            artifact_expires_at = $expiresAt
        }
    }
    return
}

$root = (New-Item -ItemType Directory -Path $OutputDirectory).FullName
try {
    $archive = Join-Path $root candidate.zip
    gh api --hostname github.com --method GET "$artifactRoute/zip" > $archive
    if ($LASTEXITCODE -ne 0) { throw 'Could not download the pinned candidate artifact ZIP.' }
    $candidatePath = (New-Item -ItemType Directory -Path (Join-Path $root candidate)).FullName
    $verified = & (Join-Path $PSScriptRoot expand_promotion_archive.ps1) -Archive $archive -Directory $candidatePath `
        -ArtifactSha256 $ArtifactSha256 -Commit $Commit -SumsSha256 $SumsSha256 -InstallerVersion $InstallerVersion
    $verifiedAt = [DateTimeOffset]::UtcNow
    if ($expires -le $verifiedAt) { throw 'Candidate artifact provenance has expired.' }
    if ($ForRecovery) {
        $evidence = [ordered]@{
            setup_sha256 = $verified.SetupSha256
            commit = $Commit
            installer_version = $InstallerVersion
            manifest_sha256 = $verified.ManifestSha256
            app_sha256 = $verified.AppSha256
            backend_sha256 = $verified.BackendSha256
            artifact_sha256 = $ArtifactSha256
            sums_sha256 = $SumsSha256
            run_id = $RunId
            run_attempt = $RunAttempt
            artifact_id = $ArtifactId
            head_branch = $HeadBranch
        }
        $evidencePath = Join-Path $root recovery-setup-receipt.json
        $evidence | ConvertTo-Json | Set-Content -LiteralPath $evidencePath -Encoding utf8NoBOM
        return $evidencePath
    }
    $evidence = [ordered]@{
        scope = if ($ReleaseMinimum) { 'github_minimum_candidate_provenance_and_bytes' }
            else { 'github_candidate_provenance_and_bytes' }
        repository = $Repository
        repository_id = $repositoryId
        workflow_path = $workflowPath
        workflow_id = $WorkflowId
        run_id = $RunId
        run_attempt = $RunAttempt
        candidate_job_id = [string]$job.id
        candidate_job_started_at = $candidateJobStartedAt
        build_started_at = $buildStartedAt
        artifact_id = $ArtifactId
        artifact_sha256 = $ArtifactSha256
    }
    if ($ReleaseMinimum) {
        $minimum = Read-ReleaseMinimum (Join-Path $candidatePath 'build-receipt.json') $verified $Commit $InstallerVersion
        $evidence.baseline_setup_sha256 = $minimum.baseline_setup_sha256
        $evidence.release_minimum_sha256 = Get-ReleaseMinimumDigest $minimum
    } else {
        $evidence.offline_setup_lifecycle_verified = $true
        $evidence.native_editor_stand_verified = $true
        $evidence.stable_upgrade_recovery_verified = $true
    }
    $evidence += [ordered]@{
        artifact_expires_at = $expiresAt
        commit = $Commit
        installer_version = $InstallerVersion
        sums_sha256 = $SumsSha256
        build_receipt_sha256 = $verified.BuildReceiptSha256
        setup_sha256 = $verified.SetupSha256
        offline_setup_sha256 = $verified.OfflineSetupSha256
        install_manifest_sha256 = $verified.ManifestSha256
        offline_install_manifest_sha256 = $verified.OfflineManifestSha256
        sources_sha256 = $verified.SourcesSha256
        app_sha256 = $verified.AppSha256
        backend_sha256 = $verified.BackendSha256
        verified_at = $verifiedAt.ToString('o')
    }
    $evidencePath = Join-Path $root promotion-candidate-receipt.json
    $evidence | ConvertTo-Json | Set-Content -LiteralPath $evidencePath -Encoding utf8NoBOM
    $evidencePath
}
catch {
    Remove-Item -LiteralPath $root -Recurse -Force
    throw
}
