#Requires -Version 7.4
param([string]$PromotionReportsDirectory)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot setup_client_acceptance.ps1)
. (Join-Path $PSScriptRoot setup_runtime_facts.ps1)

$minimumVc = [version]'14.44.35207.0'
$clientBuilds = [ordered]@{ 'windows-10' = '10.0.18362'; 'windows-11' = '10.0.22000.1' }
$modes = [ordered]@{
    'light-present-offline' = @{
        variant = 'light'; network = 'blocked'; prerequisite = 'present'; outcome = 'installed'; code = 0
        log = @()
    }
    'light-missing-online' = @{
        variant = 'light'; network = 'allowed'; prerequisite = 'missing'; outcome = 'installed'; code = 0
        log = @('MicrosoftEdgeWebview2Setup.exe exit code 0', 'vc_redist.x64.exe exit code 0')
    }
    'light-missing-offline' = @{
        variant = 'light'; network = 'blocked'; prerequisite = 'missing'; outcome = 'webview-unavailable-no-changes'; code = 7
        log = @('MicrosoftEdgeWebview2Setup.exe exit code -2147012867',
            'PrepareToInstall failed: The required WebView2 Runtime could not be installed.')
    }
    'offline-clean-no-egress' = @{
        variant = 'offline'; network = 'blocked'; prerequisite = 'missing'; outcome = 'installed'; code = 0
        log = @('MicrosoftEdgeWebView2RuntimeInstallerX64.exe exit code 0', 'vc_redist.x64.exe exit code 0')
    }
}

function Assert-Expected([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
}

function Assert-Rejected([scriptblock]$Check, [string]$Message) {
    try { $null = & $Check }
    catch {
        if (!$_.Exception.Message.Contains($Message)) { throw }
        return
    }
    throw "Expected rejection: $Message"
}

function New-WebViewFixture([bool]$Present) {
    $fileState = if ($Present) { 'present' } else { 'missing' }
    [ordered]@{
        key_present = $Present; pv_present = $Present; payload_root_present = $Present
        registration = if ($Present) { 'valid' } else { 'absent' }
        version = if ($Present) { '119.0.2000.1' } else { $null }
        files = [ordered]@{ 'msedgewebview2.exe' = $fileState; 'msedge.dll' = $fileState }
    }
}

function New-RuntimeFixture([bool]$Present) {
    $fileState = if ($Present) { 'present' } else { 'missing' }
    [ordered]@{
        vc_runtime = [ordered]@{
            key_present = $Present
            registration = if ($Present) { 'valid' } else { 'absent' }
            installed = if ($Present) { 1 } else { $null }
            version = if ($Present) { '14.44.35211.0' } else { $null }
            files = [ordered]@{ 'vcruntime140.dll' = $fileState; 'vcruntime140_1.dll' = $fileState; 'msvcp140.dll' = $fileState }
        }
        webview2 = [ordered]@{ machine = New-WebViewFixture $Present; user = New-WebViewFixture $false }
    }
}

function New-ProductFixture([bool]$Installed) {
    [ordered]@{
        install = $Installed; registration = $Installed; shortcut = $Installed
        startup = $false; startup_task = $false; policy = $false; update_pending = $false
        user_data = $Installed; task = $false
    }
}

function New-ClientSetupFixture([string]$Family = 'windows-10', [string]$Mode = 'light-missing-online') {
    $modeFacts = $modes[$Mode]
    $candidate = @{
        commit = 'a' * 40; artifact_id = '31'; artifact_sha256 = 'b' * 64; installer_sha256 = 'c' * 64
        manifest_sha256 = 'd' * 64; app_sha256 = 'e' * 64; backend_sha256 = 'f' * 64
    }
    $original = @{
        boot_at = '2026-11-01T00:00:00Z'; os_build = $clientBuilds[$Family]; family = $Family
        machine_sha256 = '1' * 64; account_sha256 = '2' * 64; session_id = 2
    }
    $trial = '12345678-1234-1234-1234-123456789abc'
    $installed = $modeFacts.outcome -ceq 'installed'
    $beforeRuntimes = New-RuntimeFixture ($modeFacts.prerequisite -ceq 'present')
    $afterRuntimes = New-RuntimeFixture $installed
    $log = (@('2026-11-01 00:03:00 User privileges: Administrative') + $modeFacts.log) -join "`n"
    $after = @{
        host = $original.Clone(); observed_at = '2026-11-01T00:05:00Z'; product = New-ProductFixture $installed
        runtimes = $afterRuntimes; prerequisites = Get-SetupPrerequisiteState $afterRuntimes $minimumVc
    }
    if ($installed) {
        $after.payload = @{
            manifest_sha256 = $candidate.manifest_sha256; app_sha256 = $candidate.app_sha256
            backend_sha256 = $candidate.backend_sha256
        }
        $after.app_start = @{ app_sha256 = $candidate.app_sha256; started_at = '2026-11-01T00:04:30Z' }
    }
    @{
        log = $log
        before = @{
            trial_id = $trial; scenario = "$Family-$Mode"; candidate = $candidate; host = $original
            observed_at = '2026-11-01T00:02:00Z'; product = New-ProductFixture $false
            runtimes = $beforeRuntimes; prerequisites = Get-SetupPrerequisiteState $beforeRuntimes $minimumVc
        }
        attempt = @{
            trial_id = $trial; setup_sha256 = $candidate.installer_sha256
            started_at = '2026-11-01T00:03:00Z'; finished_at = '2026-11-01T00:04:00Z'
            exit_code = [long]$modeFacts.code; log_facts = Get-ClientSetupLogFacts $modeFacts.code $log
        }
        after = $after
        witness = @{
            schema = [long]1; trial_id = $trial; setup_sha256 = $candidate.installer_sha256
            egress = $modeFacts.network; elevation = 'alternate-account'; measurement_sha256 = '3' * 64
            started_at = '2026-11-01T00:02:30Z'; finished_at = '2026-11-01T00:04:15Z'
        }
    }
}

function Get-FixtureReport($Fixture) {
    New-ClientSetupReport $Fixture.before $Fixture.attempt $Fixture.after $Fixture.witness ('4' * 64)
}

if ($PromotionReportsDirectory) {
    foreach ($family in $clientBuilds.Keys) {
        foreach ($mode in $modes.Keys) {
            $path = Join-Path $PromotionReportsDirectory "$family-$mode.json"
            $seed = (Get-Content -LiteralPath $path -Raw | ConvertFrom-Json -AsHashtable).receipt
            $fixture = New-ClientSetupFixture $family $mode
            $tested = ([datetimeoffset]$seed.tested_at).ToUniversalTime()
            $fixture.before.host.os_build = $fixture.after.host.os_build = $seed.os_build
            $fixture.before.host.boot_at = $fixture.after.host.boot_at = $tested.AddHours(-1).ToString('o')
            $fixture.before.observed_at = $tested.AddMinutes(-3).ToString('o')
            $fixture.attempt.started_at = $tested.AddMinutes(-2).ToString('o')
            $fixture.attempt.finished_at = $tested.AddMinutes(-1).ToString('o')
            $fixture.witness.started_at = $fixture.before.observed_at
            $fixture.witness.finished_at = $fixture.attempt.finished_at
            $fixture.after.observed_at = $tested.ToString('o')
            foreach ($pin in @($fixture.before.candidate.Keys)) { $fixture.before.candidate[$pin] = $seed[$pin] }
            $fixture.attempt.setup_sha256 = $fixture.witness.setup_sha256 = $seed.installer_sha256
            if ($fixture.after.app_start) {
                $fixture.after.app_start.started_at = $tested.AddSeconds(-30).ToString('o')
                $fixture.after.app_start.app_sha256 = $seed.app_sha256
                foreach ($pin in @($fixture.after.payload.Keys)) { $fixture.after.payload[$pin] = $seed[$pin] }
            }
            $report = Get-FixtureReport $fixture
            $report.observations.local_note = 'fixture-private-observation-ж'
            $report | ConvertTo-Json -Depth 16 | Set-Content -LiteralPath $path -Encoding utf8
        }
    }
    return
}

foreach ($family in $clientBuilds.Keys) {
    foreach ($mode in $modes.Keys) {
        $fixture = New-ClientSetupFixture $family $mode
        $report = Get-FixtureReport $fixture
        $facts = $modes[$mode]
        $expected = @{
            scenario = "$family-$mode"; family = $family; os_build = $clientBuilds[$family]
            result = 'passed'; outcome = $facts.outcome; variant = $facts.variant
            source = 'windows-client'; platform = 'windows-client-x64'
            original_account = 'standard-user'; elevation = 'alternate-account'; egress = $facts.network
            webview2_before = $facts.prerequisite; vc_runtime_before = $facts.prerequisite
            setup_exit_code = $facts.code; reboot_required = $false; reboot = 'not-required'
            tested_at = '2026-11-01T00:05:00.0000000+00:00'; valid_until = '2026-12-01T00:05:00.0000000+00:00'
        }
        foreach ($pin in $fixture.before.candidate.Keys) { $expected[$pin] = $fixture.before.candidate[$pin] }
        Assert-Expected ($report.schema -eq 1 -and $report.receipt.Count -eq $expected.Count) "Incorrect report shape: $family-$mode"
        foreach ($field in $expected.Keys) {
            Assert-Expected ($report.receipt.Contains($field) -and $report.receipt[$field] -ceq $expected[$field]) (
                "Incorrect $field for $family-$mode.")
        }
        Assert-Expected ($report.receipt.setup_exit_code -is [long] -and $report.receipt.reboot_required -is [bool]) (
            "Incorrect Setup result types for $family-$mode.")
        Assert-Expected ($report.observations.witness_sha256 -ceq ('4' * 64) -and
            $report.observations.measurement_sha256 -ceq ('3' * 64)) 'Missing independent witness and measurement digests.'
    }
}

foreach ($exit in 3010, 0) {
    $fixture = New-ClientSetupFixture
    $fixture.attempt.exit_code = [long]$exit
    $log = $fixture.log
    if ($exit -eq 0) { $log += "`nNeed to restart Windows? Yes" }
    $fixture.attempt.log_facts = Get-ClientSetupLogFacts $exit $log
    Assert-Rejected { Get-FixtureReport $fixture } 'Setup requested a restart'
    $fixture.after.host.boot_at = '2026-11-01T00:06:00Z'
    $fixture.after.host.session_id = 3
    $fixture.after.observed_at = '2026-11-01T00:08:00Z'
    Assert-Rejected { Get-FixtureReport $fixture } 'Expected the exact installed app after launch'
    $fixture.after.app_start.started_at = '2026-11-01T00:07:00Z'
    $report = Get-FixtureReport $fixture
    Assert-Expected ($report.receipt.setup_exit_code -eq $exit -and $report.receipt.reboot_required -and
        $report.receipt.reboot -ceq 'verified-after-sign-in') "Incorrect reboot handling for exit $exit."
}

foreach ($field in 'machine_sha256', 'account_sha256') {
    $fixture = New-ClientSetupFixture
    $fixture.after.host[$field] = '0' * 64
    Assert-Rejected { Get-FixtureReport $fixture } "Setup trial context changed ($field)"
}

foreach ($value in @($true, $null, 'False')) {
    $fixture = New-ClientSetupFixture
    $fixture.before.product.startup_task = $value
    Assert-Rejected { Get-FixtureReport $fixture } 'does not show absence of startup_task'
    $fixture = New-ClientSetupFixture -Mode 'light-missing-offline'
    $fixture.after.product.startup_task = $value
    Assert-Rejected { Get-FixtureReport $fixture } 'does not show absence of startup_task'
    $fixture = New-ClientSetupFixture
    $fixture.after.product.startup_task = $value
    Assert-Rejected { Get-FixtureReport $fixture } 'did not leave a complete installation'
}

foreach ($case in @(
    @{ field = 'started_at'; value = '2026-11-01T00:03:01Z' },
    @{ field = 'finished_at'; value = '2026-11-01T00:03:59Z' },
    @{ field = 'finished_at'; value = '2026-11-01T00:05:01Z' },
    @{ field = 'elevation'; value = $null },
    @{ field = 'egress'; value = $null },
    @{ field = 'egress'; value = 'blocked' }
)) {
    $fixture = New-ClientSetupFixture
    if ($null -eq $case.value) { $fixture.witness.Remove($case.field) }
    else { $fixture.witness[$case.field] = $case.value }
    Assert-Rejected { Get-FixtureReport $fixture } 'Expected an independent egress measurement and UAC witness'
}

foreach ($field in 'manifest_sha256', 'app_sha256', 'backend_sha256') {
    $fixture = New-ClientSetupFixture
    $fixture.after.payload[$field] = '0' * 64
    Assert-Rejected { Get-FixtureReport $fixture } "Installed payload differs from the tested candidate ($field)"
}
$fixture = New-ClientSetupFixture
$fixture.after.app_start.app_sha256 = '0' * 64
Assert-Rejected { Get-FixtureReport $fixture } 'Expected the exact installed app after launch'

$fixture = New-ClientSetupFixture -Mode 'light-missing-offline'
$fixture.attempt.log_facts = Get-ClientSetupLogFacts 7 ($fixture.log + "`nvc_redist.x64.exe exit code 0")
Assert-Rejected { Get-FixtureReport $fixture } 'Expected the specific WebView2 refusal before VC++'
$fixture = New-ClientSetupFixture -Mode 'light-missing-offline'
$failedStart = @(
    'User privileges: Administrative', 'MicrosoftEdgeWebview2Setup.exe could not start: 5',
    'PrepareToInstall failed: Could not start the WebView2 installer.'
) -join "`n"
$fixture.attempt.log_facts = Get-ClientSetupLogFacts 7 $failedStart
Assert-Rejected { Get-FixtureReport $fixture } 'Expected the specific WebView2 refusal before VC++'
$fixture = New-ClientSetupFixture -Mode 'light-missing-offline'
$fixture.after.product.user_data = $true
Assert-Rejected { Get-FixtureReport $fixture } 'does not show absence of user_data'
$fixture = New-ClientSetupFixture -Mode 'light-missing-offline'
$fixture.after.runtimes.vc_runtime.files['vcruntime140.dll'] = 'present'
Assert-Rejected { Get-FixtureReport $fixture } 'refused Setup changed observed prerequisite state'

foreach ($case in @(
    @{ family = 'windows-10'; other = '10.0.19045'; build = 18362 },
    @{ family = 'windows-11'; other = '10.0.22621'; build = 22000 }
)) {
    $fixture = New-ClientSetupFixture $case.family
    $fixture.before.host.os_build = $case.other
    Assert-Rejected { Get-FixtureReport $fixture } "required base build $($case.build)"
}
$fixture = New-ClientSetupFixture -Mode 'light-present-offline'
$fixture.before.runtimes = New-RuntimeFixture $false
$fixture.before.prerequisites = Get-SetupPrerequisiteState $fixture.before.runtimes $minimumVc
Assert-Rejected { Get-FixtureReport $fixture } 'Observed prerequisite states do not match'

$absent = Get-SetupPrerequisiteState (New-RuntimeFixture $false) $minimumVc
Assert-Expected ($absent.vc_runtime -ceq 'missing' -and $absent.webview2 -ceq 'missing') 'Pristine runtime absence must be observable.'
$stale = New-RuntimeFixture $true
$stale.vc_runtime.version = '14.40.1.0'
$stale.webview2.machine.version = '104.0.0.0'
$classification = Get-SetupPrerequisiteState $stale $minimumVc
Assert-Expected ($classification.vc_runtime -ceq 'inconsistent' -and $classification.webview2 -ceq 'inconsistent') (
    'Stale runtime installations cannot satisfy present or missing.')

$fixture = New-ClientSetupFixture
$fixture.before.runtimes = New-RuntimeFixture $false
$fixture.before.runtimes.vc_runtime.files['vcruntime140.dll'] = 'present'
$fixture.before.runtimes.webview2.machine.payload_root_present = $true
$fixture.before.prerequisites = Get-SetupPrerequisiteState $fixture.before.runtimes $minimumVc
Assert-Expected ($fixture.before.prerequisites.vc_runtime -ceq 'inconsistent' -and
    $fixture.before.prerequisites.webview2 -ceq 'inconsistent') 'Leftover files are not clean absence.'
Assert-Rejected { Get-FixtureReport $fixture } 'Observed prerequisite states do not match'

$userRuntime = New-RuntimeFixture $false
$userRuntime.webview2.user = New-WebViewFixture $true
Assert-Expected ((Get-SetupPrerequisiteState $userRuntime $minimumVc).webview2 -ceq 'present') (
    'A complete per-user WebView2 runtime is usable.')

& {
    . (Join-Path $PSScriptRoot setup_client_observations.ps1)
    $temp = [IO.Directory]::CreateTempSubdirectory('prismestra-recovery-observation-').FullName
    try {
        $sid = 'S-1-5-21-1-2-3-1001'
        $salt = [guid]::NewGuid()
        $install = Join-Path $temp 'ProgramFiles/Prismestra'
        $runtime = Join-Path $install 'components/openrgb/runtime'
        $policyDir = Join-Path $temp "CommonApplicationData/Prismestra/Policies/$sid"
        $startupDir = Join-Path $temp 'CommonApplicationData/Prismestra/Startup'
        $user = Join-Path $temp 'LocalApplicationData/Prismestra'
        $archive = Join-Path $temp candidate
        $componentSource = Join-Path $temp source-component
        $sources = Join-Path $temp sources
        $bundleDir = Join-Path $sources openrgb
        foreach ($directory in $runtime, $policyDir, $startupDir, (Join-Path $user state), $archive, $componentSource, $bundleDir) {
            $null = [IO.Directory]::CreateDirectory($directory)
        }
        function Get-ClientSetupFolder([string]$Name) { Join-Path $temp $Name }
        function Get-ClientSetupInstalledPayload { $installed }
        function Assert-ClientRecoveryProtectedPath { }
        $intent = @{ version = 1; sid = $sid; executable = Join-Path $install 'Prismestra.exe'; nonce = 'c' * 64 }
        $intent | ConvertTo-Json | Set-Content (Join-Path $startupDir "$sid.json")
        function Get-ClientRecoveryTaskAuthority($Sid, $Path, $StartupNonce) {
            Assert-Expected ($StartupNonce -ceq $intent.nonce) 'Startup task observation did not use the protected intent.'
            [ordered]@{ backend = 'verified'; startup = 'verified' }
        }
        $registration = [pscustomobject]@{ sid = $sid }
        $registration | Add-Member ScriptMethod GetValueKind { [Microsoft.Win32.RegistryValueKind]::String }
        $registration | Add-Member ScriptMethod GetValue { $this.sid }
        $registration | Add-Member ScriptMethod Dispose {}
        function Get-ClientSetupKey { $registration }

        $pins = [ordered]@{}
        foreach ($name in 'OpenRGB.exe', 'runtime.dll') {
            $file = Join-Path $runtime $name
            Set-Content -LiteralPath $file $name
            $pins[$name] = Get-ClientSetupFileDigest $file
        }
        $installed = [ordered]@{ app_sha256 = 'a' * 64; manifest_sha256 = 'b' * 64; backend_sha256 = $pins['OpenRGB.exe'] }
        $component = [ordered]@{
            version = 1; scope = 'packaging_only'; engine_sha256 = $installed.backend_sha256
            files = @($pins.Keys | ForEach-Object { @{ path = "runtime/$_"; sha256 = $pins[$_] } })
        }
        $componentPath = Join-Path (Split-Path -Parent $runtime) 'component-manifest.json'
        $component | ConvertTo-Json -Depth 6 | Set-Content $componentPath
        Copy-Item $componentPath $componentSource
        [IO.Compression.ZipFile]::CreateFromDirectory($componentSource, (Join-Path $bundleDir 'Prismestra-OpenRGB-component.zip'))
        foreach ($version in '0.2.2.0', '0.2.2.1') {
            [IO.Compression.ZipFile]::CreateFromDirectory($sources, (Join-Path $archive "Prismestra-Sources-$version.zip"))
        }
        $ownership = @{ version = 1; sid = $sid; executable = Join-Path $install 'Prismestra.exe'; app_sha256 = $installed.app_sha256 }
        $ownership | ConvertTo-Json | Set-Content (Join-Path $policyDir 'installation.json')
        $policy = @{ version = 1; sid = $sid; endpoint = '127.0.0.1:17422'; app_sha256 = $installed.app_sha256; runtime_sha256 = $pins }
        $policy | ConvertTo-Json | Set-Content (Join-Path $policyDir 'policy.json')
        Set-Content (Join-Path $user 'profile.json') 'saved profile bytes'
        Set-Content (Join-Path $user 'state/lighting-local.json') 'saved binding bytes'
        $helperPins = @{}
        foreach ($helper in 'Prismestra-Setup-Policy.exe', 'Prismestra-Legacy-Startup.exe') {
            $helperPath = Join-Path $install $helper
            Set-Content $helperPath $helper
            foreach ($version in '0.2.2.0', '0.2.2.1') {
                $helperPins["Prismestra-Setup-$version-x64/$helper"] = Get-ClientSetupFileDigest $helperPath
            }
        }
        $receiptPath = Join-Path $archive 'build-receipt.json'
        @{ executables_sha256 = $helperPins } | ConvertTo-Json | Set-Content $receiptPath
        $candidate = @{
            SetupSha256 = 'c' * 64; Setup = 'Prismestra-Setup-0.2.2.0-x64.exe'; InstallerVersion = '0.2.2.0'
            ManifestSha256 = $installed.manifest_sha256; AppSha256 = $installed.app_sha256; BackendSha256 = $installed.backend_sha256
            BuildReceiptSha256 = Get-ClientSetupFileDigest $receiptPath
            SourcesSha256 = Get-ClientSetupFileDigest (Join-Path $archive 'Prismestra-Sources-0.2.2.0.zip')
        }
        $commit = 'd' * 40
        $before = Get-ClientRecoverySnapshot $candidate $archive $commit $sid $salt 'Before'
        Assert-Expected (!$before.Contains('manifest_commit') -and $before.payload_verified -and $before.tasks_enabled) 'Wrong before capture fields.'
        $candidate.SetupSha256 = 'e' * 64
        $candidate.Setup = 'Prismestra-Setup-0.2.2.1-x64.exe'
        $candidate.InstallerVersion = '0.2.2.1'
        $recoverySources = Join-Path $archive 'Prismestra-Sources-0.2.2.1.zip'
        $candidate.SourcesSha256 = Get-ClientSetupFileDigest $recoverySources
        $candidate.ManifestSha256 = $installed.manifest_sha256 = 'f' * 64
        $after = Get-ClientRecoverySnapshot $candidate $archive $commit $sid $salt 'After'
        $observations = [System.Text.Json.JsonDocument]::Parse((@{ before = $before; after = $after } | ConvertTo-Json -Depth 5))
        $receipt = [System.Text.Json.JsonDocument]::Parse((@{
            original_account = 'installed-owner'; elevation = 'same-account'
            installer_sha256 = $before.setup_sha256; manifest_sha256 = $before.manifest_sha256
            app_sha256 = $before.app_sha256; backend_sha256 = $before.backend_sha256
        } | ConvertTo-Json))
        $recovery = [System.Text.Json.JsonDocument]::Parse((@{
            commit = $commit; installer_version = $candidate.InstallerVersion
            setup_sha256 = $after.setup_sha256; manifest_sha256 = $after.manifest_sha256
            app_sha256 = $after.app_sha256; backend_sha256 = $after.backend_sha256
        } | ConvertTo-Json))
        try {
            $proof = Read-RecoveryUpgradeObservations $observations.RootElement $receipt.RootElement $recovery.RootElement
            Assert-Expected ($proof.after.manifest_commit -ceq $commit) 'Capture does not match the recovery receipt contract.'
        } finally { $observations.Dispose(); $receipt.Dispose(); $recovery.Dispose() }

        $registration.sid = 'S-1-5-21-1-2-3-1002'
        Assert-Rejected { Get-ClientRecoverySnapshot $candidate $archive $commit $sid $salt 'After' } 'does not own'
        $registration.sid = $sid
        Set-Content (Join-Path $runtime 'runtime.dll') 'changed bytes'
        Assert-Rejected { Get-ClientRecoverySnapshot $candidate $archive $commit $sid $salt 'After' } 'runtime file differs'
        Add-Content $componentPath ' '
        Assert-Rejected { Get-ClientRecoverySnapshot $candidate $archive $commit $sid $salt 'After' } 'evidence differs from its pin'
        $replacement = [IO.File]::Open($recoverySources, 'Append')
        try { $replacement.WriteByte(0) } finally { $replacement.Dispose() }
        Assert-Rejected { Get-ClientRecoverySnapshot $candidate $archive $commit $sid $salt 'After' } 'Sources archive changed'
    } finally { [IO.Directory]::Delete($temp, $true) }
}

Write-Output 'Client Setup evidence fixture checks passed.'
