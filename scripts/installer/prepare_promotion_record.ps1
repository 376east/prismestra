#Requires -Version 7.4
[CmdletBinding(DefaultParameterSetName = 'Draft')]
param(
    [Parameter(Mandatory)][string]$CandidateReceipt,
    [Parameter(Mandatory)][string]$CandidateArchive,
    [Parameter(Mandatory, ParameterSetName = 'LegacyDraft')]
    [Parameter(Mandatory, ParameterSetName = 'LegacySeal')][string]$RecoverySetupRecord,
    [Parameter(ParameterSetName = 'LegacyDraft')]
    [Parameter(ParameterSetName = 'LegacySeal')][string]$RecoveryArchive,
    [Parameter(Mandatory, ParameterSetName = 'LegacyDraft')]
    [Parameter(Mandatory, ParameterSetName = 'LegacySeal')][string]$ReportsDirectory,
    [Parameter(Mandatory)][ValidatePattern('\Av(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})\z', Options = 'None')][string]$Tag,
    [Parameter(Mandatory, ParameterSetName = 'LegacyDraft')]
    [Parameter(Mandatory, ParameterSetName = 'LegacySeal')][string]$MatrixFrozenAt,
    [Parameter(Mandatory)][string]$ApprovedAt,
    [Parameter(Mandatory)][string]$OutputFile,
    [Parameter(Mandatory, ParameterSetName = 'Seal')]
    [Parameter(Mandatory, ParameterSetName = 'LegacySeal')][switch]$UseLocalTag,
    [Parameter(Mandatory, ParameterSetName = 'Seal')]
    [Parameter(Mandatory, ParameterSetName = 'LegacySeal')][string]$ApprovedDraft,
    [Parameter(Mandatory, ParameterSetName = 'Seal')]
    [Parameter(Mandatory, ParameterSetName = 'LegacySeal')]
    [ValidatePattern('\A[0-9a-f]{64}\z', Options = 'None')][string]$ApprovedDraftSha256
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot setup_client_acceptance.ps1)
. (Join-Path $PSScriptRoot promotion_tag_binding.ps1)
. (Join-Path $PSScriptRoot release_minimum_evidence.ps1)
$legacy = $PSCmdlet.ParameterSetName -clike 'Legacy*'
if ($legacy -and [string]::IsNullOrWhiteSpace($RecoveryArchive)) {
    throw 'Legacy promotion requires -RecoveryArchive.'
}
if ($PSCmdlet.ParameterSetName -clike '*Seal' -and !$UseLocalTag) {
    throw 'Sealing requires -UseLocalTag.'
}
$utf8 = [Text.UTF8Encoding]::new($false, $true)

function Get-EvidenceFile([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force
    if ($item -isnot [IO.FileInfo] -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Expected a regular evidence file.'
    }
    $item
}

function Read-BoundedBytes([string]$Path, [int]$Maximum) {
    $item = Get-EvidenceFile $Path
    $stream = [IO.File]::Open($item.FullName, 'Open', 'Read', 'Read')
    try {
        if ($stream.Length -gt $Maximum) { throw 'Evidence file exceeds the input size limit.' }
        $bytes = [byte[]]::new([int]$stream.Length)
        $stream.ReadExactly($bytes, 0, $bytes.Length)
        if ($stream.ReadByte() -ne -1) { throw 'Evidence file changed during the read.' }
        return ,$bytes
    } finally { $stream.Dispose() }
}

function Read-Document([byte[]]$Bytes) {
    $json = $utf8.GetString($Bytes)
    if ($json.Length -gt 0 -and $json[0] -eq [char]0xFEFF) { $json = $json.Substring(1) }
    [System.Text.Json.JsonDocument]::Parse($json)
}

function Read-Object([System.Text.Json.JsonElement]$Element, [string[]]$Allowed, [string]$Scope) {
    if ($Element.ValueKind -ne 'Object') { throw "Expected a JSON object for $Scope." }
    $fields = @{}
    foreach ($property in $Element.EnumerateObject()) {
        if ($property.Name -cnotin $Allowed -or $fields.ContainsKey($property.Name)) {
            throw "Unexpected or duplicate JSON property in $Scope."
        }
        $fields.Add($property.Name, $property.Value)
    }
    $fields
}

function Read-Scalars([System.Text.Json.JsonElement]$Element, [string[]]$TextFields, [string]$Scope,
    [string[]]$BooleanFields = @(), [string[]]$IntegerFields = @()) {
    $allowed = $TextFields + $BooleanFields + $IntegerFields
    $members = Read-Object $Element $allowed $Scope
    $result = [ordered]@{}
    foreach ($name in $allowed) {
        if (!$members.ContainsKey($name)) { continue }
        $value = $members[$name]
        if ($name -cin $BooleanFields -and $value.ValueKind -in @('True', 'False')) {
            $result[$name] = $value.GetBoolean()
        } elseif ($name -cin $IntegerFields -and $value.ValueKind -eq 'Number' -and
            $value.GetRawText() -cmatch '\A(?:0|[1-9][0-9]{0,4})\z' -and $value.GetInt32() -le [uint16]::MaxValue) {
            $result[$name] = $value.GetInt32()
        } elseif ($name -cin $TextFields -and $value.ValueKind -eq 'String') {
            $result[$name] = $value.GetString()
        } else { throw "Incorrect JSON type for $Scope.$name." }
    }
    $result
}

function Write-NewFile([string]$Path, [byte[]]$Bytes) {
    $options = [IO.FileStreamOptions]::new()
    $options.Mode = [IO.FileMode]::CreateNew
    $options.Access = [IO.FileAccess]::Write
    $options.Share = [IO.FileShare]::None
    if (!$IsWindows) { $options.UnixCreateMode = [IO.UnixFileMode]::UserRead -bor [IO.UnixFileMode]::UserWrite }
    $stream = [IO.File]::Open($Path, $options)
    try {
        try { $stream.Write($Bytes, 0, $Bytes.Length) } finally { $stream.Dispose() }
    } catch {
        [IO.File]::Delete($Path)
        throw
    }
}

function Confirm-PackageEvidence([string]$Path, $Pins, [hashtable]$HashFields, [string]$Mismatch) {
    $archive = Get-EvidenceFile $Path
    $reserve = [IO.Directory]::CreateTempSubdirectory('prismestra-reserve-').FullName
    try {
        $verified = & (Join-Path $PSScriptRoot expand_promotion_archive.ps1) -Archive $archive.FullName -Directory $reserve `
            -ArtifactSha256 $Pins.artifact_sha256 -Commit $Pins.commit `
            -InstallerVersion $Pins.installer_version -SumsSha256 $Pins.sums_sha256
        foreach ($property in $HashFields.Keys) {
            $field = $HashFields[$property]
            if ($verified.$property -cne $Pins[$field]) { throw "$Mismatch for $field." }
        }
        if ($Pins.scope -ceq 'github_minimum_candidate_provenance_and_bytes') {
            $minimum = Read-ReleaseMinimum (Join-Path $reserve build-receipt.json) $verified $Pins.commit $Pins.installer_version
            if ($minimum.baseline_setup_sha256 -cne $Pins.baseline_setup_sha256 -or
                (Get-ReleaseMinimumDigest $minimum) -cne $Pins.release_minimum_sha256) {
                throw 'Release minimum evidence in the candidate archive differs from the receipt.'
            }
        }
    } finally { [IO.Directory]::Delete($reserve, $true) }
}

$document = Read-Document (Read-BoundedBytes $CandidateReceipt 48KB)
try {
    $candidateFields = @('scope', 'repository', 'repository_id', 'workflow_path',
        'workflow_id', 'run_id', 'run_attempt', 'candidate_job_id', 'candidate_job_started_at', 'build_started_at',
        'artifact_id', 'artifact_sha256', 'artifact_expires_at', 'commit', 'installer_version', 'sums_sha256',
        'build_receipt_sha256', 'setup_sha256', 'offline_setup_sha256', 'install_manifest_sha256',
        'offline_install_manifest_sha256', 'sources_sha256', 'app_sha256', 'backend_sha256', 'verified_at')
    $candidateFlags = @()
    if ($legacy) {
        $candidateFlags = @('offline_setup_lifecycle_verified', 'native_editor_stand_verified', 'stable_upgrade_recovery_verified')
    } else { $candidateFields += 'baseline_setup_sha256', 'release_minimum_sha256' }
    $candidate = Read-Scalars $document.RootElement $candidateFields 'candidate receipt' $candidateFlags
} finally { $document.Dispose() }

function New-LegacyPromotionRecord {
    $document = Read-Document (Read-BoundedBytes $RecoverySetupRecord 48KB)
    try {
        $recoveryPin = $document.RootElement.Clone()
        $recovery = Read-Scalars $recoveryPin @('setup_sha256', 'commit', 'installer_version',
            'manifest_sha256', 'app_sha256', 'backend_sha256', 'artifact_sha256', 'sums_sha256',
            'run_id', 'run_attempt', 'artifact_id', 'head_branch') 'recovery Setup record'
    } finally { $document.Dispose() }

    $receiptFields = 'scenario', 'result', 'outcome', 'source', 'family', 'variant', 'platform', 'os_build',
        'original_account', 'elevation', 'reboot', 'previous_setup_sha256', 'tested_at', 'valid_until',
        'commit', 'artifact_id', 'artifact_sha256', 'installer_sha256', 'manifest_sha256', 'app_sha256', 'backend_sha256',
        'webview2_before', 'vc_runtime_before', 'egress', 'target_profile', 'effective_uninstaller_account',
        'offline_binding', 'live_binding_removal',
        'editors', 'transports', 'recovery_setup_sha256', 'recovery_commit', 'recovery_installer_version'
    $reportRoot = Get-Item -LiteralPath $ReportsDirectory -Force
    if ($reportRoot -isnot [IO.DirectoryInfo] -or ($reportRoot.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Expected a regular original reports directory.'
    }
    $reports = @(Get-ChildItem -LiteralPath $reportRoot.FullName -File -Force | Where-Object Extension -IEQ '.json' |
        Select-Object -First 65)
    if ($reports.Count -eq 0 -or $reports.Count -gt 64) { throw 'Expected between one and 64 original report files.' }
    $cleanSetupScenarios = Get-CleanSetupScenarios
    $receipts = [Collections.Generic.SortedDictionary[string, object]]::new([StringComparer]::Ordinal)
    foreach ($report in $reports) {
        if ($report.Name -cnotmatch '\A[a-z0-9]+(?:-[a-z0-9]+)*\.json\z') { throw 'Expected a canonical scenario report basename.' }
        $bytes = Read-BoundedBytes $report.FullName 1MB
        $document = Read-Document $bytes
        try {
            $envelope = Read-Object $document.RootElement @('schema', 'receipt', 'observations', 'physical_observations',
                'uninstall_observations', 'recovery_observations') $report.Name
            if (!$envelope.ContainsKey('schema') -or $envelope.schema.ValueKind -ne 'Number' -or
                $envelope.schema.GetRawText() -cne '1' -or !$envelope.ContainsKey('receipt')) {
                throw "Expected schema 1 and a receipt in $($report.Name)."
            }
            $receipt = Read-Scalars $envelope.receipt $receiptFields $report.Name @('reboot_required') @('setup_exit_code')
            if ($receipt.scenario -cne $report.BaseName -or $receipts.ContainsKey($report.BaseName)) {
                throw 'Expected one original report per matching scenario basename.'
            }
            if ($cleanSetupScenarios.Contains($receipt.scenario)) {
                if (!$envelope.ContainsKey('observations')) { throw "Missing clean Setup observations: $($receipt.scenario)." }
                try { Assert-CleanSetupObservations $envelope.observations $receipt }
                catch { throw "Invalid clean Setup observations: $($receipt.scenario). $($_.Exception.Message)" }
            }
            if ($envelope.ContainsKey('physical_observations')) {
                $scope = "$($report.Name).physical_observations"
                $physical = $envelope.physical_observations
                if ($physical.ValueKind -ne 'Object') { throw "Expected a JSON object for $scope." }
                $keys = @($physical.EnumerateObject() | Select-Object -First 6 -ExpandProperty Name)
                if ($keys.Count -gt 5 -or @($keys -cnotmatch '\A[a-z][a-z0-9_]{0,63}\z').Count) {
                    throw "Invalid JSON property in $scope."
                }
                # The protected validator checks the exact scenario-specific key set and values.
                $receipt.physical_observations = Read-Scalars $physical @() $scope $keys
            }
            if ($envelope.ContainsKey('uninstall_observations')) {
                if ($receipt.scenario -cne 'uninstall-other-profile') {
                    throw "Unexpected uninstall observations: $($receipt.scenario)."
                }
                $receipt.uninstall_observations = Read-UninstallOtherProfileObservations $envelope.uninstall_observations $envelope.receipt
            } elseif ($receipt.scenario -ceq 'uninstall-other-profile') {
                throw 'Missing uninstall observations: uninstall-other-profile.'
            }
            if ($envelope.ContainsKey('recovery_observations')) {
                if ($receipt.scenario -cne 'recovery-upgrade-compatible') {
                    throw "Unexpected recovery observations: $($receipt.scenario)."
                }
                $receipt.recovery_observations = Read-RecoveryUpgradeObservations $envelope.recovery_observations $envelope.receipt $recoveryPin
            } elseif ($receipt.scenario -ceq 'recovery-upgrade-compatible') {
                throw 'Missing recovery observations: recovery-upgrade-compatible.'
            }
            $receipt.evidence_sha256 = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
            $receipts.Add($receipt.scenario, $receipt)
        } finally { $document.Dispose() }
    }

    $baseline = Get-Content -LiteralPath (Join-Path $PSScriptRoot stable-upgrade-baseline.lock.json) -Raw | ConvertFrom-Json
    [ordered]@{
        schema = 1; tag = $Tag; candidate = $candidate; recovery_setup = $recovery
        baseline_setup_sha256 = $baseline.sha256; matrix_frozen_at = $MatrixFrozenAt; approved_at = $ApprovedAt
        receipts = @($receipts.Values)
    }
}

$record = if ($legacy) { New-LegacyPromotionRecord } else {
    [ordered]@{ schema = 2; tag = $Tag; candidate = $candidate; approved_at = $ApprovedAt }
}
$recordBytes = $utf8.GetBytes((ConvertTo-Json -InputObject $record -Depth 6 -Compress))
$parameters = @{ Tag = $Tag; Commit = $candidate.commit }
if ($UseLocalTag) {
    $approvedBytes = Read-BoundedBytes $ApprovedDraft 48KB
    $approvedHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($approvedBytes)).ToLowerInvariant()
    if ($approvedHash -cne $ApprovedDraftSha256) { throw 'Approved pre-tag draft SHA-256 differs from the supplied pin.' }
    if (![Collections.StructuralComparisons]::StructuralEqualityComparer.Equals($recordBytes, $approvedBytes)) {
        throw 'Prepared evidence differs from the approved pre-tag draft.'
    }
    $tagObject = git rev-parse --verify "refs/tags/$Tag"
    if ($LASTEXITCODE -ne 0 -or $tagObject -cnotmatch '\A[0-9a-f]{40}\z') { throw 'Could not resolve the exact local release tag.' }
    $type = git cat-file -t $tagObject
    if ($LASTEXITCODE -ne 0 -or $type -cne 'tag') { throw 'The release requires an annotated local tag.' }
    $tagCommit, $head = git rev-parse "${tagObject}^{commit}" HEAD
    if ($LASTEXITCODE -ne 0 -or $tagCommit -cne $candidate.commit -or $head -cne $candidate.commit) {
        throw 'The local tag and checkout must match the candidate commit.'
    }
    $tagContents = git cat-file tag $tagObject
    if ($LASTEXITCODE -ne 0) { throw 'Could not read the exact local tag annotation.' }
    $tagParts = ($tagContents -join "`n") -split "`n`n", 2
    if ($tagParts.Count -ne 2 -or $tagParts[0] -cnotmatch '(?m)^tagger .+ ([0-9]+) [+-][0-9]{4}$') {
        throw 'The annotated release tag must have a dated tagger and message.'
    }
    Confirm-PromotionTagChronology ([datetimeoffset]$ApprovedAt) ([long]$Matches[1])
    if ((Get-PromotionDraftPinFromTagMessage $tagParts[1]) -cne $approvedHash) {
        throw 'The annotated tag pins a different approved promotion draft.'
    }
    $parameters.TagObject = $tagObject
    $approvedJson = $utf8.GetString($approvedBytes)
    $recordBytes = $utf8.GetBytes($approvedJson.Substring(0, $approvedJson.Length - 1) +
        ',"tag_object":"' + $tagObject + '"}')
} else { $parameters.BeforeTagCreation = $true }

$provider = $drive = $null
$destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputFile, [ref]$provider, [ref]$drive)
if ($provider.Name -cne 'FileSystem') { throw 'Expected a filesystem output path.' }
$validationFile = Join-Path ([IO.Path]::GetTempPath()) "prismestra-promotion-$([guid]::NewGuid()).json"
Write-NewFile $validationFile $recordBytes
try {
    $null = & (Join-Path $PSScriptRoot verify_promotion_record.ps1) -Path $validationFile @parameters
    if (!$UseLocalTag -and $legacy) {
        $recovery = $record.recovery_setup
        $null = & (Join-Path $PSScriptRoot verify_promotion_candidate.ps1) -ForRecovery -ProvenanceOnly `
            -Repository $candidate.repository -WorkflowId $candidate.workflow_id -RunId $recovery.run_id `
            -RunAttempt $recovery.run_attempt -ArtifactId $recovery.artifact_id -HeadBranch $recovery.head_branch `
            -ArtifactSha256 $recovery.artifact_sha256 -Commit $recovery.commit `
            -InstallerVersion $recovery.installer_version -SumsSha256 $recovery.sums_sha256
    } elseif (!$UseLocalTag) {
        $observed = & (Join-Path $PSScriptRoot verify_promotion_candidate.ps1) -ReleaseMinimum -ProvenanceOnly `
            -Repository $candidate.repository -WorkflowId $candidate.workflow_id -RunId $candidate.run_id `
            -RunAttempt $candidate.run_attempt -ArtifactId $candidate.artifact_id -ArtifactSha256 $candidate.artifact_sha256 `
            -Commit $candidate.commit -InstallerVersion $candidate.installer_version -SumsSha256 $candidate.sums_sha256
        foreach ($field in 'candidate_job_id', 'candidate_job_started_at', 'build_started_at', 'artifact_expires_at') {
            if ($observed.$field -cne $candidate[$field]) {
                throw "The live candidate provenance differs from the receipt ($field)."
            }
        }
    }
    Confirm-PackageEvidence $CandidateArchive $candidate @{
        BuildReceiptSha256 = 'build_receipt_sha256'
        SetupSha256 = 'setup_sha256'
        OfflineSetupSha256 = 'offline_setup_sha256'
        ManifestSha256 = 'install_manifest_sha256'
        OfflineManifestSha256 = 'offline_install_manifest_sha256'
        SourcesSha256 = 'sources_sha256'
        AppSha256 = 'app_sha256'
        BackendSha256 = 'backend_sha256'
    } 'Candidate archive differs from the receipt'
    if ($legacy) {
        Confirm-PackageEvidence $RecoveryArchive $record.recovery_setup @{
            SetupSha256 = 'setup_sha256'
            ManifestSha256 = 'manifest_sha256'
            AppSha256 = 'app_sha256'
            BackendSha256 = 'backend_sha256'
        } 'Recovery archive differs from the record'
    }

    Write-NewFile $destination $recordBytes
    $destination
} finally { [IO.File]::Delete($validationFile) }
