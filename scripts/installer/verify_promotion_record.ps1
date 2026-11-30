#Requires -Version 7.4
[CmdletBinding(DefaultParameterSetName = 'Tagged')]
param(
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory)][ValidatePattern('\Av(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})\z', Options = 'None')][string]$Tag,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{40}\z', Options = 'None')][string]$Commit,
    [Parameter(Mandatory, ParameterSetName = 'Tagged')]
    [ValidatePattern('\A[0-9a-f]{40}\z', Options = 'None')][string]$TagObject,
    [Parameter(ParameterSetName = 'Tagged')][switch]$VerifyExisting,
    [Parameter(Mandatory, ParameterSetName = 'BeforeTagCreation')][switch]$BeforeTagCreation
)

$ErrorActionPreference = 'Stop'
function Test-ExactText($Value, [string]$Expected) {
    $Value -is [string] -and [string]::Equals($Value, $Expected, [StringComparison]::Ordinal)
}

function Test-TextChoice($Value, [string[]]$Allowed) {
    $Value -is [string] -and [array]::IndexOf($Allowed, $Value) -ge 0
}

function Assert-RecordObject([System.Text.Json.JsonElement]$Value, [string]$Field) {
    if ($Value.ValueKind -ne 'Object') { throw "Expected a JSON object for $Field." }
    $names = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($property in $Value.EnumerateObject()) {
        if ($property.Name -cnotmatch '\A[a-z][a-z0-9_]*\z' -or !$names.Add($property.Name)) {
            throw "Invalid or duplicate JSON property in $Field."
        }
    }
}

function Assert-RawTimes([System.Text.Json.JsonElement]$Object, [string]$Scope, [string[]]$Fields) {
    foreach ($name in $Fields) {
        $value = [System.Text.Json.JsonElement]::new()
        if (!$Object.TryGetProperty($name, [ref]$value) -or $value.ValueKind -ne 'String' -or
            $value.GetString() -cnotmatch '\A[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,7})?(?:Z|\+00:00)\z') {
            throw "Invalid UTC time in $Scope.$name."
        }
    }
}

function Read-Time($Value, [string]$Field) {
    # PowerShell 7.4 parses timestamps during conversion. Their original UTC text
    # is checked before conversion so an offset or unspecified time cannot pass.
    if ($Value -is [datetime]) { return [datetimeoffset]$Value.ToUniversalTime() }
    $parsed = [datetimeoffset]::MinValue
    if (![datetimeoffset]::TryParse($Value, [Globalization.CultureInfo]::InvariantCulture,
            [Globalization.DateTimeStyles]::None, [ref]$parsed)) {
        throw "Invalid UTC time in $Field."
    }
    $parsed
}

$required = [ordered]@{}
# Injected failures can include more than one Setup run. Their exit code belongs
# to the final attempt, while reboot_required covers all attempts.
$setupOutcomes = @{
    'upgrade-same-owner' = 'installed'
    'upgrade-post-replacement-recovery' = 'installed'
    'upgrade-repair-missing-runtime' = 'installed'
    'recovery-upgrade-compatible' = 'installed'
    'upgrade-different-owner' = 'refused'
    'upgrade-alternate-elevation' = 'refused'
    'upgrade-task-conflict' = 'refused'
    'upgrade-incomplete-intent' = 'installed'
    'upgrade-task-failure' = 'installed'
}
foreach ($scenario in $setupOutcomes.Keys) {
    $required[$scenario] = @{ source = 'windows-client'; variant = 'light'; outcome = 'scenario-verified' }
}
$recoveryOutcomes = @{
    'upgrade-incomplete-intent' = 'interrupted-intent-reconciled-and-install-verified'
    'upgrade-task-failure' = 'task-failed-then-retry-verified'
}
foreach ($scenario in $recoveryOutcomes.Keys) {
    $required[$scenario].outcome = $recoveryOutcomes[$scenario]
}
. (Join-Path $PSScriptRoot setup_client_acceptance.ps1)
$cleanSetupScenarios = Get-CleanSetupScenarios
foreach ($scenario in $cleanSetupScenarios.Keys) {
    $rule = $cleanSetupScenarios[$scenario]
    $setupOutcomes[$scenario] = if ($rule.outcome -ceq 'installed') { 'installed' } else { 'refused' }
    $required[$scenario] = $rule
}
$physicalFields = @{
    'direct-before-sdk-find-and-apply' = @('direct_output_visible_before_find', 'find_preserved_direct_owner',
        'apply_preserved_direct_owner', 'independent_output_continued')
    'sdk-before-direct-retirement-and-restart' = @('sdk_output_visible_before_handoff', 'direct_blocked_until_sdk_retired',
        'direct_blocked_after_restart_with_sdk_retirement_pending', 'direct_output_visible_after_verified_retirement')
    'pending-handoff-cancel-and-timeout' = @('cancel_preserved_previous_owner', 'timeout_preserved_previous_owner',
        'independent_output_continued')
    'same-dimm-two-paths' = @('same_physical_dimm_identified_independently', 'one_writer_enforced',
        'dimm_output_visible', 'cooling_unchanged')
    'supported-openrgb-reconnect' = @('output_unavailable_during_disconnect', 'same_physical_controller_verified_after_reconnect',
        'layout_verified_after_reconnect', 'output_visible_after_reconnect')
    'physical-output-after-sign-in' = @('normal_sign_in_started_resident', 'saved_scene_visible_without_opening_editor',
        'cooling_unchanged')
}

if ((Get-Item -LiteralPath $Path).Length -gt 48KB) { throw 'Promotion record exceeds the protected input size.' }
$json = Get-Content -LiteralPath $Path -Raw
$document = [System.Text.Json.JsonDocument]::Parse($json)
try {
    $root = $document.RootElement
    Assert-RecordObject $root 'promotion record'
    $schema = [System.Text.Json.JsonElement]::new()
    if (!$root.TryGetProperty('schema', [ref]$schema) -or $schema.ValueKind -ne 'Number' -or
        $schema.GetRawText() -cnotin @('1', '2')) { throw 'Expected promotion record schema integer 1 or 2.' }
    $minimum = $schema.GetRawText() -ceq '2'
    Assert-RawTimes $root 'promotion record' @('approved_at')
    $rawCandidate = [System.Text.Json.JsonElement]::new()
    if (!$root.TryGetProperty('candidate', [ref]$rawCandidate)) { throw 'Missing the protected candidate object.' }
    Assert-RecordObject $rawCandidate 'candidate'
    Assert-RawTimes $rawCandidate 'candidate' @('build_started_at', 'candidate_job_started_at', 'verified_at', 'artifact_expires_at')
    if ($minimum) {
        $recordFields = 'schema', 'tag', 'tag_object', 'candidate', 'approved_at'
        $candidateFields = 'scope', 'repository', 'repository_id', 'workflow_path', 'workflow_id', 'run_id',
            'run_attempt', 'candidate_job_id', 'candidate_job_started_at', 'build_started_at', 'artifact_id',
            'artifact_sha256', 'artifact_expires_at', 'commit', 'installer_version', 'sums_sha256',
            'build_receipt_sha256', 'setup_sha256', 'offline_setup_sha256', 'install_manifest_sha256',
            'offline_install_manifest_sha256', 'sources_sha256', 'app_sha256', 'backend_sha256', 'verified_at',
            'baseline_setup_sha256', 'release_minimum_sha256'
        foreach ($name in ($root.EnumerateObject() | ForEach-Object Name)) {
            if ($name -cnotin $recordFields) { throw "Unexpected release minimum record field: $name." }
        }
        foreach ($name in ($rawCandidate.EnumerateObject() | ForEach-Object Name)) {
            if ($name -cnotin $candidateFields) { throw "Unexpected release minimum candidate field: $name." }
        }
    } else {
        Assert-RawTimes $root 'promotion record' @('matrix_frozen_at')
        $rawRecovery = [System.Text.Json.JsonElement]::new()
        if (!$root.TryGetProperty('recovery_setup', [ref]$rawRecovery)) { throw 'Missing the pinned recovery Setup.' }
        Assert-RecordObject $rawRecovery 'recovery_setup'
        $recoveryFields = @($rawRecovery.EnumerateObject() | ForEach-Object Name)
        $legacyRecoveryPin = $VerifyExisting -and ('manifest_sha256', 'app_sha256', 'backend_sha256' |
            Where-Object { $_ -cin $recoveryFields }).Count -eq 0
        $rawReceipts = [System.Text.Json.JsonElement]::new()
        if (!$root.TryGetProperty('receipts', [ref]$rawReceipts) -or $rawReceipts.ValueKind -ne 'Array') {
            throw 'Expected the normalized acceptance receipts array.'
        }
        foreach ($rawReceipt in $rawReceipts.EnumerateArray()) {
            Assert-RecordObject $rawReceipt 'acceptance receipt'
            $scenario = [System.Text.Json.JsonElement]::new()
            $scope = if ($rawReceipt.TryGetProperty('scenario', [ref]$scenario) -and $scenario.ValueKind -eq 'String' -and
                $scenario.GetString() -cmatch '\A[a-z0-9-]+\z') { $scenario.GetString() } else { 'acceptance receipt' }
            Assert-RawTimes $rawReceipt $scope @('tested_at', 'valid_until')
            $observations = [System.Text.Json.JsonElement]::new()
            $physical = if ($physicalFields.ContainsKey($scope)) {
                @('ordinary_installed_resident_observed') + $physicalFields[$scope]
            }
            if ($rawReceipt.TryGetProperty('physical_observations', [ref]$observations)) {
                if (!$physical) { throw "Unexpected physical observations: $scope." }
                Assert-RecordObject $observations "$scope.physical_observations"
                if (@($observations.EnumerateObject()).Count -ne $physical.Count) {
                    throw "Expected the exact physical observation fields: $scope."
                }
                foreach ($field in $physical) {
                    $value = [System.Text.Json.JsonElement]::new()
                    if (!$observations.TryGetProperty($field, [ref]$value) -or $value.ValueKind -ne 'True') {
                        throw "Physical observation must be true: $scope ($field)."
                    }
                }
            } elseif ($physical -and !$VerifyExisting) {
                throw "Missing physical observations: $scope."
            }
            if ($rawReceipt.TryGetProperty('uninstall_observations', [ref]$observations)) {
                if ($scope -cne 'uninstall-other-profile') { throw "Unexpected uninstall observations: $scope." }
                $null = Read-UninstallOtherProfileObservations $observations $rawReceipt
            } elseif ($scope -ceq 'uninstall-other-profile' -and !$VerifyExisting) {
                throw 'Missing uninstall observations: uninstall-other-profile.'
            }
            if ($rawReceipt.TryGetProperty('recovery_observations', [ref]$observations)) {
                if ($scope -cne 'recovery-upgrade-compatible') { throw "Unexpected recovery observations: $scope." }
                $null = Read-RecoveryUpgradeObservations $observations $rawReceipt $rawRecovery
            } elseif ($scope -ceq 'recovery-upgrade-compatible' -and !$legacyRecoveryPin) {
                throw 'Missing recovery observations: recovery-upgrade-compatible.'
            }
            if ($setupOutcomes.ContainsKey($scope)) {
                $exitCode = [System.Text.Json.JsonElement]::new()
                $restartFlag = [System.Text.Json.JsonElement]::new()
                $hasExitCode = $rawReceipt.TryGetProperty('setup_exit_code', [ref]$exitCode)
                $hasRestartFlag = $rawReceipt.TryGetProperty('reboot_required', [ref]$restartFlag)
                if ($VerifyExisting -and !$hasExitCode -and !$hasRestartFlag) { continue }
                if (!$hasExitCode -or $exitCode.ValueKind -ne 'Number' -or
                    $exitCode.GetRawText() -cnotmatch '\A(?:0|[1-9][0-9]{0,4})\z' -or $exitCode.GetInt32() -gt [uint16]::MaxValue -or
                    !$hasRestartFlag -or $restartFlag.ValueKind -notin @('True', 'False')) {
                    throw "Invalid or missing Setup exit code and reboot flag: $scope."
                }
            }
        }
    }
}
finally { $document.Dispose() }

$record = ConvertFrom-Json -InputObject $json -AsHashtable -NoEnumerate
$candidate = $record.candidate
$version = $Tag.Substring(1) + '.0'
$tagMatches = if ($PSCmdlet.ParameterSetName -ceq 'BeforeTagCreation') { !$record.ContainsKey('tag_object') } else {
    Test-ExactText $record.tag_object $TagObject
}
$scope = if ($minimum) { 'github_minimum_candidate_provenance_and_bytes' } else { 'github_candidate_provenance_and_bytes' }
if ($version.Split('.').Where({[int]$_ -gt 65535}).Count -or
    !(Test-ExactText $record.tag $Tag) -or !$tagMatches -or
    !(Test-ExactText $candidate.scope $scope) -or
    !(Test-ExactText $candidate.repository '376east/prismestra') -or
    !(Test-ExactText $candidate.repository_id '1450402221') -or
    !(Test-ExactText $candidate.workflow_path '.github/workflows/windows.yml') -or
    !(Test-ExactText $candidate.commit $Commit) -or !(Test-ExactText $candidate.installer_version $version)) {
    throw 'The protected record must describe this exact stable tag and candidate.'
}
foreach ($name in 'workflow_id', 'run_id', 'run_attempt', 'candidate_job_id', 'artifact_id') {
    if ($candidate[$name] -isnot [string] -or $candidate[$name] -cnotmatch '\A[1-9][0-9]*\z') {
        throw "Missing exact candidate provenance field: $name."
    }
}
foreach ($name in 'artifact_sha256', 'sums_sha256', 'setup_sha256', 'offline_setup_sha256',
    'install_manifest_sha256', 'offline_install_manifest_sha256', 'sources_sha256', 'app_sha256', 'backend_sha256') {
    if ($candidate[$name] -isnot [string] -or $candidate[$name] -cnotmatch '\A[0-9a-f]{64}\z') {
        throw "Missing candidate digest: $name."
    }
}
if (($minimum -or !$VerifyExisting -or $candidate.ContainsKey('build_receipt_sha256')) -and
    ($candidate.build_receipt_sha256 -isnot [string] -or $candidate.build_receipt_sha256 -cnotmatch '\A[0-9a-f]{64}\z')) {
    throw 'Missing candidate digest: build_receipt_sha256.'
}
$buildStarted = Read-Time $candidate.build_started_at 'build_started_at'
$started = Read-Time $candidate.candidate_job_started_at 'candidate_job_started_at'
$verified = Read-Time $candidate.verified_at 'candidate.verified_at'
$expires = Read-Time $candidate.artifact_expires_at 'candidate.artifact_expires_at'
$approved = Read-Time $record.approved_at 'approved_at'
$now = [datetimeoffset]::UtcNow
if ($minimum) {
    foreach ($name in 'baseline_setup_sha256', 'release_minimum_sha256') {
        if ($candidate[$name] -isnot [string] -or $candidate[$name] -cnotmatch '\A[0-9a-f]{64}\z') {
            throw "Missing candidate digest: $name."
        }
    }
    if (!$VerifyExisting) {
        $pin = Get-Content -LiteralPath (Join-Path $PSScriptRoot stable-upgrade-baseline.lock.json) -Raw | ConvertFrom-Json
        if (!(Test-ExactText $pin.sha256 $candidate.baseline_setup_sha256)) {
            throw 'The release minimum baseline differs from the checkout upgrade pin.'
        }
    }
    if ($buildStarted -gt $started -or $started -gt $verified -or $verified -ge $expires -or
        $approved -lt $verified -or $approved -gt $now) {
        throw 'Promotion chronology does not bind the verified release minimum candidate.'
    }
    return $record
}
if ($candidate.stable_upgrade_recovery_verified -isnot [bool] -or !$candidate.stable_upgrade_recovery_verified) {
    throw 'The protected candidate lacks verified stable upgrade recovery.'
}
if ((!$VerifyExisting -or $candidate.ContainsKey('offline_setup_lifecycle_verified')) -and
    ($candidate.offline_setup_lifecycle_verified -isnot [bool] -or !$candidate.offline_setup_lifecycle_verified)) {
    throw 'The protected candidate lacks verified Offline Setup lifecycle evidence.'
}
if ((!$VerifyExisting -or $candidate.ContainsKey('native_editor_stand_verified')) -and
    ($candidate.native_editor_stand_verified -isnot [bool] -or !$candidate.native_editor_stand_verified)) {
    throw 'The protected candidate lacks verified native editor stand evidence.'
}
$recovery = $record.recovery_setup
$recoveryRunFields = 'run_id', 'run_attempt', 'artifact_id'
$hasRecoveryProvenance = ($recoveryRunFields + 'head_branch').Where({ $recovery.ContainsKey($_) }).Count -gt 0
if (!$VerifyExisting -or $hasRecoveryProvenance) {
    foreach ($name in $recoveryRunFields) {
        if ($recovery[$name] -isnot [string] -or $recovery[$name] -cnotmatch '\A[1-9][0-9]*\z') {
            throw "Missing recovery artifact provenance: $name."
        }
    }
    if ($recovery.head_branch -isnot [string] -or $recovery.head_branch -cnotmatch '\A[^\x00-\x20\x7f]+\z') {
        throw 'Missing recovery artifact provenance: head_branch.'
    }
}
if (!$VerifyExisting -or $recovery.ContainsKey('artifact_sha256') -or $recovery.ContainsKey('sums_sha256')) {
    foreach ($name in 'artifact_sha256', 'sums_sha256') {
        if ($recovery[$name] -isnot [string] -or $recovery[$name] -cnotmatch '\A[0-9a-f]{64}\z') {
            throw "Missing recovery archive digest: $name."
        }
    }
}
if ($recovery.setup_sha256 -isnot [string] -or $recovery.setup_sha256 -cnotmatch '\A[0-9a-f]{64}\z' -or
    (Test-ExactText $recovery.setup_sha256 $candidate.setup_sha256) -or
    (Test-ExactText $recovery.setup_sha256 $candidate.offline_setup_sha256) -or
    $recovery.commit -isnot [string] -or $recovery.commit -cnotmatch '\A[0-9a-f]{40}\z' -or
    $recovery.installer_version -isnot [string] -or
    $recovery.installer_version -cnotmatch '\A(0|[1-9][0-9]{0,4})(?:\.(0|[1-9][0-9]{0,4})){3}\z' -or
    $recovery.installer_version.Split('.').Where({ [int]$_ -gt 65535 }).Count -or
    [version]$recovery.installer_version -le [version]$version) {
    throw 'Expected the exact recovery Setup digest, commit and higher installer version.'
}
$baseline = $record.baseline_setup_sha256
if ($baseline -isnot [string] -or $baseline -cnotmatch '\A[0-9a-f]{64}\z') {
    throw 'Missing the exact previous stable Setup digest.'
}
if (!$VerifyExisting) {
    $pin = Get-Content -LiteralPath (Join-Path $PSScriptRoot stable-upgrade-baseline.lock.json) -Raw | ConvertFrom-Json
    if (!(Test-ExactText $pin.sha256 $baseline)) { throw 'The acceptance baseline differs from the checkout upgrade pin.' }
}
$frozen = Read-Time $record.matrix_frozen_at 'matrix_frozen_at'
if ($frozen -gt $buildStarted -or $buildStarted -gt $started -or $started -gt $verified -or $verified -ge $expires -or
    $approved -lt $verified -or $approved -gt $now) {
    throw 'Promotion chronology does not bind a frozen matrix and retained candidate.'
}

foreach ($scenario in 'uninstall-other-profile', 'profile-apply-save-restart', 'profile-draft-return', 'profile-import-json-zip',
    'rename-keeps-output', 'route-change-keeps-other-outputs', 'connection-layout-confirmation',
    'openrgb-recovery-with-malformed-neighbor') {
    $required[$scenario] = @{ source = 'windows-client'; variant = 'light'; outcome = 'scenario-verified' }
}
$required['upgrade-same-owner'].original_account = 'installed-owner'
$required['upgrade-same-owner'].elevation = 'same-account'
$required['upgrade-different-owner'].original_account = 'different-user'
$required['upgrade-different-owner'].outcome = 'owner-rejected-no-changes'
$required['upgrade-alternate-elevation'].original_account = 'installed-owner'
$required['upgrade-alternate-elevation'].elevation = 'alternate-account'
$required['upgrade-alternate-elevation'].outcome = 'owner-rejected-no-changes'
$required['upgrade-task-conflict'].outcome = 'conflict-rejected-no-changes'
$required['upgrade-post-replacement-recovery'].reboot = 'verified-after-sign-in'
$required['uninstall-other-profile'].target_profile = 'signed-out'
$required['uninstall-other-profile'].effective_uninstaller_account = 'different-user'
$required['uninstall-other-profile'].outcome = 'owned-startup-removed-foreign-values-and-data-preserved'
$required['profile-apply-save-restart'].offline_binding = 'accepted-binding-preserved'
$required['profile-draft-return'].live_binding_removal = 'restored-on-return'
$required['profile-import-json-zip'].editors = 'win32-and-webview2'
$required['profile-import-json-zip'].outcome = 'preview-then-explicit-apply'
$required['connection-layout-confirmation'].transports = 'openrgb-wled-surplife'
$required['recovery-upgrade-compatible'].previous_setup_sha256 = $candidate.setup_sha256
$required['recovery-upgrade-compatible'].recovery_setup_sha256 = $recovery.setup_sha256
$required['recovery-upgrade-compatible'].recovery_commit = $recovery.commit
$required['recovery-upgrade-compatible'].recovery_installer_version = $recovery.installer_version
$required['recovery-upgrade-compatible'].outcome = 'compatible-profile-policy-task-and-verified-payload'
foreach ($scenario in $physicalFields.Keys) {
    $required[$scenario] = @{ source = 'physical-hardware'; variant = 'light'; outcome = 'scenario-verified' }
}

$seen = @{}
foreach ($receipt in $record.receipts) {
    $id = $receipt.scenario
    if (!(Test-TextChoice $id @($required.Keys)) -or $seen.ContainsKey($id)) {
        throw 'Unknown or duplicate acceptance scenario.'
    }
    $seen[$id] = $true
    $rule = $required[$id]
    $installer = if ($rule.variant -eq 'light') { $candidate.setup_sha256 } else { $candidate.offline_setup_sha256 }
    $manifest = if ($rule.variant -eq 'light') { $candidate.install_manifest_sha256 } else { $candidate.offline_install_manifest_sha256 }
    $expected = @{
        result = 'passed'
        commit = $Commit
        artifact_id = $candidate.artifact_id
        artifact_sha256 = $candidate.artifact_sha256
        installer_sha256 = $installer
        manifest_sha256 = $manifest
        app_sha256 = $candidate.app_sha256
        backend_sha256 = $candidate.backend_sha256
    }
    foreach ($key in $expected.Keys) {
        if (!(Test-ExactText $receipt[$key] $expected[$key])) {
            throw "Incomplete or different candidate evidence: $id ($key)."
        }
    }
    if ($receipt.evidence_sha256 -isnot [string] -or $receipt.evidence_sha256 -cnotmatch '\A[0-9a-f]{64}\z') {
        throw "Missing original report digest: $id."
    }
    $legacyRecoveryOutcome = $VerifyExisting -and $recoveryOutcomes.ContainsKey($id) -and
        (Test-ExactText $receipt.outcome 'scenario-verified')
    foreach ($key in $rule.Keys) {
        if ($key -eq 'base_build' -or ($key -eq 'outcome' -and $legacyRecoveryOutcome)) { continue }
        if ($key -ceq 'effective_uninstaller_account' -and $VerifyExisting -and !$receipt.ContainsKey($key)) { continue }
        if (!(Test-ExactText $receipt[$key] $rule[$key])) {
            throw "Incorrect acceptance conditions for $id ($key)."
        }
    }
    if ($receipt.os_build -isnot [string] -or $receipt.os_build -cnotmatch '\A10\.0\.([0-9]{5})(?:\.[0-9]{1,6})?\z') {
        throw "Expected a client Windows build for $id."
    }
    $build = [int]$Matches[1]
    if (($rule.ContainsKey('base_build') -and $build -ne $rule.base_build) -or
        !(Test-ExactText $receipt.platform 'windows-client-x64') -or
        ((Test-ExactText $receipt.family 'windows-10') -and ($build -lt 18362 -or $build -gt 19045)) -or
        ((Test-ExactText $receipt.family 'windows-11') -and $build -lt 22000) -or
        !(Test-TextChoice $receipt.family @('windows-10', 'windows-11')) -or
        !(Test-TextChoice $receipt.original_account @('standard-user', 'installed-owner', 'different-user')) -or
        !(Test-TextChoice $receipt.elevation @('same-account', 'alternate-account', 'none')) -or
        (!$VerifyExisting -and $id -ceq 'uninstall-other-profile' -and
            (!(Test-ExactText $receipt.original_account 'different-user') -or $receipt.elevation -ceq 'none'))) {
        throw "Incorrect Windows or account scope: $id."
    }
    $requiresBaseline = $id -clike 'upgrade-*' -or $id -ceq 'uninstall-other-profile'
    if ($requiresBaseline -and !(Test-ExactText $receipt.previous_setup_sha256 $baseline)) {
        throw "Incorrect upgrade baseline: $id."
    }
    if (!(Test-TextChoice $receipt.reboot @('not-required', 'verified-after-sign-in')) -or
        ($id -ceq 'physical-output-after-sign-in' -and !(Test-ExactText $receipt.reboot 'verified-after-sign-in'))) {
        throw "Restart evidence is incomplete: $id."
    }
    $setupOutcome = $setupOutcomes[$id]
    if (!$VerifyExisting) {
        $fields = @('scenario', 'evidence_sha256', 'os_build', 'platform', 'family', 'original_account',
            'elevation', 'reboot', 'tested_at', 'valid_until') + @($expected.Keys) +
            @($rule.Keys | Where-Object { $_ -cne 'base_build' })
        if ($requiresBaseline) { $fields += 'previous_setup_sha256' }
        if ($setupOutcome) { $fields += 'setup_exit_code', 'reboot_required' }
        if ($physicalFields.ContainsKey($id)) { $fields += 'physical_observations' }
        if ($id -ceq 'uninstall-other-profile') { $fields += 'uninstall_observations' }
        if ($id -ceq 'recovery-upgrade-compatible') { $fields += 'recovery_observations' }
        foreach ($field in $receipt.Keys) {
            if ($field -cnotin $fields) { throw "Unexpected acceptance field: $id ($field)." }
        }
    }
    if ($recoveryOutcomes.ContainsKey($id) -and !$legacyRecoveryOutcome -and !$receipt.ContainsKey('setup_exit_code')) {
        throw "Invalid or missing Setup exit code and reboot flag: $id."
    }
    if ($setupOutcome -and $receipt.ContainsKey('setup_exit_code')) {
        $exitCode = $receipt.setup_exit_code
        $restartRequired = $receipt.reboot_required
        if ($setupOutcome -ceq 'refused' -and
            ($exitCode -ne 7 -or $restartRequired -or $receipt.reboot -cne 'not-required')) {
            throw "Expected the pre-installation refusal without a restart: $id."
        }
        if ($setupOutcome -ceq 'installed' -and !$legacyRecoveryOutcome -and $exitCode -notin @(0, 3010)) {
            throw "Setup did not complete installation: $id."
        }
        if (($exitCode -in @(8, 1641, 3010) -and !$restartRequired) -or
            ($restartRequired -and $receipt.reboot -cne 'verified-after-sign-in')) {
            throw "Restart evidence is incomplete: $id."
        }
    }
    $tested = Read-Time $receipt.tested_at "$id.tested_at"
    $until = Read-Time $receipt.valid_until "$id.valid_until"
    if ($tested -lt $started -or $tested -gt $approved -or $until -le $approved -or
        $until -gt $tested.AddDays(30) -or (!$VerifyExisting -and $until -le $now)) {
        throw "Acceptance evidence is stale or out of sequence: $id."
    }
}
foreach ($id in $required.Keys) {
    if (!$seen.ContainsKey($id)) { throw "Missing mandatory acceptance scenario: $id." }
}
$record
