# Shared Setup evidence rules for acquisition and stable promotion.
. (Join-Path $PSScriptRoot release_minimum_evidence.ps1)

function Get-CleanSetupScenarios {
    $scenarios = [ordered]@{}
    foreach ($family in 'windows-10', 'windows-11') {
        foreach ($mode in 'light-present-offline', 'light-missing-online', 'light-missing-offline', 'offline-clean-no-egress') {
            $scenarios["$family-$mode"] = @{
                family = $family
                base_build = if ($family -ceq 'windows-10') { 18362 } else { 22000 }
                source = 'windows-client'
                variant = if ($mode -ceq 'offline-clean-no-egress') { 'offline' } else { 'light' }
                webview2_before = if ($mode -ceq 'light-present-offline') { 'present' } else { 'missing' }
                vc_runtime_before = if ($mode -ceq 'light-present-offline') { 'present' } else { 'missing' }
                egress = if ($mode -ceq 'light-missing-online') { 'allowed' } else { 'blocked' }
                outcome = if ($mode -ceq 'light-missing-offline') { 'webview-unavailable-no-changes' } else { 'installed' }
            }
        }
    }
    $scenarios
}

function Get-CleanSetupRule([string]$Scenario) {
    $scenarios = Get-CleanSetupScenarios
    if ($Scenario -cnotin @($scenarios.Keys)) { throw 'Unknown clean-install scenario.' }
    $scenarios[$Scenario]
}

function Convert-SetupJson([System.Text.Json.JsonElement]$Value) {
    switch ($Value.ValueKind) {
        Object {
            $result = [ordered]@{}
            foreach ($property in $Value.EnumerateObject()) {
                if ($result.Contains($property.Name)) { throw 'A Setup evidence JSON key is repeated.' }
                $result[$property.Name] = Convert-SetupJson $property.Value
            }
            $result
        }
        String { $Value.GetString() }
        Number { $Value.GetInt64() }
        True { $true }
        False { $false }
        Null { $null }
        default { throw 'Expected scalar or object data in Setup evidence.' }
    }
}

function Get-SetupDigest([byte[]]$Bytes) {
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($Bytes)).ToLowerInvariant()
}

function Read-SetupEvidenceBytes([string]$Path, [int]$Limit) {
    $file = Get-Item -LiteralPath $Path -Force
    if ($file -isnot [IO.FileInfo] -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Expected a regular Setup evidence file.'
    }
    $stream = [IO.File]::Open($file.FullName, 'Open', 'Read', 'Read')
    try {
        if ($stream.Length -lt 1 -or $stream.Length -gt $Limit) { throw 'Invalid Setup evidence file size.' }
        $bytes = [byte[]]::new([int]$stream.Length)
        $stream.ReadExactly($bytes, 0, $bytes.Length)
        if ($stream.ReadByte() -ne -1) { throw 'Setup evidence changed during its read.' }
        return ,$bytes
    } finally { $stream.Dispose() }
}

function Read-SetupJsonEvidence([string]$Path) {
    $bytes = Read-SetupEvidenceBytes $Path 1MB
    $text = [Text.UTF8Encoding]::new($false, $true).GetString($bytes).TrimStart([char]0xFEFF)
    $document = [System.Text.Json.JsonDocument]::Parse($text)
    try {
        if ($document.RootElement.ValueKind -ne 'Object') { throw 'Expected a Setup evidence JSON object.' }
        @{ data = Convert-SetupJson $document.RootElement; sha256 = Get-SetupDigest $bytes }
    } finally { $document.Dispose() }
}

function Get-ClientCandidate([string]$CandidateDirectory, [string]$CandidateReceipt, $Rule) {
    $pins = (Read-SetupJsonEvidence $CandidateReceipt).data
    $minimum = $pins.scope -ceq 'github_minimum_candidate_provenance_and_bytes'
    if ($pins.scope -isnot [string] -or ($pins.scope -cne 'github_candidate_provenance_and_bytes' -and !$minimum) -or
        $pins.repository -cne '376east/prismestra' -or
        $pins.commit -isnot [string] -or $pins.commit -cnotmatch '\A[0-9a-f]{40}\z' -or
        $pins.artifact_id -isnot [string] -or $pins.artifact_id -cnotmatch '\A[1-9][0-9]*\z' -or
        $pins.artifact_sha256 -isnot [string] -or $pins.artifact_sha256 -cnotmatch '\A[0-9a-f]{64}\z' -or
        $pins.installer_version -isnot [string] -or $pins.installer_version -cnotmatch '\A[0-9]+\.[0-9]+\.[0-9]+\.0\z' -or
        $pins.sums_sha256 -isnot [string] -or $pins.sums_sha256 -cnotmatch '\A[0-9a-f]{64}\z' -or
        (!$minimum -and ($pins.offline_setup_lifecycle_verified -isnot [bool] -or !$pins.offline_setup_lifecycle_verified -or
            $pins.native_editor_stand_verified -isnot [bool] -or !$pins.native_editor_stand_verified -or
            $pins.stable_upgrade_recovery_verified -isnot [bool] -or !$pins.stable_upgrade_recovery_verified))) {
        throw 'Expected the verified Stable candidate provenance receipt.'
    }
    $candidateInputs = @{ Directory = $CandidateDirectory; Commit = $pins.commit; SumsSha256 = $pins.sums_sha256 }
    $verified = & (Join-Path $PSScriptRoot verify_candidate.ps1) @candidateInputs
    $expected = @{
        installer_version = $verified.InstallerVersion
        build_receipt_sha256 = $verified.BuildReceiptSha256
        setup_sha256 = $verified.SetupSha256; offline_setup_sha256 = $verified.OfflineSetupSha256
        install_manifest_sha256 = $verified.ManifestSha256; offline_install_manifest_sha256 = $verified.OfflineManifestSha256
        app_sha256 = $verified.AppSha256; backend_sha256 = $verified.BackendSha256
    }
    if ($minimum) { $expected.sources_sha256 = $verified.SourcesSha256 }
    foreach ($key in $expected.Keys) {
        if ($pins[$key] -isnot [string] -or $pins[$key] -cne $expected[$key]) {
            throw "Candidate receipt does not match the retained bytes ($key)."
        }
    }
    if ($minimum) { Assert-ReleaseMinimumPins $verified $pins -UseArchivedBaseline }
    $offline = $Rule.variant -ceq 'offline'
    $file = if ($offline) { $verified.OfflineSetup } else { $verified.Setup }
    $manifestName = if ($offline) { 'offline-install-manifest.json' } else { 'install-manifest.json' }
    $manifest = Read-SetupJsonEvidence (Join-Path (Split-Path -Parent $file) $manifestName)
    $manifestPin = if ($offline) { $verified.OfflineManifestSha256 } else { $verified.ManifestSha256 }
    if ($manifest.sha256 -cne $manifestPin -or
        $manifest.data.minimum_vc_runtime -cnotmatch '\A[0-9]+(?:\.[0-9]+){3}\z') {
        throw 'Expected the candidate manifest with the x64 VC++ minimum.'
    }
    @{
        file = $file; minimum_vc = [version]$manifest.data.minimum_vc_runtime
        pins = [ordered]@{
            commit = $pins.commit; artifact_id = $pins.artifact_id; artifact_sha256 = $pins.artifact_sha256
            installer_sha256 = if ($offline) { $verified.OfflineSetupSha256 } else { $verified.SetupSha256 }
            manifest_sha256 = $manifestPin; app_sha256 = $pins.app_sha256; backend_sha256 = $pins.backend_sha256
        }
    }
}

function Read-SetupEvidenceSections([System.Text.Json.JsonElement]$Element, $sections, [string]$scope) {
    if ($Element.ValueKind -ne 'Object' -or @($Element.EnumerateObject()).Count -ne $sections.Count) {
        throw "Expected the exact JSON sections for $scope."
    }
    $proof = [ordered]@{}
    foreach ($section in $sections.Keys) {
        $fields = $sections[$section]
        $object = [System.Text.Json.JsonElement]::new()
        if (!$Element.TryGetProperty($section, [ref]$object) -or $object.ValueKind -ne 'Object' -or
            @($object.EnumerateObject()).Count -ne $fields.Count) {
            throw "Expected the exact JSON fields for $scope.$section."
        }
        # Exact ordinal lookups plus the member count reject missing, extra, or duplicate keys.
        $values = [ordered]@{}
        foreach ($name in $fields.Keys) {
            $value = [System.Text.Json.JsonElement]::new()
            if (!$object.TryGetProperty($name, [ref]$value)) { throw "Missing $scope.$section.$name." }
            $rule = $fields[$name]
            if ($rule -is [bool] -and $value.ValueKind -in @('True', 'False') -and $value.GetBoolean() -eq $rule) {
                $values[$name] = $rule
            } elseif ($rule -is [int] -and $value.ValueKind -eq 'Number' -and $value.GetRawText() -ceq '0') {
                $values[$name] = 0
            } elseif ($rule -is [string] -and $value.ValueKind -eq 'String') {
                $content = $value.GetString()
                switch -CaseSensitive ($rule) {
                    'hash' {
                        if ($content -cnotmatch '\A[0-9a-f]{64}\z') { throw "Invalid $scope.$section.$name." }
                    }
                    'utc' {
                        try { $null = Read-ClientSetupTime $content } catch { throw "Invalid UTC time in $scope.$section.$name." }
                    }
                    default {
                        if ($content -cne $rule) { throw "Invalid $scope.$section.$name." }
                    }
                }
                $values[$name] = $content
            } else { throw "Invalid $scope.$section.$name." }
        }
        $proof[$section] = $values
    }
    $proof
}

function Read-UninstallOtherProfileObservations([System.Text.Json.JsonElement]$Element,
    [System.Text.Json.JsonElement]$Receipt) {
    $scope = 'uninstall-other-profile uninstall_observations'
    $unloaded = [ordered]@{ account_sha256 = 'hash'; loaded = $false; hku_sid_present = $false; hku_classes_present = $false }
    $sections = [ordered]@{
        before = [ordered]@{ account_sha256 = 'hash'; owned_startup_present = $true; unrelated_startup_present = $true;
            unrelated_startup_sha256 = 'hash'; profile_sha256 = 'hash'; bindings_sha256 = 'hash' }
        unloaded_before = $unloaded
        unloaded_after = $unloaded
        signed_out_window = [ordered]@{ account_sha256 = 'hash'; method = 'controlled-account'; started_at = 'utc';
            finished_at = 'utc'; target_logon_observed = $false; evidence_sha256 = 'hash' }
        uninstaller = [ordered]@{ initiating_account_sha256 = 'hash'; effective_account_sha256 = 'hash'; sha256 = 'hash';
            manifest_sha256 = 'hash'; app_sha256 = 'hash'; backend_sha256 = 'hash'; exit_code = 0 }
        after = [ordered]@{ account_sha256 = 'hash'; startup_name_present = $false; unrelated_startup_present = $true;
            unrelated_startup_sha256 = 'hash'; profile_sha256 = 'hash'; bindings_sha256 = 'hash';
            app_removed = $true; registration_removed = $true }
    }
    $proof = Read-SetupEvidenceSections $Element $sections $scope

    $target = $proof.before.account_sha256
    if ($proof.unloaded_before.account_sha256 -cne $target -or $proof.unloaded_after.account_sha256 -cne $target -or
        $proof.signed_out_window.account_sha256 -cne $target -or $proof.after.account_sha256 -cne $target) {
        throw "Different target account captures in $scope."
    }
    $window = $proof.signed_out_window
    $windowStart = Read-ClientSetupTime $window.started_at
    $windowEnd = Read-ClientSetupTime $window.finished_at
    if ($windowStart -ge $windowEnd) {
        throw "Expected a positive signed-out interval in $scope."
    }
    $testedAt = [System.Text.Json.JsonElement]::new()
    if (!$Receipt.TryGetProperty('tested_at', [ref]$testedAt) -or $testedAt.ValueKind -ne 'String') {
        throw "Expected the receipt test time in $scope."
    }
    try { $tested = Read-ClientSetupTime $testedAt.GetString() } catch { throw "Invalid receipt test time in $scope." }
    if ($windowEnd -gt $tested) { throw "The signed-out interval ends after the test time in $scope." }
    $initiating = $proof.uninstaller.initiating_account_sha256
    $effective = $proof.uninstaller.effective_account_sha256
    if ($initiating -ceq $target -or $effective -ceq $target) { throw "The uninstaller ran as the target account in $scope." }

    $expected = [ordered]@{
        target_profile = 'signed-out'; original_account = 'different-user'; effective_uninstaller_account = 'different-user'
        elevation = if ($initiating -ceq $effective) { 'same-account' } else { 'alternate-account' }
        manifest_sha256 = $proof.uninstaller.manifest_sha256; app_sha256 = $proof.uninstaller.app_sha256
        backend_sha256 = $proof.uninstaller.backend_sha256
    }
    foreach ($name in $expected.Keys) {
        $value = [System.Text.Json.JsonElement]::new()
        if (!$Receipt.TryGetProperty($name, [ref]$value) -or $value.ValueKind -ne 'String' -or
            $value.GetString() -cne $expected[$name]) { throw "Receipt differs from $scope ($name)." }
    }
    foreach ($name in 'unrelated_startup_sha256', 'profile_sha256', 'bindings_sha256') {
        if ($proof.before[$name] -cne $proof.after[$name]) { throw "The target profile changed in $scope ($name)." }
    }
    $proof
}

function Read-RecoveryUpgradeObservations([System.Text.Json.JsonElement]$Element,
    [System.Text.Json.JsonElement]$Receipt, [System.Text.Json.JsonElement]$Recovery) {
    $scope = 'recovery-upgrade-compatible recovery_observations'
    $snapshot = [ordered]@{
        setup_sha256 = 'hash'; manifest_sha256 = 'hash'; app_sha256 = 'hash'; backend_sha256 = 'hash'
        profile_sha256 = 'hash'; bindings_sha256 = 'hash'; policy_owner_sha256 = 'hash'
        policy_app_sha256 = 'hash'; policy_backend_sha256 = 'hash'; task_authority_sha256 = 'hash'
        payload_verified = $true; tasks_enabled = $true
    }
    $after = [ordered]@{}
    foreach ($name in $snapshot.Keys) { $after[$name] = $snapshot[$name] }
    foreach ($name in 'commit', 'installer_version') {
        $value = [System.Text.Json.JsonElement]::new()
        if (!$Recovery.TryGetProperty($name, [ref]$value) -or $value.ValueKind -ne 'String') {
            throw "Missing the pinned recovery $name in $scope."
        }
        $after["manifest_$name"] = $value.GetString()
    }
    $proof = Read-SetupEvidenceSections $Element ([ordered]@{ before = $snapshot; after = $after }) $scope
    $account = [System.Text.Json.JsonElement]::new()
    $elevation = [System.Text.Json.JsonElement]::new()
    if (!$Receipt.TryGetProperty('original_account', [ref]$account) -or $account.ValueKind -ne 'String' -or
        $account.GetString() -cne 'installed-owner' -or
        !$Receipt.TryGetProperty('elevation', [ref]$elevation) -or $elevation.ValueKind -ne 'String' -or
        $elevation.GetString() -cne 'same-account') {
        throw "Expected the installed owner and same-account elevation in $scope."
    }
    foreach ($attribute in 'profile_sha256', 'bindings_sha256', 'policy_owner_sha256', 'task_authority_sha256') {
        if ($proof.before[$attribute] -cne $proof.after[$attribute]) { throw "Recovery changed $attribute in $scope." }
    }
    if ($proof.before.manifest_sha256 -ceq $proof.after.manifest_sha256) {
        throw "Recovery kept the candidate manifest in $scope (manifest_sha256)."
    }
    foreach ($stage in 'before', 'after') {
        $measured = $proof[$stage]
        $expected = if ($stage -ceq 'before') { $Receipt } else { $Recovery }
        foreach ($name in 'setup_sha256', 'manifest_sha256', 'app_sha256', 'backend_sha256') {
            $field = if ($stage -ceq 'before' -and $name -ceq 'setup_sha256') { 'installer_sha256' } else { $name }
            $value = [System.Text.Json.JsonElement]::new()
            if (!$expected.TryGetProperty($field, [ref]$value) -or $value.ValueKind -ne 'String' -or
                $value.GetString() -cne $measured[$name]) { throw "Payload differs from its pin in $scope.$stage ($field)." }
        }
        foreach ($name in 'app_sha256', 'backend_sha256') {
            $field = "policy_$name"
            if ($measured[$field] -cne $measured[$name]) { throw "Policy pin differs from the file in $scope.$stage ($field)." }
        }
    }
    $proof
}

function Read-ClientSetupTime($Text) {
    if ($Text -isnot [string] -or
        $Text -cnotmatch '\A[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,7})?(?:Z|\+00:00)\z') {
        throw 'Expected a UTC time in the acquisition evidence.'
    }
    [datetimeoffset]::Parse($Text, [Globalization.CultureInfo]::InvariantCulture)
}

function Assert-ClientSetupAbsent($Product) {
    foreach ($field in 'install', 'registration', 'shortcut', 'startup', 'policy', 'update_pending', 'user_data', 'task', 'startup_task') {
        if ($Product[$field] -isnot [bool] -or $Product[$field]) {
            throw "The clean-install evidence does not show absence of $field."
        }
    }
}

function Assert-ClientSetupBaseline($Rule, $HostFacts, $Prerequisites, $Product) {
    if ($HostFacts.family -cne $Rule.family -or
        $HostFacts.os_build -cnotmatch "\A10\.0\.$($Rule.base_build)(?:\.[0-9]{1,6})?\z") {
        throw "Use a Windows client at the required base build $($Rule.base_build)."
    }
    if ($Prerequisites.vc_runtime -cne $Rule.vc_runtime_before -or $Prerequisites.webview2 -cne $Rule.webview2_before) {
        throw 'Observed prerequisite states do not match the assigned clean-install scenario.'
    }
    Assert-ClientSetupAbsent $Product
}

function Get-ClientSetupLogFacts([int]$ExitCode, [string]$Log) {
    $bootstrapperExits = [regex]::Matches($Log, '(?im)\bMicrosoftEdgeWebview2Setup\.exe exit code (-?[0-9]+)\s*$')
    $bootstrapperExit = if ($bootstrapperExits.Count -eq 1) { $bootstrapperExits[0].Groups[1].Value }
    [ordered]@{
        elevated = $Log -match '(?im)User privileges: Administrative\s*$'
        reboot_required = $ExitCode -in @(8, 1641, 3010) -or
            $Log -match 'Restart Windows to complete|Need to restart Windows\? Yes|exit code (1641|3010)\b'
        bootstrapper_attempted = $Log -match '(?im)\bMicrosoftEdgeWebview2Setup\.exe (?:exit code|could not start:) [0-9-]+'
        bootstrapper_installed = $bootstrapperExit -in @('0', '3010', '1641')
        bootstrapper_failed = $null -ne $bootstrapperExit -and $bootstrapperExit -notin @('0', '1638', '3010', '1641')
        offline_webview_installed = $Log -match '(?im)\bMicrosoftEdgeWebView2RuntimeInstallerX64\.exe exit code (?:0|3010|1641)\b'
        vc_attempted = $Log -match '(?im)\bvc_redist\.x64\.exe (?:exit code|could not start:)'
        vc_installed = $Log -match '(?im)\bvc_redist\.x64\.exe exit code (?:0|3010|1641)\b'
        pawnio_attempted = $Log -match '(?im)\bPawnIO_setup\.exe (?:exit code|could not start:)'
        webview_refused = $Log -match '(?im)PrepareToInstall failed: The required WebView2 Runtime could not be installed\.'
    }
}

function New-ClientSetupReport($Before, $Attempt, $After, $Witness, [string]$WitnessSha256) {
    $rule = Get-CleanSetupRule $Before.scenario
    Assert-ClientSetupBaseline $rule $Before.host $Before.prerequisites $Before.product
    $bootBefore = Read-ClientSetupTime $Before.host.boot_at
    $bootAfter = Read-ClientSetupTime $After.host.boot_at
    $started = Read-ClientSetupTime $Attempt.started_at
    $finished = Read-ClientSetupTime $Attempt.finished_at
    $tested = Read-ClientSetupTime $After.observed_at
    if ($Before.trial_id -isnot [string] -or
        $Before.trial_id -cnotmatch '\A[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}\z' -or
        $Before.trial_id -cne $Attempt.trial_id -or $Before.candidate.installer_sha256 -cne $Attempt.setup_sha256 -or
        (Read-ClientSetupTime $Before.observed_at) -lt $bootBefore -or
        (Read-ClientSetupTime $Before.observed_at) -gt $started -or $finished -lt $started -or
        $tested -lt $finished -or $tested -lt $bootAfter) {
        throw 'Setup evidence does not describe the same ordered trial.'
    }
    foreach ($hostFacts in $Before.host, $After.host) {
        if (($hostFacts.session_id -isnot [long] -and $hostFacts.session_id -isnot [int]) -or $hostFacts.session_id -le 0) {
            throw 'Missing positive interactive session ID in Setup trial evidence.'
        }
    }
    foreach ($field in 'account_sha256', 'machine_sha256') {
        if ($Before.host[$field] -isnot [string] -or $Before.host[$field] -cnotmatch '\A[0-9a-f]{64}\z') {
            throw "Missing Setup trial identity ($field)."
        }
    }
    foreach ($field in 'account_sha256', 'machine_sha256', 'os_build', 'family') {
        if ($After.host[$field] -cne $Before.host[$field]) { throw "Setup trial context changed ($field)." }
    }
    if ($Witness.schema -isnot [long] -or $Witness.schema -ne 1 -or
        $Witness.trial_id -cne $Before.trial_id -or $Witness.setup_sha256 -cne $Before.candidate.installer_sha256 -or
        $Witness.egress -cne $rule.egress -or $Witness.elevation -cne 'alternate-account' -or
        $Witness.measurement_sha256 -isnot [string] -or $Witness.measurement_sha256 -cnotmatch '\A[0-9a-f]{64}\z' -or
        $WitnessSha256 -cnotmatch '\A[0-9a-f]{64}\z' -or
        (Read-ClientSetupTime $Witness.started_at) -gt $started -or
        (Read-ClientSetupTime $Witness.finished_at) -lt $finished -or (Read-ClientSetupTime $Witness.finished_at) -gt $tested) {
        throw 'Expected an independent egress measurement and UAC witness covering the entire Setup attempt.'
    }
    foreach ($flag in 'elevated', 'reboot_required', 'bootstrapper_attempted', 'bootstrapper_installed',
        'bootstrapper_failed', 'offline_webview_installed', 'vc_attempted', 'vc_installed', 'pawnio_attempted',
        'webview_refused') {
        if ($Attempt.log_facts[$flag] -isnot [bool]) { throw "Missing boolean Setup log fact ($flag)." }
    }
    if ($Attempt.exit_code -isnot [long] -or
        ($Attempt.exit_code -in @(8, 1641, 3010) -and !$Attempt.log_facts.reboot_required) -or
        !$Attempt.log_facts.elevated -or $Attempt.log_facts.pawnio_attempted) {
        throw 'Invalid Setup outcome, elevation or prerequisite scope.'
    }
    $rebooted = $bootAfter -gt $finished
    if ($Attempt.log_facts.reboot_required -and !$rebooted) {
        throw 'Setup requested a restart. Complete the check after reboot and sign-in.'
    }
    if (!$rebooted -and ($bootAfter -ne $bootBefore -or $After.host.session_id -ne $Before.host.session_id)) {
        throw 'Setup observation changed boot or interactive session during the attempt.'
    }

    if ($rule.outcome -ceq 'webview-unavailable-no-changes') {
        if ($Attempt.exit_code -ne 7 -or $Attempt.log_facts.reboot_required -or $rebooted -or
            !$Attempt.log_facts.webview_refused -or !$Attempt.log_facts.bootstrapper_failed -or $Attempt.log_facts.vc_attempted) {
            throw 'Expected the specific WebView2 refusal before VC++ or product installation.'
        }
        Assert-ClientSetupBaseline $rule $After.host $After.prerequisites $After.product
        if ((ConvertTo-Json -InputObject $Before.runtimes -Depth 8 -Compress) -cne
            (ConvertTo-Json -InputObject $After.runtimes -Depth 8 -Compress)) {
            throw 'The refused Setup changed observed prerequisite state.'
        }
    } else {
        foreach ($flag in 'install', 'registration', 'shortcut', 'update_pending', 'policy', 'task', 'startup', 'startup_task') {
            if ($After.product[$flag] -isnot [bool]) {
                throw "Setup did not leave a complete installation (expected boolean product fact: $flag)."
            }
        }
        if ($Attempt.exit_code -notin @(0, 3010) -or $After.product.install -ne $true -or
            $After.product.registration -ne $true -or $After.product.shortcut -ne $true -or
            $After.product.update_pending -ne $false -or $After.product.policy -ne $false -or
            $After.product.task -ne $false -or $After.product.startup -ne $false -or
            $After.product.startup_task -or
            $After.prerequisites.vc_runtime -cne 'present' -or $After.prerequisites.webview2 -cne 'present') {
            throw 'Setup did not leave a complete installation and usable prerequisites.'
        }
        if (($rule.egress -ceq 'allowed' -and !$Attempt.log_facts.bootstrapper_installed) -or
            ($rule.variant -ceq 'offline' -and !$Attempt.log_facts.offline_webview_installed) -or
            ($rule.vc_runtime_before -ceq 'missing' -and !$Attempt.log_facts.vc_installed) -or
            ($rule.vc_runtime_before -ceq 'present' -and ($Attempt.log_facts.vc_attempted -or
                $Attempt.log_facts.bootstrapper_attempted))) {
            throw 'Setup did not exercise the required prerequisite delivery path.'
        }
        foreach ($field in 'manifest_sha256', 'app_sha256', 'backend_sha256') {
            if ($After.payload[$field] -cne $Before.candidate[$field]) {
                throw "Installed payload differs from the tested candidate ($field)."
            }
        }
        $earliest = if ($rebooted) { $bootAfter } else { $finished }
        if ($After.app_start.app_sha256 -cne $Before.candidate.app_sha256 -or
            (Read-ClientSetupTime $After.app_start.started_at) -lt $earliest -or
            (Read-ClientSetupTime $After.app_start.started_at) -gt $tested) {
            throw 'Expected the exact installed app after launch from the ordinary session.'
        }
    }

    [ordered]@{
        schema = 1
        receipt = [ordered]@{
            scenario = $Before.scenario; result = 'passed'; outcome = $rule.outcome
            source = $rule.source; family = $rule.family; variant = $rule.variant
            platform = 'windows-client-x64'; os_build = $After.host.os_build
            original_account = 'standard-user'; elevation = $Witness.elevation
            egress = $Witness.egress; webview2_before = $Before.prerequisites.webview2
            vc_runtime_before = $Before.prerequisites.vc_runtime
            setup_exit_code = $Attempt.exit_code; reboot_required = $Attempt.log_facts.reboot_required
            reboot = if ($rebooted) { 'verified-after-sign-in' } else { 'not-required' }
            tested_at = $tested.ToString('o'); valid_until = $tested.AddDays(30).ToString('o')
            commit = $Before.candidate.commit; artifact_id = $Before.candidate.artifact_id
            artifact_sha256 = $Before.candidate.artifact_sha256; installer_sha256 = $Before.candidate.installer_sha256
            manifest_sha256 = $Before.candidate.manifest_sha256; app_sha256 = $Before.candidate.app_sha256
            backend_sha256 = $Before.candidate.backend_sha256
        }
        observations = [ordered]@{
            before = $Before; attempt = $Attempt; after = $After
            witness = [ordered]@{
                schema = $Witness.schema; trial_id = $Witness.trial_id; setup_sha256 = $Witness.setup_sha256
                egress = $Witness.egress; elevation = $Witness.elevation; measurement_sha256 = $Witness.measurement_sha256
                started_at = $Witness.started_at; finished_at = $Witness.finished_at
            }
            witness_sha256 = $WitnessSha256; measurement_sha256 = $Witness.measurement_sha256
        }
    }
}

function Assert-CleanSetupObservations([System.Text.Json.JsonElement]$Element, $Receipt) {
    if ($Element.ValueKind -ne 'Object') { throw 'Expected a clean Setup observations object.' }
    $sections = 'before', 'attempt', 'after', 'witness'
    $fields = $sections + 'witness_sha256', 'measurement_sha256'
    $observed = @{}
    foreach ($property in $Element.EnumerateObject()) {
        if ($property.Name -cnotin $fields) { continue }
        if ($observed.ContainsKey($property.Name)) { throw 'A clean Setup observations key is repeated.' }
        try { $observed[$property.Name] = Convert-SetupJson $property.Value }
        catch { throw "Invalid JSON in clean Setup observations ($($property.Name))." }
    }
    foreach ($section in $sections) {
        if ($observed[$section] -isnot [Collections.IDictionary]) { throw "Missing clean Setup observation ($section)." }
    }
    if ($observed.witness_sha256 -isnot [string] -or
        $observed.measurement_sha256 -cne $observed.witness.measurement_sha256) {
        throw 'Expected matching clean Setup witness and measurement digests.'
    }
    $derived = (New-ClientSetupReport $observed.before $observed.attempt $observed.after `
        $observed.witness $observed.witness_sha256).receipt
    foreach ($field in $derived.Keys) {
        # The protected record verifier enforces the permitted validity window.
        if ($field -ceq 'valid_until') { continue }
        if (!$Receipt.Contains($field)) { throw "Receipt is missing a clean Setup field ($field)." }
        $matchesReport = if ($field -ceq 'tested_at') {
            (Read-ClientSetupTime $Receipt[$field]) -eq (Read-ClientSetupTime $derived[$field])
        } else { $Receipt[$field] -ceq $derived[$field] }
        if (!$matchesReport) { throw "Receipt differs from clean Setup observations ($field)." }
    }
}
