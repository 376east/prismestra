[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$Sha256,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{64}$')][string]$ManifestSha256,
    [Parameter(Mandatory)][string]$ReportDirectory,
    [string]$PreviousInstaller,
    [string]$AlternateInstaller,
    [ValidatePattern('^[0-9a-f]{64}$')][string]$AlternateInstallerSha256,
    [string]$UpgradeRouteProbe,
    [ValidatePattern('^[0-9a-f]{64}$')][string]$UpgradeRouteProbeSha256,
    [switch]$Lightweight,
    [switch]$MinimumUpgrade,
    [switch]$DisposableRunner
)

$ErrorActionPreference = 'Stop'
if (-not $DisposableRunner -or $env:GITHUB_ACTIONS -cne 'true') {
    throw 'Use this installer test only on a disposable GitHub Actions runner.'
}
if ($MinimumUpgrade -and ($env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or !$PreviousInstaller -or !$Lightweight -or
    $AlternateInstaller -or $AlternateInstallerSha256 -or $UpgradeRouteProbe -or $UpgradeRouteProbeSha256)) {
    throw 'MinimumUpgrade requires a GitHub-hosted runner and the previous and candidate Light Setups.'
}
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if ($identity.IsSystem -or -not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) -or
    -not [Environment]::Is64BitProcess -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64') {
    throw 'Use an elevated x64 Windows PowerShell process under the disposable runner account.'
}

$appId = '9bb22971-3e88-434d-b212-ab8cf717799a'
$install = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'Prismestra'
$image = Join-Path $install 'Prismestra.exe'
$userRoot = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Prismestra'
$manifestPath = Join-Path $install 'install-manifest.json'
$updateJournal = Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) 'Prismestra\update-pending.json'
$backend = 'components/openrgb/runtime/OpenRGB.exe'
$runtimeDirectory = Split-Path -Parent (Join-Path $install $backend)
$setupRecoveryRoot = Join-Path (Split-Path -Parent $install) 'Prismestra-Setup-Recovery'
$shortcut = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Prismestra.lnk'
$arpKey = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{${appId}}_is1"
$policyKey = "HKLM:\SOFTWARE\Prismestra\Installer\$appId"
$policyDirectory = Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) (
    'Prismestra\Policies\' + $identity.User.Value)
$configurationDirectory = Join-Path $policyDirectory 'config'
$configurationPath = Join-Path $configurationDirectory 'Configuration.json'
$taskName = 'Prismestra-Backend-' + $identity.User.Value
$startupKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$pawnKey = 'HKLM:\SYSTEM\CurrentControlSet\Services\PawnIO'
$vcKey = 'HKLM:\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64'
$webViewKey = 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
$shell = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'

function Assert-Expected([bool]$Condition, [string]$Message) {
    if (-not $Condition) { throw $Message }
}

function Get-Sha256([string]$Path) {
    (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLowerInvariant()
}

function Get-PawnIOState {
    $registry = $null
    if (Test-Path -LiteralPath $pawnKey) {
        $service = Get-Item -LiteralPath $pawnKey
        try {
            $registry = [ordered]@{}
            foreach ($name in ($service.GetValueNames() | Sort-Object)) {
                $registry[$name] = [ordered]@{
                    kind = [string]$service.GetValueKind($name)
                    value = $service.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                }
            }
        } finally { $service.Dispose() }
    }
    $driver = Get-CimInstance -ClassName Win32_SystemDriver -Filter "Name = 'PawnIO'"
    $driverState = if ($null -ne $driver) {
        [ordered]@{ state = $driver.State; started = $driver.Started; start_mode = $driver.StartMode; path = $driver.PathName }
    }
    [ordered]@{
        registry = $registry
        driver = $driverState
    }
}

function Read-RegistryVersion($Hive, $View, [string]$Key, [string]$Name) {
    $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($Hive, $View)
    try {
        $entry = $base.OpenSubKey($Key)
        if ($null -ne $entry) {
            try {
                $parsed = $null
                if ([version]::TryParse([string]$entry.GetValue($Name), [ref]$parsed) -and $parsed -gt [version]'0.0.0.0') {
                    $parsed
                }
            } finally { $entry.Dispose() }
        }
    } finally { $base.Dispose() }
}

function Get-Runtimes {
    $vc = Get-ItemProperty -LiteralPath $vcKey -ErrorAction SilentlyContinue
    $vcVersion = if ($vc.Installed -eq 1 -and $null -ne $vc.Major -and $null -ne $vc.Minor -and
        $null -ne $vc.Bld -and $null -ne $vc.Rbld) {
        ([version]::new($vc.Major, $vc.Minor, $vc.Bld, $vc.Rbld)).ToString()
    }
    $vcFiles = [ordered]@{}
    foreach ($name in @('vcruntime140.dll', 'vcruntime140_1.dll', 'msvcp140.dll')) {
        $file = Get-Item -LiteralPath (Join-Path ([Environment]::SystemDirectory) $name) -ErrorAction SilentlyContinue
        if ($null -ne $file -and $file.Length -gt 0) { $vcFiles[$name] = $file.VersionInfo.FileVersion }
    }
    $webView = [ordered]@{}
    foreach ($entry in @(
        @{ scope = 'machine'; hive = 'LocalMachine'; view = 'Registry32'; base = [Environment]::GetFolderPath('ProgramFilesX86') },
        @{ scope = 'user'; hive = 'CurrentUser'; view = 'Default'; base = [Environment]::GetFolderPath('LocalApplicationData') }
    )) {
        $version = Read-RegistryVersion $entry.hive $entry.view $webViewKey 'pv'
        if ($null -eq $version) { continue }
        $runtime = Join-Path $entry.base "Microsoft\EdgeWebView\Application\$version"
        $webView[$entry.scope] = [ordered]@{
            version = $version.ToString()
            files_present = (Test-Path -LiteralPath (Join-Path $runtime 'msedgewebview2.exe') -PathType Leaf) -and
                (Test-Path -LiteralPath (Join-Path $runtime 'msedge.dll') -PathType Leaf)
        }
    }
    [ordered]@{
        vc_version = $vcVersion
        vc_files = $vcFiles
        webview = $webView
    }
}

function Test-RuntimesReady($Snapshot, [version]$MinimumVc) {
    ($null -ne $Snapshot.vc_version -and [version]$Snapshot.vc_version -ge $MinimumVc -and
        $Snapshot.vc_files.Count -eq 3 -and
        @($Snapshot.webview.Values | Where-Object { $_.files_present }).Count -ge 1)
}

function Assert-RuntimesRetained($Before, $After) {
    if ($null -eq $Before) { return }
    if ($null -ne $Before.vc_version) {
        Assert-Expected ($null -ne $After.vc_version -and [version]$After.vc_version -ge [version]$Before.vc_version) (
            'Uninstall removed or downgraded the shared x64 Visual C++ runtime.')
    }
    foreach ($name in $Before.vc_files.Keys) {
        Assert-Expected ($After.vc_files.Contains($name)) "Uninstall removed shared runtime file $name."
    }
    foreach ($scope in $Before.webview.Keys) {
        $prior = $Before.webview[$scope]
        if (-not $prior.files_present) { continue }
        $remaining = @($After.webview.Values | Where-Object {
            $_.files_present -and [version]$_.version -ge [version]$prior.version
        })
        Assert-Expected ($remaining.Count -ge 1) 'Uninstall removed or downgraded the shared WebView2 Runtime.'
    }
}

function Read-Startup([switch]$ExactString) {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Run')
    if ($null -eq $key) { return $null }
    try {
        $value = $key.GetValue('Prismestra', $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        if ($ExactString -and $null -ne $value) {
            Assert-Expected ($key.GetValueKind('Prismestra') -eq [Microsoft.Win32.RegistryValueKind]::String) (
                'The legacy startup fixture changed registry value kind.')
        }
        $value
    }
    finally { $key.Dispose() }
}

function Assert-ProductAbsent([switch]$AllowFixturePolicyDirectory) {
    $paths = @($install, $arpKey, $shortcut, $policyKey, $updateJournal)
    if (!$AllowFixturePolicyDirectory) { $paths += $policyDirectory }
    foreach ($path in $paths) {
        Assert-Expected (-not (Test-Path -LiteralPath $path)) "Unexpected product artifact: $path"
    }
    Assert-Expected ($null -eq (Read-Startup)) 'Unexpected Prismestra sign-in registration.'
    $scheduler = New-Object -ComObject 'Schedule.Service'
    $scheduler.Connect()
    try { $task = $scheduler.GetFolder('\').GetTask($taskName) }
    catch {
        if ($_.Exception.GetBaseException().HResult -ne -2147024894) { throw }
        return
    }
    Assert-Expected ($null -eq $task) 'Unexpected Prismestra backend task registration.'
}

function Assert-ProtectedInstall {
    $guard = Join-Path $PSScriptRoot 'guard.ps1'
    & $shell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $guard Check $install
    Assert-Expected ($LASTEXITCODE -eq 0) 'The installed files failed the Inno setup ACL and reparse checks.'
}

function Invoke-Installer([string]$Path, [string]$Options, [string]$Log) {
    $argsForInstaller = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART ' + $Options + ' /LOG="' + $Log + '"'
    $process = Start-Process -WindowStyle Hidden -FilePath $Path -Wait -PassThru -ArgumentList $argsForInstaller
    try { $process.ExitCode } finally { $process.Dispose() }
}

function Read-InterruptedPayload {
    $pins = [ordered]@{}
    foreach ($name in 'Prismestra.exe', 'install-manifest.json', 'Prismestra-Setup-Policy.exe',
        'Prismestra-Legacy-Startup.exe', 'components/openrgb/component-manifest.json', $backend) {
        $path = Join-Path $install $name
        $pins[$name] = if (Test-Path -LiteralPath $path -PathType Leaf) { Get-Sha256 $path } else { $null }
    }
    $pins | ConvertTo-Json -Compress
}

function Exercise-InterruptedUpgrade([string]$Candidate, [string]$Options, [string]$Alternate,
    [System.Collections.IDictionary]$Evidence) {
    Assert-Expected (-not (Test-Path -LiteralPath $updateJournal)) 'Expected an installation without a pending update.'
    $previousManifestHash = Get-Sha256 $manifestPath
    Assert-Expected ($previousManifestHash -cne $ManifestSha256) 'The replacement must change the installed manifest.'
    $interruptedLog = Join-Path $report 'interrupted-setup.log'
    $lock = [IO.File]::Open($manifestPath, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
    try {
        $Evidence.interrupted_exit_code = Invoke-Installer $Candidate $Options $interruptedLog
        Assert-Expected ($Evidence.interrupted_exit_code -eq 5) 'Setup must abort when it cannot replace the locked manifest.'
        Assert-Expected ((Get-Sha256 $manifestPath) -ceq $previousManifestHash) 'The locked previous manifest changed.'
    } finally {
        $lock.Dispose()
    }
    $entries = (Get-Content -LiteralPath $interruptedLog -Raw) -split '(?m)^.*-- File entry --\r?$'
    $destination = 'Dest filename: ' + [regex]::Escape($manifestPath) + '\r?$'
    Assert-Expected (@($entries | Where-Object {
        $_ -match "(?m)$destination" -and $_ -match 'DeleteFile failed; code 32\b'
    }).Count -eq 1) 'The Setup log did not show a sharing failure for the locked manifest.'
    Assert-ProtectedInstall
    $journalFile = Get-Item -LiteralPath $updateJournal -Force
    Assert-Expected (-not $journalFile.PSIsContainer -and -not ($journalFile.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
        (Get-Acl -LiteralPath $updateJournal).AreAccessRulesProtected) 'Expected a protected pending update file.'
    $journal = Get-Content -LiteralPath $updateJournal -Raw | ConvertFrom-Json
    Assert-Expected ($journal.version -eq 1 -and $null -eq $journal.owner -and $journal.managed -is [bool] -and
        -not $journal.managed -and $journal.setup_sha256 -ceq $Evidence.installer_sha256 -and
        $journal.previous.install_manifest_sha256 -ceq $previousManifestHash -and
        $journal.target.install_manifest_sha256 -ceq $ManifestSha256) 'The protected journal did not bind the pinned previous and target payloads.'
    $Evidence.journal_sha256 = Get-Sha256 $updateJournal
    $Evidence.previous_manifest_sha256 = $previousManifestHash
    $Evidence.target_manifest_sha256 = $ManifestSha256
    $payload = Read-InterruptedPayload
    $residue = $Evidence.synthetic_copy_residue
    $recoveryBucket = Join-Path $setupRecoveryRoot $Evidence.installer_sha256
    $residue.archive_root_existed = Test-Path -LiteralPath $setupRecoveryRoot
    $residue.archive_bucket_existed = Test-Path -LiteralPath $recoveryBucket
    # Model a copy temporary leaf left by an abrupt exit. The locked-copy Setup
    # attempt above is real and no Setup process is killed to inject this fixture.
    $residue.basename = 'is-' + [guid]::NewGuid().ToString('N').Substring(0, 10).ToUpperInvariant() + '.tmp'
    $source = Join-Path $runtimeDirectory $residue.basename
    $bytes = [Text.Encoding]::UTF8.GetBytes("Synthetic Inno copy residue: $($residue.basename)")
    $file = [IO.File]::Open($source, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try { $file.Write($bytes, 0, $bytes.Length) } finally { $file.Dispose() }
    Set-FixtureFileAcl $source
    $residue.original_sha256 = Get-Sha256 $source

    $alternateLog = Join-Path $report 'alternate-setup-refused.log'
    $Evidence.alternate_exit_code = Invoke-Installer $Alternate $Options $alternateLog
    Assert-Expected ($Evidence.alternate_exit_code -eq 7 -and (Get-Content -LiteralPath $alternateLog -Raw) -match
        'An interrupted update requires the same Setup and installation owner') 'The alternate Setup must refuse the pending update during preflight.'
    $Evidence.journal_after_refusal_sha256 = Get-Sha256 $updateJournal
    Assert-Expected ($Evidence.journal_after_refusal_sha256 -ceq $Evidence.journal_sha256 -and
        (Read-InterruptedPayload) -ceq $payload) 'The refused installer changed the staged journal or sampled payload.'
    $sourceFile = Get-Item -LiteralPath $source -Force
    Assert-Expected ($sourceFile -is [IO.FileInfo] -and $sourceFile.LinkType -ne 'HardLink' -and
        -not ($sourceFile.Attributes -band [IO.FileAttributes]::ReparsePoint)) (
        'The refused installer moved or replaced the original synthetic copy residue.')
    $residue.after_refusal_sha256 = Get-Sha256 $source
    Assert-Expected ($residue.after_refusal_sha256 -ceq $residue.original_sha256) (
        'The refused installer changed the synthetic copy residue.')
    $Evidence.refusal_verified = $true
}

function Confirm-SyntheticCopyResidue([System.Collections.IDictionary]$Evidence) {
    $residue = $Evidence.synthetic_copy_residue
    $source = Join-Path $runtimeDirectory $residue.basename
    $residue.removed_from_runtime = -not (Test-Path -LiteralPath $source)
    Assert-Expected $residue.removed_from_runtime 'The exact Setup retry left the synthetic copy residue in the runtime directory.'

    $bucket = Join-Path $setupRecoveryRoot $Evidence.installer_sha256
    foreach ($path in @($setupRecoveryRoot, $bucket)) {
        $directory = Get-Item -LiteralPath $path -Force
        Assert-Expected ($directory -is [IO.DirectoryInfo] -and
            -not ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) (
            'Expected a regular directory in the Setup residue archive.')
    }
    $preservedFiles = @(Get-ChildItem -LiteralPath $bucket -Force | Where-Object {
        $_.Name.StartsWith($residue.basename + '.', [StringComparison]::Ordinal)
    })
    Assert-Expected ($preservedFiles.Count -eq 1 -and $preservedFiles[0] -is [IO.FileInfo] -and
        $preservedFiles[0].LinkType -ne 'HardLink' -and
        -not ($preservedFiles[0].Attributes -band [IO.FileAttributes]::ReparsePoint)) (
        'The exact Setup retry did not preserve one regular copy of the synthetic residue.')
    $preserved = $preservedFiles[0]
    $residue.preserved_basename = $preserved.Name
    $residue.preserved_sha256 = Get-Sha256 $preserved.FullName
    Assert-Expected ($residue.preserved_sha256 -ceq $residue.original_sha256) (
        'The exact Setup retry changed the bytes of the preserved synthetic copy residue.')

    [IO.File]::Delete($preserved.FullName)
    if (!$residue.archive_bucket_existed -and @(Get-ChildItem -LiteralPath $bucket -Force).Count -eq 0) {
        [IO.Directory]::Delete($bucket)
    }
    if (!$residue.archive_root_existed -and @(Get-ChildItem -LiteralPath $setupRecoveryRoot -Force).Count -eq 0) {
        [IO.Directory]::Delete($setupRecoveryRoot)
    }
    $residue.verified = $true
}

function Exercise-MissingRuntimeRepair([string]$Candidate, [string]$Options, [System.Collections.IDictionary]$Evidence) {
    Assert-Expected (-not (Test-Path -LiteralPath $updateJournal)) 'Expected a completed installation before runtime repair.'
    Assert-Expected ((Get-Sha256 $Candidate) -ceq $Evidence.installer_sha256) 'Runtime repair must use the verified candidate Setup.'
    $componentPath = Join-Path $install 'components/openrgb/component-manifest.json'
    $component = Get-Content -LiteralPath $componentPath -Raw | ConvertFrom-Json
    $pin = @($component.files | Where-Object { $_.path -ceq 'runtime/libusb-1.0.dll' })
    Assert-Expected ($pin.Count -eq 1 -and $pin[0].sha256 -is [string] -and $pin[0].sha256 -cmatch '\A[0-9a-f]{64}\z') (
        'Expected one packaged libusb pin in the component manifest.')
    $path = Join-Path $install 'components/openrgb/runtime/libusb-1.0.dll'
    $file = Get-Item -LiteralPath $path -Force
    Assert-Expected (-not $file.PSIsContainer -and -not ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
        (Get-Sha256 $path) -ceq $pin[0].sha256) 'Expected the exact owned libusb leaf before testing repair.'
    $Evidence.runtime_sha256 = $pin[0].sha256
    $Evidence.component_manifest_sha256 = Get-Sha256 $componentPath
    Remove-Item -LiteralPath $path
    $Evidence.removed_before_repair = -not (Test-Path -LiteralPath $path)
    Assert-Expected $Evidence.removed_before_repair 'The runtime test file was not removed.'

    $appPin = (Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json).app_sha256
    Assert-Expected ((Get-Sha256 $image) -ceq $appPin) 'Expected the exact owned app before testing repair.'
    Remove-Item -LiteralPath $image
    Assert-Expected (-not (Test-Path -LiteralPath $image)) 'The app was not removed before repair.'

    $repairLog = Join-Path $report 'missing-runtime-repair.log'
    $Evidence.exit_code = Invoke-Installer $Candidate $Options $repairLog
    Assert-Expected ($Evidence.exit_code -eq 0 -and -not (Test-Path -LiteralPath $updateJournal)) (
        'The verified Setup must repair the missing app and runtime and finish the update.')
    Assert-ProtectedInstall
    $Evidence.repaired_runtime_sha256 = Get-Sha256 $path
    Assert-Expected ((Get-Sha256 $image) -ceq $appPin) 'Repair restored the wrong app bytes.'
    Assert-Expected ((Get-Sha256 $manifestPath) -ceq $ManifestSha256 -and
        (Get-Sha256 $componentPath) -ceq $Evidence.component_manifest_sha256 -and
        $Evidence.repaired_runtime_sha256 -ceq $Evidence.runtime_sha256) (
        'Runtime repair changed a manifest pin or restored different bytes.')
    $Evidence.verified = $true
}

function Get-RegisteredUninstaller {
    $entry = Get-ItemProperty -LiteralPath $arpKey
    Assert-Expected ($entry.DisplayName -eq 'Prismestra' -and $entry.InstallLocation.TrimEnd('\') -eq $install) (
        ("Unexpected Add or Remove Programs registration: name=$($entry.DisplayName), location=$($entry.InstallLocation)"))
    if ($entry.QuietUninstallString -notmatch '^"(?<path>[^"]+\\unins\d{3}\.exe)"(?:\s|$)') {
        throw 'The registered uninstaller path could not be verified.'
    }
    $uninstaller = [IO.Path]::GetFullPath($Matches.path)
    Assert-Expected ([IO.Path]::GetDirectoryName($uninstaller) -eq $install -and
        (Test-Path -LiteralPath $uninstaller -PathType Leaf)) 'The uninstaller is outside the verified application root.'
    $uninstaller
}

function New-FixturePolicyTree {
    $sid = $identity.User.Value
    $policies = Split-Path -Parent $policyDirectory
    $data = Split-Path -Parent $policies
    foreach ($path in @($data, $policies, $policyDirectory)) {
        $reader = if ($path -eq $policyDirectory) { $sid } else { 'BU' }
        $acl = [Security.AccessControl.DirectorySecurity]::new()
        $acl.SetSecurityDescriptorSddlForm("O:BAD:PAI(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;FRFX;;;$reader)")
        $null = [IO.FileSystemAclExtensions]::Create([IO.DirectoryInfo]::new($path), $acl)
        $directory = Get-Item -LiteralPath $path -Force
        Assert-Expected ($directory.PSIsContainer -and -not ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) (
            'Unexpected directory in the protected fixture policy tree.')
    }
}

function Set-FixtureFileAcl([string]$Path) {
    $sid = $identity.User.Value
    $acl = [Security.AccessControl.FileSecurity]::new()
    $acl.SetSecurityDescriptorSddlForm("O:BAD:P(A;;FA;;;BA)(A;;FA;;;SY)(A;;FRFX;;;$sid)")
    [IO.FileSystemAclExtensions]::SetAccessControl([IO.FileInfo]::new($Path), $acl)
}

function Initialize-ConfigurationFixture {
    New-FixturePolicyTree
    Assert-Expected (-not (Test-Path -LiteralPath $configurationPath)) 'Expected an empty protected OpenRGB configuration.'
    $sid = $identity.User.Value
    $acl = [Security.AccessControl.DirectorySecurity]::new()
    $acl.SetSecurityDescriptorSddlForm("O:BAD:PAI(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;FRFX;;;$sid)")
    $null = [IO.FileSystemAclExtensions]::Create([IO.DirectoryInfo]::new($configurationDirectory), $acl)
    $directory = Get-Item -LiteralPath $configurationDirectory -Force
    Assert-Expected ($directory.PSIsContainer -and -not ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) (
        'Expected a regular protected configuration directory.')
    $bytes = [Text.Encoding]::UTF8.GetBytes('{"profile_version":6,"profile_name":"Controller Configuration","controllers":[]}')
    $file = [IO.File]::Open($configurationPath, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try { $file.Write($bytes, 0, $bytes.Length) } finally { $file.Dispose() }
    Set-FixtureFileAcl $configurationPath
}

function Read-ConfigurationEvidence {
    $file = Get-Item -LiteralPath $configurationPath -Force
    $directory = Get-Item -LiteralPath $configurationDirectory -Force
    Assert-Expected (-not $file.PSIsContainer -and $directory.PSIsContainer -and
        -not (($file.Attributes -bor $directory.Attributes) -band [IO.FileAttributes]::ReparsePoint)) (
        'Expected a regular protected configuration and directory.')
    $fileAcl = Get-Acl -LiteralPath $configurationPath
    $directoryAcl = Get-Acl -LiteralPath $configurationDirectory
    Assert-Expected ($fileAcl.AreAccessRulesProtected -and $directoryAcl.AreAccessRulesProtected) (
        'Protected configuration ACL inheritance changed.')
    $sddl = [Text.Encoding]::UTF8.GetBytes($fileAcl.Sddl + "`n" + $directoryAcl.Sddl)
    [ordered]@{
        sha256 = Get-Sha256 $configurationPath
        acl_sha256 = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($sddl)).ToLowerInvariant()
    }
}

function Initialize-MinimumUpgradeFixture {
    $profile = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'upgrade-profile.fixture.json') -Raw | ConvertFrom-Json -AsHashtable
    $profile.lighting.setup.devices = @(@{
        id = 'door'; label = 'Saved door lighting'; role = 'canvas'; driver = @{ type = 'door_ble' }
        leds = 20; rate_hz = 20; enabled = $false
    })
    $profile.lighting.setup.canvas.points = @(0..19 | ForEach-Object { @{ device = 'door'; led = $_; x = $_; y = 0 } })
    $profile.lighting.groups.door = @('door')
    $bindings = @{
        version = 1; devices = @{ door = @{ type = 'ble'; address = 1 } }
        monitors = @{ monitors = @() }; door_brightness = 80
    }
    $null = New-Item -ItemType Directory -Path $userRoot
    $null = New-Item -ItemType Directory -Path (Join-Path $userRoot 'state')
    $profile | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath (Join-Path $userRoot 'profile.json') -Encoding utf8NoBOM
    $bindings | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $userRoot 'state/lighting-local.json') -Encoding utf8NoBOM
}

function Remove-PinnedFixture([string]$Root, [System.Collections.IDictionary]$Pins, [string[]]$Directories) {
    # This runs only after uninstall and only on a fixture root this test created.
    # Validate the exact tree before removing any entry. Never recurse on removal.
    $actual = @(
        foreach ($relative in (@('') + $Directories)) {
            $path = if ($relative) { Join-Path $Root $relative } else { $Root }
            $directory = Get-Item -LiteralPath $path -Force
            Assert-Expected ($directory.PSIsContainer -and -not ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) (
                'Unexpected directory in the fixture cleanup tree.')
            foreach ($entry in Get-ChildItem -LiteralPath $path -Force) {
                Assert-Expected (-not ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)) (
                    'Refusing to remove a fixture tree containing a reparse point.')
                if ($relative) { "$relative/$($entry.Name)" } else { $entry.Name }
            }
        }
    )
    $expected = $Directories + @($Pins.Keys)
    Assert-Expected ($actual.Count -eq $expected.Count -and
        -not (Compare-Object -ReferenceObject $expected -DifferenceObject $actual -CaseSensitive)) (
        'Refusing to remove a fixture tree with missing or unexpected entries.')
    foreach ($relative in $Pins.Keys) {
        $path = Join-Path $Root $relative
        Assert-Expected ((Test-Path -LiteralPath $path -PathType Leaf) -and (Get-Sha256 $path) -ceq $Pins[$relative]) (
            "Refusing to remove changed fixture file: $relative")
    }
    foreach ($relative in $Pins.Keys) {
        [IO.File]::Delete((Join-Path $Root $relative))
    }
    for ($i = $Directories.Count - 1; $i -ge 0; $i--) {
        [IO.Directory]::Delete((Join-Path $Root $Directories[$i]))
    }
    [IO.Directory]::Delete($Root)
}

function Remove-UnprovisionedConfigurationFixture {
    if (!$ownedPolicyFixture -or $receipt.upgrade_verified -or !$configurationEvidence.before -or
        !(Test-Path -LiteralPath $policyDirectory)) { return }
    Assert-ProductAbsent -AllowFixturePolicyDirectory
    $current = Read-ConfigurationEvidence
    Assert-Expected ($current.sha256 -ceq $configurationEvidence.before.sha256 -and
        $current.acl_sha256 -ceq $configurationEvidence.before.acl_sha256) (
        'Refusing to remove the changed configuration fixture.')
    Remove-PinnedFixture $policyDirectory @{'config/Configuration.json' = $current.sha256} @('config')
}

function Invoke-UpgradeRouteProbe([string]$Operation) {
    $output = & $UpgradeRouteProbe $Operation $userRoot
    Assert-Expected ($LASTEXITCODE -eq 0) "The upgrade route probe failed during $Operation."
    if ($Operation -eq 'verify') {
        $result = $output | ConvertFrom-Json
        Assert-Expected ($result.routes.Count -eq 5) 'The upgrade route probe did not resolve five routes.'
        return $result
    }
}

function Test-ForeignManagedTask([string]$Candidate, [string]$Options, [string]$CurrentHash, [string]$PreviousHash,
    [System.Collections.IDictionary]$Evidence) {
    Assert-Expected ($CurrentHash -cne $PreviousHash) 'Managed uninstall requires two distinct application pins.'
    $sid = $identity.User.Value
    $scheduler = New-Object -ComObject 'Schedule.Service'
    $scheduler.Connect()
    $folder = $scheduler.GetFolder('\')
    New-FixturePolicyTree
    $record = @{ version = 1; executable = $image; sid = $sid; app_sha256 = $CurrentHash; previous_app_sha256 = $PreviousHash }
    $policy = @{ version = 1; sid = $sid; endpoint = '127.0.0.1:17422'; app_sha256 = $PreviousHash; runtime_sha256 = @{} }
    $pins = @{}
    foreach ($file in @('installation', 'policy')) {
        $value = if ($file -eq 'installation') { $record } else { $policy }
        $path = Join-Path $policyDirectory "$file.json"
        [IO.File]::WriteAllText($path, ($value | ConvertTo-Json -Compress))
        Set-FixtureFileAcl $path
        $pins[$path] = Get-Sha256 $path
    }
    $null = New-Item -Path $policyKey -Force
    $null = New-ItemProperty -LiteralPath $policyKey -Name PolicySid -PropertyType String -Value $sid
    $definition = $scheduler.NewTask(0)
    $definition.Principal.UserId = $sid
    $definition.Principal.LogonType = 3
    $definition.Principal.RunLevel = 1
    $definition.Settings.Enabled = $false
    $action = $definition.Actions.Create(0)
    $action.Path = $image
    $action.WorkingDirectory = $install
    $action.Arguments = '--foreign-fixture'
    $taskAcl = "O:BAG:BAD:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGX;;;$sid)"
    $foreign = $folder.RegisterTaskDefinition($taskName, $definition, 0x32, $sid, $null, 3, $taskAcl)
    $foreignXml = [string]$foreign.Xml
    try {
        $startupBefore = Read-Startup -ExactString
        Assert-Expected ($startupBefore -ceq $legacyStartupCommand) 'Expected loaded legacy startup to survive rejected operations.'
        $payloadBefore = Read-InterruptedPayload
        $configurationBefore = Read-ConfigurationEvidence
        Assert-Expected ((Get-Sha256 $Candidate) -ceq $Evidence.installer_sha256 -and
            -not (Test-Path -LiteralPath $updateJournal)) 'Expected the exact candidate and no update journal before task conflict.'

        $refusalLog = Join-Path $report 'upgrade-foreign-task.log'
        $Evidence.exit_code = Invoke-Installer $Candidate $Options $refusalLog
        $diagnostic = 'Existing task action belongs to a different installation.'
        Assert-Expected ($Evidence.exit_code -eq 7 -and
            (Get-Content -LiteralPath $refusalLog -Raw).Contains($diagnostic, [StringComparison]::Ordinal)) (
            'Setup must refuse upgrade inspection because the existing task has a foreign action.')
        $Evidence.diagnostic = $diagnostic
        $configurationAfter = Read-ConfigurationEvidence
        Assert-Expected (-not (Test-Path -LiteralPath $updateJournal) -and
            (Get-ItemPropertyValue -LiteralPath $policyKey -Name PolicySid) -ceq $sid -and
            $folder.GetTask($taskName).Xml -ceq $foreignXml -and
            (Read-InterruptedPayload) -ceq $payloadBefore -and
            $configurationAfter.sha256 -ceq $configurationBefore.sha256 -and
            $configurationAfter.acl_sha256 -ceq $configurationBefore.acl_sha256) (
            'Setup changed protected state while refusing the foreign task.')
        foreach ($path in $pins.Keys) {
            Assert-Expected ((Get-Sha256 $path) -ceq $pins[$path]) "Setup altered a protected ownership file after refusing the foreign task: $path"
        }
        $Evidence.protected_state_unchanged = $true

        $uninstaller = Get-RegisteredUninstaller
        $marker = Get-Item -LiteralPath $policyKey
        try {
            $markerName = 'PolicySid'
            $wrongOwner = 1
            Assert-Expected ($marker.GetValueKind($markerName) -eq [Microsoft.Win32.RegistryValueKind]::String -and
                $marker.GetValue($markerName) -ceq $sid) 'Unexpected owner before the invalid PolicySid fixture.'
            $null = New-ItemProperty -LiteralPath $policyKey -Name $markerName -PropertyType DWord -Value $wrongOwner -Force
            try {
                $markerLog = Join-Path $report 'uninstall-invalid-policy-owner.log'
                $markerExit = Invoke-Installer $uninstaller '' $markerLog
                Assert-Expected ($markerExit -ne 0 -and (Get-Content -LiteralPath $markerLog -Raw).Contains(
                    'The Prismestra policy ownership entry is invalid.', [StringComparison]::Ordinal)) (
                    'Uninstall must reject a non-string PolicySid before managed cleanup.')
                Assert-Expected ($marker.GetValueKind($markerName) -eq [Microsoft.Win32.RegistryValueKind]::DWord -and
                    $marker.GetValue($markerName) -eq $wrongOwner -and $folder.GetTask($taskName).Xml -ceq $foreignXml -and
                    (Read-Startup -ExactString) -ceq $startupBefore -and
                    (Read-InterruptedPayload) -ceq $payloadBefore -and -not (Test-Path -LiteralPath $updateJournal)) (
                    'Uninstall changed the marker, startup, task or payload after rejecting the invalid owner.')
                foreach ($path in $pins.Keys) {
                    Assert-Expected ((Get-Sha256 $path) -ceq $pins[$path]) "Uninstall changed protected policy after rejecting the invalid owner: $path"
                }
            } finally {
                if ($marker.GetValueNames() -ccontains $markerName -and
                    $marker.GetValueKind($markerName) -eq [Microsoft.Win32.RegistryValueKind]::DWord -and
                    $marker.GetValue($markerName) -eq $wrongOwner) {
                    $null = New-ItemProperty -LiteralPath $policyKey -Name $markerName -PropertyType String -Value $sid -Force
                }
            }
        } finally { $marker.Dispose() }

        $uninstallRefusalLog = Join-Path $report 'uninstall-foreign-task.log'
        $refusal = Invoke-Installer $uninstaller '' $uninstallRefusalLog
        Assert-Expected ((Get-Content -LiteralPath $uninstallRefusalLog -Raw).Contains(
            'Could not verify the installer-owned managed PC policy.', [StringComparison]::Ordinal)) (
            'Uninstall did not refuse the foreign managed task during preflight.')
        Assert-Expected ($refusal -ne 0 -and (Test-Path -LiteralPath $image) -and
            (Get-ItemPropertyValue -LiteralPath $policyKey -Name PolicySid) -eq $sid -and
            (Read-Startup -ExactString) -ceq $startupBefore -and
            $folder.GetTask($taskName).Xml -ceq $foreignXml) (
                'Uninstall changed startup, the foreign task or protected product state after refusal.')
        foreach ($path in $pins.Keys) {
            Assert-Expected ((Get-Sha256 $path) -ceq $pins[$path]) "Uninstall altered a protected ownership file after refusing the foreign task: $path"
        }
    } finally {
        try {
            if ($folder.GetTask($taskName).Xml -ceq $foreignXml) {
                $action.Arguments = '--installed-backend-helper'
                $null = $folder.RegisterTaskDefinition($taskName, $definition, 0x34, $sid, $null, 3, $taskAcl)
            }
        } catch {
            $failures.Add("Could not restore the unchanged scheduler fixture: $($_.Exception.Message)")
        }
    }
}

function Copy-PrerequisiteLogs([DateTime]$Since, [string]$Destination) {
    $files = @(Get-ChildItem -LiteralPath $env:TEMP -File -ErrorAction SilentlyContinue | Where-Object {
        $_.LastWriteTimeUtc -ge $Since -and $_.Name -match '^(dd_vcredist.*|dd_vcRuntime.*|msedge_installer.*|MicrosoftEdgeUpdate.*)\.log$'
    })
    $machineEdgeLog = Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) 'Microsoft\EdgeUpdate\Log\MicrosoftEdgeUpdate.log'
    $edge = Get-Item -LiteralPath $machineEdgeLog -ErrorAction SilentlyContinue
    if ($null -ne $edge -and $edge.LastWriteTimeUtc -ge $Since) { $files += $edge }
    $index = 0
    foreach ($file in $files) {
        if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) { continue }
        $index++
        Copy-Item -LiteralPath $file.FullName -Destination (Join-Path $Destination "prerequisite-$index-$($file.Name)")
    }
}

$report = [IO.Path]::GetFullPath($ReportDirectory)
foreach ($artifactRoot in @($install, $policyDirectory, $userRoot)) {
    Assert-Expected ($report -ne $artifactRoot -and
        -not $report.StartsWith($artifactRoot + '\', [StringComparison]::OrdinalIgnoreCase)) (
        'The report directory must be outside Prismestra installation and policy directories.')
}
Assert-Expected (-not (Test-Path -LiteralPath $report)) 'Use a new report directory.'
$null = New-Item -ItemType Directory -Path $report
$setupLog = Join-Path $report 'setup.log'
$uninstallLog = Join-Path $report 'uninstall.log'
$started = [DateTime]::UtcNow
$failures = [Collections.Generic.List[string]]::new()
$receipt = [ordered]@{
    version = 1
    scope = 'production_offline_installer_lifecycle'
    result = 'failed'
    previous = $null
    saved_data_sha256 = $null
    upgrade_verified = $false
    installer_sha256 = $null
    setup_exit_code = $null
    uninstall_exit_code = $null
    reboot_required = $false
    install_verified = $false
    uninstall_verified = $false
    managed_uninstall_verified = $false
    loaded_startup_removed = $false
    runtimes_before = $null
    runtimes_installed = $null
    runtimes_after = $null
    pawnio_before = $null
    pawnio_after = $null
    prereq_installer_log_mentions = @()
    application_launched_by_test = $false
    network_isolation_exercised = $false
}
$setupAttempted = $false
$legacyStartupCommand = '"' + $image + '" --installed --autostart'
$loadedStartupFixture = $false
$ownedPolicyFixture = $false
$savedData = [ordered]@{}
$receiptName = 'offline-setup.json'
if ($MinimumUpgrade) {
    $receipt.scope = 'release_minimum_upgrade'
    $receipt.saved_data_before = $null
    $receipt.saved_data_after = $null
    $receiptName = 'production-upgrade-minimum.json'
} elseif ($PreviousInstaller) {
    $receipt.scope = 'production_upgrade_lifecycle'
    $receipt.startup_preserved_on_upgrade = $false
    $receipt.startup_preserved_on_repair = $false
    $receiptName = 'production-upgrade.json'
    $temperatureEvidence = [ordered]@{
        commit = $Commit; installer_sha256 = $Sha256; scope = 'saved_catalog_resolution'
        result = 'incomplete'; before = $null; after = $null
    }
    $configurationEvidence = [ordered]@{
        commit = $Commit; installer_sha256 = $Sha256; scope = 'preexisting_protected_fixture'
        result = 'incomplete'; before = $null; after = $null
    }
    $recoveryEvidence = [ordered]@{
        scope = 'production_update_file_lock'
        installer_sha256 = $null
        previous_setup_sha256 = $null
        alternate_setup_sha256 = $null
        interrupted_exit_code = $null
        alternate_exit_code = $null
        journal_sha256 = $null
        journal_after_refusal_sha256 = $null
        previous_manifest_sha256 = $null
        target_manifest_sha256 = $null
        refusal_verified = $false
        recovered = $false
        synthetic_copy_residue = [ordered]@{
            scope = 'synthetic_inno_copy_residue'
            basename = $null
            original_sha256 = $null
            after_refusal_sha256 = $null
            preserved_basename = $null
            preserved_sha256 = $null
            removed_from_runtime = $false
            archive_root_existed = $null
            archive_bucket_existed = $null
            verified = $false
        }
    }
    $receipt.recovery = $recoveryEvidence
    $receipt.runtime_repair = [ordered]@{
        scope = 'production_missing_pinned_runtime'
        installer_sha256 = $null
        file = 'runtime/libusb-1.0.dll'
        runtime_sha256 = $null
        component_manifest_sha256 = $null
        repaired_runtime_sha256 = $null
        removed_before_repair = $false
        exit_code = $null
        verified = $false
    }
    $receipt.foreign_task = [ordered]@{
        scope = 'production_foreign_backend_task_preflight'
        installer_sha256 = $null
        exit_code = $null
        diagnostic = $null
        protected_state_unchanged = $false
    }
}
try {
    $installerPath = (Resolve-Path -LiteralPath $Installer).Path
    Assert-Expected ([IO.Path]::GetExtension($installerPath) -ieq '.exe') 'Expected a compiled Setup EXE.'
    $receipt.installer_sha256 = Get-Sha256 $installerPath
    Assert-Expected ($receipt.installer_sha256 -ceq $Sha256.ToLowerInvariant()) 'Setup EXE SHA-256 mismatch.'
    Assert-ProductAbsent
    $receipt.runtimes_before = Get-Runtimes
    $receipt.pawnio_before = Get-PawnIOState
    # No optional PawnIO, launch or autostart selections.
    $options = '/SP- /TASKS="" /RESTARTEXITCODE=3010'
    if ($MinimumUpgrade) {
        if ([IO.Path]::GetFileName($installerPath) -cnotmatch '^Prismestra-Setup-(?<version>[0-9]+(?:\.[0-9]+){3})-x64\.exe$') {
            throw 'Minimum upgrade requires the candidate Light Setup.'
        }
        $candidateVersion = $Matches.version
    } elseif ($PreviousInstaller) {
        Assert-Expected ($Lightweight -and $AlternateInstaller -and $AlternateInstallerSha256) (
            'Recovery requires both verified compiled Setup variants for this candidate.')
        $alternatePath = (Resolve-Path -LiteralPath $AlternateInstaller).Path
        $candidateName = [IO.Path]::GetFileName($installerPath)
        Assert-Expected ($candidateName -cmatch '^Prismestra-Setup-[0-9]+(?:\.[0-9]+){3}-x64\.exe$' -and
            [IO.Path]::GetFileName($alternatePath) -ceq $candidateName.Replace('Prismestra-Setup-', 'Prismestra-Setup-Offline-') -and
            $AlternateInstallerSha256 -cne $receipt.installer_sha256 -and
            (Get-Sha256 $alternatePath) -ceq $AlternateInstallerSha256) 'The alternate Setup does not match its candidate digest.'
        $recoveryEvidence.installer_sha256 = $receipt.installer_sha256
        $recoveryEvidence.alternate_setup_sha256 = $AlternateInstallerSha256
        Assert-Expected ($UpgradeRouteProbe -and $UpgradeRouteProbeSha256) 'Missing the exact-run upgrade route probe.'
        $UpgradeRouteProbe = (Resolve-Path -LiteralPath $UpgradeRouteProbe).Path
        $probe = Get-Item -LiteralPath $UpgradeRouteProbe
        Assert-Expected ($probe.Name -ceq 'setup_upgrade_routes.exe' -and -not $probe.PSIsContainer -and
            -not ($probe.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
            (Get-Sha256 $UpgradeRouteProbe) -ceq $UpgradeRouteProbeSha256) 'Unexpected upgrade route probe.'
        $temperatureEvidence.probe_sha256 = $UpgradeRouteProbeSha256
    }
    if ($PreviousInstaller) {
        Assert-Expected (-not (Test-Path -LiteralPath $userRoot)) 'Upgrade requires a fresh runner profile.'
        $baseline = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'stable-upgrade-baseline.lock.json') -Raw | ConvertFrom-Json
        if ($MinimumUpgrade) {
            Assert-Expected ([version]$candidateVersion -gt [version]$baseline.version) (
                'Minimum upgrade requires a candidate version above the pinned release.')
        }
        $previous = Get-Item -LiteralPath $PreviousInstaller
        Assert-Expected ($previous.Name -ceq $baseline.file -and $previous.Length -eq $baseline.size -and
            (Get-Sha256 $previous.FullName) -ceq $baseline.sha256) 'Previous release has an unexpected name, size or SHA-256.'
        $setupAttempted = $true
        $baselineOptions = if ($MinimumUpgrade) { $options } else { '/SP- /TASKS=autostart /RESTARTEXITCODE=3010' }
        $baselineExit = Invoke-Installer $previous.FullName $baselineOptions (Join-Path $report 'previous-setup.log')
        Assert-Expected ($baselineExit -eq 0) "Previous Setup returned $baselineExit. Upgrade requires a completed installation."
        Assert-ProtectedInstall
        $previousManifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
        Assert-Expected ($previousManifest.product -ceq 'Prismestra' -and
            [string]::IsNullOrEmpty($previousManifest.data_namespace) -and
            $previousManifest.commit -ceq $baseline.commit -and $previousManifest.installer_version -ceq $baseline.version -and
            (Get-Sha256 $image) -ceq $previousManifest.app_sha256 -and
            (Get-Sha256 (Join-Path $install $backend)) -ceq $previousManifest.backend.sha256) 'Previous installed payload does not match the pinned release.'
        $null = Get-RegisteredUninstaller
        $receipt.previous = [ordered]@{
            version = $baseline.version
            commit = $baseline.commit
            installer_sha256 = $baseline.sha256
            app_sha256 = $previousManifest.app_sha256
            backend_sha256 = $previousManifest.backend.sha256
        }
        Assert-Expected (-not (Test-Path -LiteralPath $userRoot)) 'Previous Setup touched the synthetic profile location.'
    }
    if ($MinimumUpgrade) {
        Initialize-MinimumUpgradeFixture
        foreach ($name in 'profile.json', 'state/lighting-local.json') {
            $savedData[$name] = Get-Sha256 (Join-Path $userRoot $name)
        }
        $receipt.saved_data_before = $savedData
    } elseif ($PreviousInstaller) {
        $selectedTasks = 'Inno Setup: Selected Tasks'
        Assert-Expected ((Get-ItemPropertyValue -LiteralPath $arpKey -Name $selectedTasks) -ceq 'autostart') (
            'Previous Setup did not record the selected autostart task.')
        # An elevated runner may have no original ordinary user to register startup for.
        if ($null -eq (Read-Startup)) {
            if (-not (Test-Path -LiteralPath $startupKey -PathType Container)) {
                $null = New-Item -Path $startupKey
            }
            $null = New-ItemProperty -LiteralPath $startupKey -Name 'Prismestra' -PropertyType String -Value $legacyStartupCommand
        }
        Assert-Expected ((Read-Startup -ExactString) -ceq $legacyStartupCommand) 'Expected the exact owned legacy startup entry.'
        $loadedStartupFixture = $true
        # Leave startup tasks to Setup defaults while suppressing the other options.
        $options = '/SP- /MERGETASKS="!launch,!pawnio" /RESTARTEXITCODE=3010'
        $recoveryEvidence.previous_setup_sha256 = $baseline.sha256
        [void][IO.Directory]::CreateDirectory((Join-Path $userRoot 'state/assets'))
        Invoke-UpgradeRouteProbe seed
        $temperatureEvidence.before = Invoke-UpgradeRouteProbe verify
        $files = [ordered]@{
            'state/lighting-local.json' = '{"version":1,"devices":{},"monitors":{"monitors":[]},"door_brightness":80}'
            'state/assets/ci-upgrade.txt' = 'Synthetic Prismestra upgrade fixture.'
        }
        foreach ($name in $files.Keys) {
            $path = Join-Path $userRoot $name
            [IO.File]::WriteAllText($path, $files[$name], [Text.UTF8Encoding]::new($false))
        }
        foreach ($name in (@('profile.json', 'state/sensor-sources.json') + @($files.Keys))) {
            $savedData[$name] = Get-Sha256 (Join-Path $userRoot $name)
        }
        $receipt.saved_data_sha256 = $savedData
        $ownedPolicyFixture = !(Test-Path -LiteralPath $policyDirectory)
        Initialize-ConfigurationFixture
        $configurationEvidence.before = Read-ConfigurationEvidence
        Exercise-InterruptedUpgrade $installerPath $options $alternatePath $recoveryEvidence
        Assert-Expected ((Get-ItemPropertyValue -LiteralPath $arpKey -Name $selectedTasks) -ceq 'autostart' -and
            (Read-Startup -ExactString) -ceq $legacyStartupCommand) 'Interrupted update or refusal changed the legacy startup fixture.'
    }
    $setupAttempted = $true
    $receipt.setup_exit_code = Invoke-Installer $installerPath $options $setupLog
    $log = if (Test-Path -LiteralPath $setupLog -PathType Leaf) { Get-Content -LiteralPath $setupLog -Raw } else { '' }
    $receipt.reboot_required = $receipt.setup_exit_code -in @(8, 1641, 3010) -or
        $log -match 'Restart Windows to complete|exit code (1641|3010)\b'
    $receipt.prereq_installer_log_mentions = @([regex]::Matches(
        $log, '(?im)\b(vc_redist\.x64\.exe|MicrosoftEdgeWebView2RuntimeInstallerX64\.exe|MicrosoftEdgeWebview2Setup\.exe) exit code (\d+)'
    ) | ForEach-Object { $_.Value })
    Assert-Expected ($receipt.setup_exit_code -in @(0, 3010)) "Setup returned $($receipt.setup_exit_code)."
    Assert-Expected (-not (Test-Path -LiteralPath $updateJournal)) (
        'Setup reported success or reboot with an unfinished protected update.')
    Assert-Expected (Test-Path -LiteralPath $setupLog -PathType Leaf) 'Setup did not write its log.'
    Assert-Expected ($log -notmatch '(?im)\bPawnIO_setup\.exe exit code') 'Optional PawnIO installer ran.'
    $receipt.runtimes_installed = Get-Runtimes
    Assert-ProtectedInstall
    $receipt.manifest_sha256 = Get-Sha256 $manifestPath
    Assert-Expected ($receipt.manifest_sha256 -ceq $ManifestSha256) 'Installed manifest SHA-256 differs from the candidate.'
    $manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
    $webview = if ($Lightweight) { $manifest.prerequisites.webview2_bootstrapper } else { $manifest.prerequisites.webview2_x64 }
    $webviewFile = if ($Lightweight) { 'MicrosoftEdgeWebview2Setup.exe' } else { 'MicrosoftEdgeWebView2RuntimeInstallerX64.exe' }
    $webviewSizeMatches = if ($Lightweight) { $webview.size -lt 10MB } else { $webview.size -ge 30MB }
    Assert-Expected ($manifest.version -eq 1 -and $manifest.product -ceq 'Prismestra' -and
        [string]::IsNullOrEmpty($manifest.data_namespace) -and $manifest.commit -ceq $Commit -and
        $manifest.prerequisites.vc_redist_x64.file -ceq 'vc_redist.x64.exe' -and
        $manifest.prerequisites.vc_redist_x64.sha256 -cmatch '^[a-f0-9]{64}$' -and
        $manifest.prerequisites.vc_redist_x64.size -ge 10MB -and
        $webview.file -ceq $webviewFile -and $webview.sha256 -cmatch '^[a-f0-9]{64}$' -and
        $webviewSizeMatches) 'Expected a production manifest with the selected prerequisites.'
    $receipt.commit = $manifest.commit
    $receipt.app_sha256 = Get-Sha256 $image
    $receipt.backend_sha256 = Get-Sha256 (Join-Path $install $backend)
    Assert-Expected ($receipt.app_sha256 -ceq $manifest.app_sha256 -and
        $receipt.backend_sha256 -ceq $manifest.backend.sha256 -and $manifest.backend.relative_executable -ceq $backend) (
        'Installed app or OpenRGB differs from the package SHA-256 pins.')
    $minimumVc = [version]$manifest.minimum_vc_runtime
    Assert-Expected (Test-RuntimesReady $receipt.runtimes_installed $minimumVc) (
        'Installed shared runtime registration or runtime binaries are missing.')
    $null = Get-RegisteredUninstaller
    Assert-Expected (Test-Path -LiteralPath $shortcut -PathType Leaf) 'Common Start menu shortcut is missing.'
    $link = (New-Object -ComObject 'WScript.Shell').CreateShortcut($shortcut)
    Assert-Expected ($link.TargetPath -eq $image -and $link.WorkingDirectory -eq $install -and
        $link.Arguments -ceq '--installed') 'Start menu shortcut does not target the normal installed app.'
    if ($PreviousInstaller) {
        Assert-Expected (-not $receipt.reboot_required -and
            [version]$manifest.installer_version -gt [version]$baseline.version) 'Production upgrade needs a completed, higher installer version.'
    }
    if ($MinimumUpgrade) {
        Assert-Expected ($manifest.installer_version -ceq $candidateVersion) 'Installed version differs from the candidate Light Setup filename.'
        $receipt.saved_data_after = [ordered]@{}
        foreach ($name in $savedData.Keys) {
            $receipt.saved_data_after[$name] = Get-Sha256 (Join-Path $userRoot $name)
            Assert-Expected ($receipt.saved_data_after[$name] -ceq $savedData[$name]) "Upgrade changed synthetic data: $name"
        }
        $receipt.upgrade_verified = $true
    } elseif ($PreviousInstaller) {
        Assert-Expected ($log.Contains('Sign-in startup preference: preserve.', [StringComparison]::Ordinal) -and
            (Get-ItemPropertyValue -LiteralPath $arpKey -Name $selectedTasks) -ceq '' -and
            (Read-Startup -ExactString) -ceq $legacyStartupCommand) 'Upgrade replayed a previous startup selection or changed the legacy Run value.'
        $receipt.startup_preserved_on_upgrade = $true
        Confirm-SyntheticCopyResidue $recoveryEvidence
        $receipt.runtime_repair.installer_sha256 = $receipt.installer_sha256
        Exercise-MissingRuntimeRepair $installerPath $options $receipt.runtime_repair
        $repairLog = Get-Content -LiteralPath (Join-Path $report 'missing-runtime-repair.log') -Raw
        Assert-Expected ($repairLog.Contains('Sign-in startup preference: preserve.', [StringComparison]::Ordinal) -and
            (Read-Startup -ExactString) -ceq $legacyStartupCommand) 'Repair changed the legacy startup preference or Run value.'
        $receipt.startup_preserved_on_repair = $true
        foreach ($name in $savedData.Keys) {
            Assert-Expected ((Get-Sha256 (Join-Path $userRoot $name)) -ceq $savedData[$name]) "Upgrade changed synthetic data: $name"
        }
        $temperatureEvidence.after = Invoke-UpgradeRouteProbe verify
        Assert-Expected (($temperatureEvidence.before | ConvertTo-Json -Depth 6 -Compress) -ceq
            ($temperatureEvidence.after | ConvertTo-Json -Depth 6 -Compress)) 'Upgrade changed the resolved temperature routes.'
        $temperatureEvidence.result = 'passed'
        $configurationEvidence.after = Read-ConfigurationEvidence
        Assert-Expected ($configurationEvidence.before.sha256 -ceq $configurationEvidence.after.sha256 -and
            $configurationEvidence.before.acl_sha256 -ceq $configurationEvidence.after.acl_sha256) (
            'Upgrade changed protected OpenRGB Configuration.json bytes or ACLs.')
        $configurationEvidence.result = 'passed'
        $recoveryEvidence.recovered = $true
        $receipt.upgrade_verified = $true
    } else {
        Assert-Expected ($null -eq (Read-Startup)) 'Setup selected autostart unexpectedly.'
    }
    $receipt.installer_version = $manifest.installer_version
    $receipt.install_verified = $true
} catch {
    $failures.Add($_.Exception.Message)
} finally {
    if ($setupAttempted) {
        try {
            $hadInstaller = Test-Path -LiteralPath $arpKey
            $managedFixtureVerified = $false
            if ($hadInstaller) {
                Assert-ProtectedInstall
                if ($receipt.upgrade_verified -and !$MinimumUpgrade) {
                    try {
                        $previousFailures = $failures.Count
                        $receipt.foreign_task.installer_sha256 = $receipt.installer_sha256
                        Test-ForeignManagedTask $installerPath $options $receipt.app_sha256 $receipt.previous.app_sha256 $receipt.foreign_task
                        $managedFixtureVerified = $failures.Count -eq $previousFailures
                    } catch { $failures.Add($_.Exception.Message) }
                }
                $loadedStartupFixture = $loadedStartupFixture -and (Read-Startup) -ceq $legacyStartupCommand
                if ($receipt.upgrade_verified -and !$MinimumUpgrade) {
                    Assert-Expected ((Get-Sha256 $image) -ceq $receipt.app_sha256) (
                        'Expected the exact owned app before testing uninstall with the app missing.')
                    Remove-Item -LiteralPath $image
                    Assert-Expected (-not (Test-Path -LiteralPath $image)) 'The app was not removed before uninstall.'
                }
                $receipt.uninstall_exit_code = Invoke-Installer (Get-RegisteredUninstaller) '' $uninstallLog
                Assert-Expected ($receipt.uninstall_exit_code -eq 0) "Uninstaller returned $($receipt.uninstall_exit_code)."
                Assert-Expected (Test-Path -LiteralPath $uninstallLog -PathType Leaf) 'Uninstaller did not write its log.'
            }
            Remove-UnprovisionedConfigurationFixture
            Assert-ProductAbsent
            if ($hadInstaller) {
                Assert-Expected ($MinimumUpgrade -or -not $receipt.upgrade_verified -or $loadedStartupFixture) (
                    'Expected the exact owned legacy startup entry immediately before candidate uninstall.')
                foreach ($name in $savedData.Keys) {
                    Assert-Expected ((Get-Sha256 (Join-Path $userRoot $name)) -ceq $savedData[$name]) "Uninstall changed synthetic data: $name"
                }
                $receipt.uninstall_verified = $true
                $receipt.managed_uninstall_verified = $managedFixtureVerified
                $receipt.loaded_startup_removed = $receipt.upgrade_verified -and $loadedStartupFixture
            }
            if ($savedData.Count) {
                $fixtureDirectories = if ($MinimumUpgrade) { 'state' } else { 'state', 'state/assets' }
                Remove-PinnedFixture $userRoot $savedData $fixtureDirectories
            }
        } catch { $failures.Add($_.Exception.Message) }
        try {
            $receipt.runtimes_after = Get-Runtimes
            Assert-RuntimesRetained $receipt.runtimes_before $receipt.runtimes_after
            Assert-RuntimesRetained $receipt.runtimes_installed $receipt.runtimes_after
        } catch { $failures.Add($_.Exception.Message) }
        try {
            $receipt.pawnio_after = Get-PawnIOState
            Assert-Expected (($receipt.pawnio_before | ConvertTo-Json -Depth 8 -Compress) -ceq
                ($receipt.pawnio_after | ConvertTo-Json -Depth 8 -Compress)) 'PawnIO service registration or state changed.'
        } catch { $failures.Add($_.Exception.Message) }
        try { Copy-PrerequisiteLogs $started $report } catch { $failures.Add($_.Exception.Message) }
    }
    if ($receipt.reboot_required) {
        $receipt.result = 'reboot_required_incomplete'
    } elseif ($failures.Count -eq 0 -and $receipt.install_verified -and $receipt.uninstall_verified) {
        $receipt.result = 'passed'
    }
    $receipt.errors = $failures.ToArray()
    if ($PreviousInstaller -and !$MinimumUpgrade) {
        $temperatureEvidence | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $report 'temperature-routes.json') -Encoding UTF8
        $configurationEvidence | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $report 'openrgb-configuration.json') -Encoding UTF8
    }
    $receipt | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath (Join-Path $report $receiptName) -Encoding UTF8
}

if ($receipt.result -cne 'passed') {
    throw "Offline Setup lifecycle result: $($receipt.result). See $receiptName and logs in $report."
}
