#Requires -Version 7.4

function Get-ClientSetupDigest([string]$Value) {
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData(
        [Text.Encoding]::UTF8.GetBytes($Value))).ToLowerInvariant()
}

function Get-ClientSetupSid {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    try {
        if (!$identity.IsAuthenticated -or $identity.IsSystem -or $identity.IsGuest -or
            $identity.IsAnonymous -or $null -eq $identity.User) {
            throw 'Expected an authenticated ordinary Windows account.'
        }
        $identity.User.Value
    } finally { $identity.Dispose() }
}

function Get-ClientSetupProcessOwner($Process) {
    $owner = Invoke-CimMethod -InputObject $Process -MethodName GetOwnerSid -ErrorAction Stop
    if ($owner.ReturnValue -ne 0 -or $owner.Sid -cnotmatch '\AS-1-(?:[0-9]+-)*[0-9]+\z') {
        throw 'Cannot determine the Windows process owner.'
    }
    $owner.Sid
}

function Get-ClientSetupProcessImage([uint32]$ProcessId) {
    if (!$IsWindows) { throw 'Process image observation requires Windows.' }
    if (!('PrismestraClientSetupProcess' -as [type])) {
        Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

public static class PrismestraClientSetupProcess {
    private const uint QueryLimitedInformation = 0x1000;

    [DllImport("kernel32.dll", ExactSpelling = true)]
    private static extern SafeProcessHandle OpenProcess(uint access, [MarshalAs(UnmanagedType.Bool)] bool inherit, uint pid);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool QueryFullProcessImageNameW(SafeProcessHandle process, uint flags, StringBuilder image, ref uint size);

    public static string ImagePath(uint pid) {
        using (SafeProcessHandle process = OpenProcess(QueryLimitedInformation, false, pid)) {
            if (process.IsInvalid) return null;
            StringBuilder image = new StringBuilder(32768);
            uint size = (uint)image.Capacity;
            return QueryFullProcessImageNameW(process, 0, image, ref size) ? image.ToString() : null;
        }
    }
}
'@ -ErrorAction Stop
    }
    [PrismestraClientSetupProcess]::ImagePath($ProcessId)
}

function Test-ClientSetupProcessUnchanged($Process, [string]$Image) {
    $current = Get-CimInstance Win32_Process -Filter "ProcessId=$($Process.ProcessId)" `
        -Property ProcessId, SessionId, CreationDate -ErrorAction Stop
    $null -ne $current -and $current.ProcessId -eq $Process.ProcessId -and
        $current.SessionId -eq $Process.SessionId -and $current.CreationDate -eq $Process.CreationDate -and
        (Get-ClientSetupProcessImage $current.ProcessId) -ieq $Image
}

function Get-ClientSetupHost {
    if (!$IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
        [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64' -or
        $env:GITHUB_ACTIONS -eq 'true' -or ![Environment]::UserInteractive) {
        throw 'Use a native x64 PowerShell session on an interactive Windows client.'
    }
    $process = [Diagnostics.Process]::GetCurrentProcess()
    try { $session = $process.SessionId } finally { $process.Dispose() }
    if ($session -le 0) { throw 'Expected a signed-in Windows desktop session.' }
    $sid = Get-ClientSetupSid
    # whoami reports the Administrators SID even on a filtered administrator token.
    $groups = & (Join-Path ([Environment]::SystemDirectory) 'whoami.exe') /groups /fo csv /nh
    if ($LASTEXITCODE -ne 0 -or !$groups) { throw 'Cannot verify the Windows account groups.' }
    $groupRecords = @($groups | ConvertFrom-Csv -Header Name, Kind, Sid, Attributes)
    if (!$groupRecords.Count -or @($groupRecords | Where-Object Sid -CNotMatch '\AS-1-(?:[0-9]+-)*[0-9]+\z').Count) {
        throw 'Cannot verify the Windows account groups.'
    }
    if ('S-1-5-32-544' -in $groupRecords.Sid -or 'S-1-16-8192' -notin $groupRecords.Sid -or
        'S-1-5-4' -notin $groupRecords.Sid) {
        throw 'Run the observation from the original standard account with no elevation.'
    }
    $shellPath = Join-Path ([Environment]::GetFolderPath('Windows')) 'explorer.exe'
    $explorers = @(Get-CimInstance Win32_Process -Filter "Name='explorer.exe' AND SessionId=$session" `
        -Property ProcessId, SessionId, CreationDate -ErrorAction Stop)
    $sameAccount = $false
    foreach ($explorer in $explorers) {
        if ($explorer.SessionId -eq $session -and $explorer.CreationDate -is [datetime] -and
            (Get-ClientSetupProcessImage $explorer.ProcessId) -ieq $shellPath -and
            (Get-ClientSetupProcessOwner $explorer) -ceq $sid -and
            (Test-ClientSetupProcessUnchanged $explorer $shellPath)) {
            $sameAccount = $true
            break
        }
    }
    if (!$sameAccount) { throw 'Cannot verify Explorer in the original account and session.' }

    $os = Get-CimInstance Win32_OperatingSystem -ErrorAction Stop
    if ($os.ProductType -ne 1 -or $os.Version -cnotmatch '\A10\.0\.(?<build>[0-9]{5})\z' -or
        $os.BuildNumber -cne $Matches.build -or $os.LastBootUpTime -isnot [datetime]) {
        throw 'Cannot verify the client Windows build and boot time.'
    }
    $build = [int]$os.BuildNumber
    $family = if ($build -ge 22000) { 'windows-11' }
        elseif ($build -ge 18362 -and $build -le 19045) { 'windows-10' }
        else { throw 'The Windows build is outside the supported client range.' }
    $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', 'Registry64')
    try {
        $key = $base.OpenSubKey('SOFTWARE\Microsoft\Cryptography')
        if ($null -eq $key) { throw 'Cannot verify the Windows machine identity.' }
        try {
            $machine = [guid]::Empty
            $value = $key.GetValue('MachineGuid')
            if ($value -isnot [string] -or ![guid]::TryParse($value, [ref]$machine) -or $machine -eq [guid]::Empty) {
                throw 'Cannot verify the Windows machine identity.'
            }
        } finally { $key.Dispose() }
    } finally { $base.Dispose() }
    $boot = $os.LastBootUpTime.ToUniversalTime()
    if ($boot -ge [datetime]::UtcNow) { throw 'The Windows boot time is invalid.' }
    [ordered]@{
        boot_at = $boot.ToString('o')
        os_build = $os.Version
        family = $family
        machine_sha256 = Get-ClientSetupDigest $machine.ToString('D')
        account_sha256 = Get-ClientSetupDigest $sid
        session_id = $session
    }
}

function Get-ClientSetupEntry([string]$Path, [type]$Type) {
    try { $attributes = [IO.File]::GetAttributes($Path) }
    catch [IO.FileNotFoundException], [IO.DirectoryNotFoundException] { return $null }
    if ($attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'A Prismestra evidence path is a reparse point.'
    }
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction Stop
    if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $item.LinkType -eq 'HardLink' -or
        ($null -ne $Type -and !$Type.IsInstanceOfType($item))) {
        throw 'A Prismestra evidence path has an unexpected type or link.'
    }
    $item
}

function Get-ClientSetupFolder([Environment+SpecialFolder]$Folder) {
    $path = [Environment]::GetFolderPath($Folder)
    if (!$path -or $null -eq (Get-ClientSetupEntry $path ([IO.DirectoryInfo]))) {
        throw 'Cannot inspect a Windows known folder for Setup evidence.'
    }
    $path
}

function Get-ClientSetupKey([Microsoft.Win32.RegistryHive]$Hive, [string]$Path) {
    $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($Hive, 'Registry64')
    try { $base.OpenSubKey($Path) } finally { $base.Dispose() }
}

function Get-ClientSetupRegistration {
    Get-ClientSetupKey 'LocalMachine' 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{9bb22971-3e88-434d-b212-ab8cf717799a}_is1'
}

function Test-ClientSetupTask([string]$Name) {
    $scheduler = New-Object -ComObject 'Schedule.Service' -ErrorAction Stop
    $folder = $null
    $task = $null
    try {
        $scheduler.Connect()
        $folder = $scheduler.GetFolder('\')
        try { $task = $folder.GetTask($Name) }
        catch {
            if ($_.Exception.GetBaseException().HResult -ne -2147024894) { throw }
            return $false
        }
        if ($null -eq $task) { throw "Cannot determine whether the task $Name exists." }
        $true
    } finally {
        foreach ($object in @($task, $folder, $scheduler)) {
            if ($null -ne $object -and [Runtime.InteropServices.Marshal]::IsComObject($object)) {
                $null = [Runtime.InteropServices.Marshal]::ReleaseComObject($object)
            }
        }
    }
}

function Get-ClientSetupProductFacts {
    $sid = Get-ClientSetupSid
    $install = Join-Path (Get-ClientSetupFolder ProgramFiles) 'Prismestra'
    $programs = Get-ClientSetupFolder CommonPrograms
    $userData = Join-Path (Get-ClientSetupFolder LocalApplicationData) 'Prismestra'
    $productData = Join-Path (Get-ClientSetupFolder CommonApplicationData) 'Prismestra'
    $hasPolicyDirectory = $false
    $pending = $false
    if ($null -ne (Get-ClientSetupEntry $productData ([IO.DirectoryInfo]))) {
        $policies = Join-Path $productData 'Policies'
        if ($null -ne (Get-ClientSetupEntry $policies ([IO.DirectoryInfo]))) {
            $hasPolicyDirectory = $null -ne (Get-ClientSetupEntry (Join-Path $policies $sid) ([IO.DirectoryInfo]))
        }
        $pending = $null -ne (Get-ClientSetupEntry (Join-Path $productData 'update-pending.json'))
    }
    $key = Get-ClientSetupKey 'LocalMachine' 'SOFTWARE\Prismestra\Installer\9bb22971-3e88-434d-b212-ab8cf717799a'
    $hasPolicyRegistration = $null -ne $key
    if ($hasPolicyRegistration) { $key.Dispose() }
    $key = Get-ClientSetupRegistration
    $registered = $null -ne $key
    if ($registered) { $key.Dispose() }
    $key = Get-ClientSetupKey 'CurrentUser' 'Software\Microsoft\Windows\CurrentVersion\Run'
    $startup = $false
    if ($null -ne $key) {
        try { $startup = 'Prismestra' -in $key.GetValueNames() } finally { $key.Dispose() }
    }
    [ordered]@{
        install = $null -ne (Get-ClientSetupEntry $install ([IO.DirectoryInfo]))
        registration = $registered
        shortcut = $null -ne (Get-ClientSetupEntry (Join-Path $programs 'Prismestra.lnk') ([IO.FileInfo]))
        startup = $startup
        policy = $hasPolicyRegistration -or $hasPolicyDirectory
        update_pending = $pending
        user_data = $null -ne (Get-ClientSetupEntry $userData ([IO.DirectoryInfo]))
        task = Test-ClientSetupTask "Prismestra-Backend-$sid"
        startup_task = Test-ClientSetupTask "Prismestra-Startup-$sid"
    }
}

function Get-ClientSetupFileDigest([string]$Path) {
    $file = Get-ClientSetupEntry $Path ([IO.FileInfo])
    if ($null -eq $file -or $file.Length -le 0) { throw 'An expected installed Setup file is missing or empty.' }
    (Get-FileHash -Algorithm SHA256 -LiteralPath $file.FullName -ErrorAction Stop).Hash.ToLowerInvariant()
}

function Get-ClientSetupInstalledPayload {
    $install = Join-Path (Get-ClientSetupFolder ProgramFiles) 'Prismestra'
    foreach ($relative in '', 'components', 'components\openrgb', 'components\openrgb\runtime') {
        $directory = if ($relative) { Join-Path $install $relative } else { $install }
        if ($null -eq (Get-ClientSetupEntry $directory ([IO.DirectoryInfo]))) {
            throw 'The production Prismestra payload is incomplete.'
        }
    }
    $shortcut = Join-Path (Get-ClientSetupFolder CommonPrograms) 'Prismestra.lnk'
    if ($null -eq (Get-ClientSetupEntry $shortcut ([IO.FileInfo]))) {
        throw 'The production Prismestra Start menu shortcut is missing.'
    }
    $shell = New-Object -ComObject 'WScript.Shell' -ErrorAction Stop
    $link = $null
    try {
        $link = $shell.CreateShortcut($shortcut)
        if ($link.TargetPath -ine (Join-Path $install 'Prismestra.exe') -or
            $link.WorkingDirectory -ine $install -or $link.Arguments -cne '--installed') {
            throw 'The Start menu shortcut does not target the normal installed app.'
        }
    } finally {
        foreach ($object in @($link, $shell)) {
            if ($null -ne $object -and [Runtime.InteropServices.Marshal]::IsComObject($object)) {
                $null = [Runtime.InteropServices.Marshal]::ReleaseComObject($object)
            }
        }
    }

    $key = Get-ClientSetupRegistration
    if ($null -eq $key) { throw 'The production Prismestra uninstall registration is missing.' }
    try {
        $location = $key.GetValue('InstallLocation')
        $uninstall = $key.GetValue('QuietUninstallString')
        $version = $key.GetValue('DisplayVersion')
        if ($key.GetValue('DisplayName') -cne 'Prismestra' -or $location -isnot [string] -or
            $location.TrimEnd('\') -ine $install -or $uninstall -isnot [string] -or
            $uninstall -notmatch '\A"(?<path>[^"]+\\unins[0-9]{3}\.exe)"(?:\s|\z)' -or
            [IO.Path]::GetDirectoryName($Matches.path) -ine $install -or
            $null -eq (Get-ClientSetupEntry $Matches.path ([IO.FileInfo]))) {
            throw 'The production Prismestra uninstall registration cannot be verified.'
        }
    } finally { $key.Dispose() }

    $file = Get-ClientSetupEntry (Join-Path $install 'install-manifest.json') ([IO.FileInfo])
    if ($null -eq $file) { throw 'The production install manifest is missing.' }
    $stream = [IO.File]::Open($file.FullName, 'Open', 'Read', 'Read')
    try {
        if ($stream.Length -le 0 -or $stream.Length -gt 1MB) { throw 'The install manifest size is invalid.' }
        $raw = [byte[]]::new([int]$stream.Length)
        $stream.ReadExactly($raw, 0, $raw.Length)
    } finally { $stream.Dispose() }
    $backend = 'components/openrgb/runtime/OpenRGB.exe'
    $manifest = [Text.UTF8Encoding]::new($false, $true).GetString($raw) |
        ConvertFrom-Json -AsHashtable -NoEnumerate -ErrorAction Stop
    $appHash = Get-ClientSetupFileDigest (Join-Path $install 'Prismestra.exe')
    $backendHash = Get-ClientSetupFileDigest (Join-Path $install $backend)
    if ($manifest.version -ne 1 -or $manifest.product -cne 'Prismestra' -or $null -ne $manifest.data_namespace -or
        $manifest.installer_version -cne $version -or $manifest.backend.relative_executable -cne $backend -or
        $manifest.app_sha256 -cne $appHash -or $manifest.backend.sha256 -cne $backendHash) {
        throw 'The observed Prismestra payload does not match the production install manifest.'
    }
    [ordered]@{
        manifest_sha256 = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($raw)).ToLowerInvariant()
        app_sha256 = $appHash
        backend_sha256 = $backendHash
    }
}

function Get-ClientSetupAppStart($HostFacts, [datetimeoffset]$Since) {
    $sid = Get-ClientSetupSid
    $process = [Diagnostics.Process]::GetCurrentProcess()
    try { $session = $process.SessionId } finally { $process.Dispose() }
    if ($session -le 0 -or $session -ne $HostFacts.session_id -or
        (Get-ClientSetupDigest $sid) -cne $HostFacts.account_sha256) {
        throw 'The original account and session do not match the app start observation.'
    }
    $install = Join-Path (Get-ClientSetupFolder ProgramFiles) 'Prismestra'
    if ($null -eq (Get-ClientSetupEntry $install ([IO.DirectoryInfo]))) {
        throw 'The production Prismestra install directory is missing.'
    }
    $image = Join-Path $install 'Prismestra.exe'
    $filter = "Name='Prismestra.exe' AND SessionId=$session"
    $running = @(Get-CimInstance Win32_Process -Filter $filter `
        -Property ProcessId, SessionId, CreationDate, CommandLine -ErrorAction Stop)
    foreach ($app in $running) {
        if ($app.SessionId -ne $session -or $app.CreationDate -isnot [datetime] -or
            $app.CommandLine -cnotmatch '(?:^|\s)--installed(?:\s|\z)' -or
            (Get-ClientSetupProcessImage $app.ProcessId) -ine $image -or
            (Get-ClientSetupProcessOwner $app) -cne $sid) { continue }
        $started = $app.CreationDate.ToUniversalTime()
        if ([datetimeoffset]$started -lt $Since -or $started -gt [datetime]::UtcNow) { continue }
        $hash = Get-ClientSetupFileDigest $image
        if (Test-ClientSetupProcessUnchanged $app $image) {
            return [ordered]@{ app_sha256 = $hash; started_at = $started.ToString('o') }
        }
    }
    throw 'No observed production Prismestra app start matches the original account, session and time.'
}

function Get-ClientRecoveryTaskAuthority([string]$Sid, [string]$Install, [Parameter(Mandatory)][string]$StartupNonce) {
    if ($Sid -cnotmatch '\AS-1-(?:[0-9]+-)*[0-9]+\z' -or ![IO.Path]::IsPathFullyQualified($Install)) {
        throw 'An account SID and an absolute Prismestra installation directory are required.'
    }
    if ($StartupNonce -cnotmatch '\A[0-9a-f]{64}\z') { throw 'Invalid managed startup intent nonce.' }
    $resolveSid = {
        param([string]$Account)
        if ($Account -match '^S-') { return [Security.Principal.SecurityIdentifier]::new($Account).Value }
        [Security.Principal.NTAccount]::new($Account).Translate([Security.Principal.SecurityIdentifier]).Value
    }
    $image = Join-Path $Install 'Prismestra.exe'
    $result = [ordered]@{}
    $scheduler = New-Object -ComObject 'Schedule.Service' -ErrorAction Stop
    $folder = $null
    try {
        $null = $scheduler.Connect()
        $folder = $scheduler.GetFolder('\')
        $rootAcl = [Security.AccessControl.RawSecurityDescriptor]::new($folder.GetSecurityDescriptor(7))
        Assert-ClientRecoveryAcl $rootAcl 'Task Scheduler root' -SystemPath -AllowedWrites 0x116
        foreach ($kind in 'Backend', 'Startup') {
            $startup = $kind -ceq 'Startup'
            $name = "Prismestra-$kind-$Sid"
            $runLevel = if ($startup) { 0 } else { 1 }
            $arguments = if ($startup) { '--installed --autostart' } else { '--installed-backend-helper' }
            $task = $definition = $principal = $triggers = $trigger = $repetition = $actions = $action = $null
            $settings = $registration = $description = $null
            try {
                $task = $folder.GetTask($name)
                if ($task.Name -cne $name -or $task.Path -cne "\$name" -or $task.Enabled -ne $true) {
                    throw "Unexpected path or enabled state for $name."
                }
                $definition = $task.Definition
                $principal = $definition.Principal
                $principalSid = & $resolveSid $principal.UserId
                if ($principalSid -cne $Sid -or $principal.LogonType -ne 3 -or $principal.RunLevel -ne $runLevel) {
                    throw "Unexpected principal for $name."
                }

                $settings = $definition.Settings
                if ($settings.AllowDemandStart -ne !$startup) { throw "Unexpected demand-start setting for $name." }
                $settingsFacts = [ordered]@{ allow_demand_start = [bool]$settings.AllowDemandStart }
                if ($startup) {
                    $registration = $definition.RegistrationInfo
                    $description = $registration.Description
                    if ($description -cne "Prismestra installed sign-in startup: $StartupNonce") {
                        throw "Unexpected protected startup intent binding for $name."
                    }
                    if ($settings.DisallowStartIfOnBatteries -ne $false -or $settings.StopIfGoingOnBatteries -ne $false -or
                        $settings.RunOnlyIfIdle -ne $false -or $settings.RunOnlyIfNetworkAvailable -ne $false -or
                        $settings.StartWhenAvailable -ne $false -or $settings.WakeToRun -ne $false -or
                        $settings.ExecutionTimeLimit -cne 'PT0S' -or $settings.MultipleInstances -ne 2 -or
                        $settings.RestartCount -ne 0) {
                        throw "Unexpected managed startup settings for $name."
                    }
                    $settingsFacts.disallow_start_if_on_batteries = [bool]$settings.DisallowStartIfOnBatteries
                    $settingsFacts.stop_if_going_on_batteries = [bool]$settings.StopIfGoingOnBatteries
                    $settingsFacts.run_only_if_idle = [bool]$settings.RunOnlyIfIdle
                    $settingsFacts.run_only_if_network_available = [bool]$settings.RunOnlyIfNetworkAvailable
                    $settingsFacts.start_when_available = [bool]$settings.StartWhenAvailable
                    $settingsFacts.wake_to_run = [bool]$settings.WakeToRun
                    $settingsFacts.execution_time_limit = $settings.ExecutionTimeLimit
                    $settingsFacts.multiple_instances = [int]$settings.MultipleInstances
                    $settingsFacts.restart_count = [int]$settings.RestartCount
                }

                $triggers = $definition.Triggers
                if ($null -eq $triggers -or $triggers.Count -ne [int]$startup) {
                    throw "Unexpected trigger count for $name."
                }
                $triggerFacts = @()
                if ($startup) {
                    $trigger = $triggers.Item(1)
                    if ($trigger.Type -ne 9 -or $trigger.Enabled -ne $true) { throw "Unexpected trigger for $name." }
                    $triggerSid = & $resolveSid $trigger.UserId
                    $repetition = $trigger.Repetition
                    $delay = [string]$trigger.Delay
                    if ($triggerSid -cne $Sid -or $trigger.StartBoundary -or $trigger.EndBoundary -or
                        ($delay -cne '' -and $delay -cne 'PT0S') -or $null -eq $repetition -or $repetition.Interval) {
                        throw "Unexpected trigger for $name."
                    }
                    $triggerFacts = @([ordered]@{
                        type = [int]$trigger.Type; sid = $triggerSid; enabled = [bool]$trigger.Enabled
                        start_boundary = [string]$trigger.StartBoundary; end_boundary = [string]$trigger.EndBoundary
                        delay = 'PT0S'; repetition_interval = [string]$repetition.Interval
                    })
                }

                $actions = $definition.Actions
                if ($actions.Count -ne 1) { throw "Unexpected action count for $name." }
                $action = $actions.Item(1)
                if ($action.Type -ne 0 -or $action.Path -ine $image -or $action.Arguments -cne $arguments -or
                    $action.WorkingDirectory -ine $Install) {
                    throw "Unexpected action for $name."
                }

                # Both installers grant administrators and SYSTEM full access and the target user read/execute.
                $sddl = $task.GetSecurityDescriptor(7)
                $descriptor = [Security.AccessControl.RawSecurityDescriptor]::new($sddl)
                $acl = $descriptor.DiscretionaryAcl
                $protected = [bool]($descriptor.ControlFlags -band [Security.AccessControl.ControlFlags]::DiscretionaryAclProtected)
                $expectedGrants = @{ 'S-1-5-18' = 0x1f01ff; 'S-1-5-32-544' = 0x1f01ff; $Sid = 0x1200a9 }
                if ($descriptor.Owner.Value -cne 'S-1-5-32-544' -or $descriptor.Group.Value -cne 'S-1-5-32-544' -or
                    !$protected -or $null -eq $acl -or $acl.Count -ne $expectedGrants.Count) {
                    throw "Unexpected security descriptor for $name."
                }
                $dacl = @(foreach ($ace in $acl) {
                    if ($ace.AceType -ne 'AccessAllowed' -or $ace.AceFlags -ne 'None') {
                        throw "Unexpected permission entry for $name."
                    }
                    # Apply the same file-rights generic mapping as the native startup policy tool.
                    $access = $ace.AccessMask -band 0x0fffffff
                    if ($ace.AccessMask -band 0x80000000) { $access = $access -bor 0x120089 }
                    if ($ace.AccessMask -band 0x40000000) { $access = $access -bor 0x120116 }
                    if ($ace.AccessMask -band 0x20000000) { $access = $access -bor 0x1200a0 }
                    if ($ace.AccessMask -band 0x10000000) { $access = $access -bor 0x1f01ff }
                    $trustee = $ace.SecurityIdentifier.Value
                    if ($expectedGrants[$trustee] -ne $access) { throw "Unexpected permission grant for $name." }
                    $expectedGrants.Remove($trustee)
                    [ordered]@{ sid = $trustee; access_mask = $access }
                })
                $result[$kind.ToLowerInvariant()] = [ordered]@{
                    name = $task.Name; task_path = $task.Path; enabled = [bool]$task.Enabled
                    description = $description; settings = $settingsFacts
                    principal = [ordered]@{
                        sid = $principalSid; logon_type = [int]$principal.LogonType; run_level = [int]$principal.RunLevel
                    }
                    triggers = $triggerFacts
                    action = [ordered]@{
                        type = [int]$action.Type; path = $image; arguments = $arguments
                        working_directory = $Install
                    }
                    security = [ordered]@{
                        owner_sid = $descriptor.Owner.Value; group_sid = $descriptor.Group.Value
                        dacl_protected = $protected; dacl = @($dacl | Sort-Object -Property { $_.sid })
                    }
                }
            } finally {
                foreach ($object in @($action, $actions, $repetition, $trigger, $triggers, $registration, $settings,
                        $principal, $definition, $task)) {
                    if ($null -ne $object -and [Runtime.InteropServices.Marshal]::IsComObject($object)) {
                        $null = [Runtime.InteropServices.Marshal]::ReleaseComObject($object)
                    }
                }
            }
        }
    } finally {
        foreach ($object in @($folder, $scheduler)) {
            if ($null -ne $object -and [Runtime.InteropServices.Marshal]::IsComObject($object)) {
                $null = [Runtime.InteropServices.Marshal]::ReleaseComObject($object)
            }
        }
    }
    $result
}

function Read-ClientRecoveryJson([string]$Path, [int]$Limit, [string]$ExpectedSha256) {
    $file = Get-ClientSetupEntry $Path ([IO.FileInfo])
    if ($null -eq $file) { throw "Missing recovery evidence file $Path." }
    $stream = [IO.File]::Open($file.FullName, 'Open', 'Read', 'Read')
    try {
        if ($stream.Length -lt 1 -or $stream.Length -gt $Limit) { throw "Invalid evidence file size at $Path." }
        $bytes = [byte[]]::new([int]$stream.Length)
        $stream.ReadExactly($bytes, 0, $bytes.Length)
    } finally { $stream.Dispose() }
    if ($ExpectedSha256 -and
        [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant() -cne $ExpectedSha256) {
        throw "Recovery evidence differs from its pin at $Path."
    }
    $value = [Text.UTF8Encoding]::new($false, $true).GetString($bytes) | ConvertFrom-Json -AsHashtable -NoEnumerate
    if ($value -isnot [Collections.IDictionary]) { throw "Expected a recovery evidence object at $Path." }
    $value
}

function Assert-ClientRecoveryAcl($Descriptor, [string]$Subject, [switch]$SystemPath, [int]$AllowedWrites = 0) {
    $trusted = @('S-1-5-18', 'S-1-5-32-544')
    if ($SystemPath) { $trusted += 'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464' }
    if ($descriptor.Owner.Value -cnotin $trusted -or $null -eq $descriptor.DiscretionaryAcl) {
        throw "Untrusted owner or missing ACL at $Subject."
    }
    $dangerous = 0x500D0156 -band (-bnot $AllowedWrites)
    foreach ($ace in $descriptor.DiscretionaryAcl) {
        if ($SystemPath -and ($ace.AceFlags -band [Security.AccessControl.AceFlags]::InheritOnly)) { continue }
        if ($ace.AceType -eq 'AccessDenied') { continue }
        if ($ace.AceType -ne 'AccessAllowed' -or
            (($ace.AccessMask -band $dangerous) -and $ace.SecurityIdentifier.Value -cnotin $trusted)) {
            throw "The recovery path has an untrusted write grant or unsupported ACL at $Subject."
        }
    }
}

function Assert-ClientRecoveryProtectedPath([string]$Path, [switch]$SystemPath, [int]$AllowedWrites = 0) {
    $item = Get-ClientSetupEntry $Path
    if ($null -eq $item) { throw "Missing protected recovery path $Path." }
    $acl = Get-Acl -LiteralPath $item.FullName
    $descriptor = [Security.AccessControl.RawSecurityDescriptor]::new($acl.GetSecurityDescriptorBinaryForm(), 0)
    Assert-ClientRecoveryAcl $descriptor $Path -SystemPath:$SystemPath -AllowedWrites $AllowedWrites
}

function Assert-ClientRecoverySystemAncestors([string]$Path, [int]$RootWrites = 0) {
    Assert-ClientRecoveryProtectedPath $Path -SystemPath -AllowedWrites $RootWrites
    for ($current = [IO.Directory]::GetParent($Path); $null -ne $current; $current = $current.Parent) {
        if ($null -eq $current.Parent) {
            Assert-ClientRecoveryProtectedPath $current.FullName -SystemPath -AllowedWrites 4
        } else { Assert-ClientRecoveryProtectedPath $current.FullName -SystemPath }
    }
}

function Get-ClientRecoveryComponentPin([string]$Path, [string]$ExpectedSha256) {
    $inputFile = [IO.File]::Open($Path, 'Open', 'Read', 'Read')
    try {
        $actual = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($inputFile)).ToLowerInvariant()
        if ($actual -cne $ExpectedSha256) { throw 'The recovery Sources archive changed after verification.' }
        $inputFile.Position = 0
        $source = [IO.Compression.ZipArchive]::new($inputFile, 'Read', $true)
        try {
            $entries = @($source.Entries | Where-Object FullName -CMatch '\Aopenrgb/[A-Za-z0-9_.+-]+\.zip\z')
            if ($entries.Count -ne 1 -or $entries[0].Length -gt 512MB) { throw 'Expected a bounded OpenRGB source component ZIP.' }
            $stream = $entries[0].Open()
            try {
                $component = [IO.Compression.ZipArchive]::new($stream, 'Read', $true)
                try {
                    $manifest = $component.GetEntry('component-manifest.json')
                    if ($null -eq $manifest -or $manifest.Length -lt 1 -or $manifest.Length -gt 2MB) {
                        throw 'Expected the component manifest from the verified Sources archive.'
                    }
                    $file = $manifest.Open()
                    try { [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($file)).ToLowerInvariant() }
                    finally { $file.Dispose() }
                } finally { $component.Dispose() }
            } finally { $stream.Dispose() }
        } finally { $source.Dispose() }
    } finally { $inputFile.Dispose() }
}

function Assert-ClientRecoveryRuntime([string]$Install, $Policy, [string]$BackendSha256, [string]$ComponentPin) {
    $component = Join-Path $Install 'components\openrgb'
    $manifestPath = Join-Path $component 'component-manifest.json'
    Assert-ClientRecoveryProtectedPath $manifestPath
    $manifest = Read-ClientRecoveryJson $manifestPath 2MB $ComponentPin
    if ($manifest.version -ne 1 -or $manifest.scope -cne 'packaging_only' -or $manifest.engine_sha256 -cne $BackendSha256 -or
        $manifest.files -isnot [array] -or $Policy.runtime_sha256 -isnot [Collections.IDictionary]) {
        throw 'The OpenRGB manifest or protected policy runtime pins are invalid.'
    }
    $pins = @{}
    foreach ($file in $manifest.files) {
        if ($file.path -isnot [string]) { throw 'An OpenRGB manifest path is invalid.' }
        if (!$file.path.StartsWith('runtime/', [StringComparison]::Ordinal)) { continue }
        $name = $file.path.Substring(8)
        if ($name -cnotmatch '\A[A-Za-z0-9_.+-]+(?<!\.)\z' -or $pins.ContainsKey($name) -or $pins.Count -ge 1024 -or
            $file.sha256 -cnotmatch '\A[0-9a-f]{64}\z' -or $name -cnotin @($Policy.runtime_sha256.Keys) -or
            $Policy.runtime_sha256[$name] -cne $file.sha256) {
            throw "An OpenRGB runtime pin differs from protected policy ($name)."
        }
        $pins.Add($name, $file.sha256)
    }
    if ($pins.Count -ne $Policy.runtime_sha256.Count -or 'OpenRGB.exe' -cnotin @($Policy.runtime_sha256.Keys) -or
        $pins['OpenRGB.exe'] -cne $BackendSha256) {
        throw 'The installed OpenRGB runtime and protected policy do not have the same pins.'
    }
    $files = @(Get-ChildItem -LiteralPath (Join-Path $component 'runtime') -Force)
    if ($files.Count -ne $pins.Count) { throw 'The installed OpenRGB runtime file set differs from the manifest.' }
    foreach ($file in $files) {
        Assert-ClientRecoveryProtectedPath $file.FullName
        if ($file.Name -cnotin @($Policy.runtime_sha256.Keys) -or
            (Get-ClientSetupFileDigest $file.FullName) -cne $pins[$file.Name]) {
            throw "An installed OpenRGB runtime file differs from its pin ($($file.Name))."
        }
    }
}

function Get-ClientRecoverySnapshot($Verified, [string]$CandidateDirectory, [string]$Commit,
    [string]$Sid, [guid]$TrialSalt, [string]$Phase) {
    $payload = Get-ClientSetupInstalledPayload
    if ($payload.manifest_sha256 -cne $verified.ManifestSha256 -or $payload.app_sha256 -cne $verified.AppSha256 -or
        $payload.backend_sha256 -cne $verified.BackendSha256) {
        throw 'The observed installation differs from the verified Light Setup payload.'
    }
    $programFiles = Get-ClientSetupFolder ProgramFiles
    Assert-ClientRecoverySystemAncestors $programFiles
    $install = Join-Path $programFiles 'Prismestra'
    foreach ($relative in '', 'components', 'components\openrgb', 'components\openrgb\runtime', 'install-manifest.json', 'Prismestra.exe') {
        $path = if ($relative) { Join-Path $install $relative } else { $install }
        Assert-ClientRecoveryProtectedPath $path
    }
    $buildReceipt = Read-ClientRecoveryJson (Join-Path $CandidateDirectory 'build-receipt.json') 64KB $verified.BuildReceiptSha256
    $stem = [IO.Path]::GetFileNameWithoutExtension($verified.Setup)
    foreach ($helper in 'Prismestra-Setup-Policy.exe', 'Prismestra-Legacy-Startup.exe') {
        $path = Join-Path $install $helper
        Assert-ClientRecoveryProtectedPath $path
        if ((Get-ClientSetupFileDigest $path) -cne $buildReceipt.executables_sha256["$stem/$helper"]) {
            throw "The installed Setup helper differs from the build receipt ($helper)."
        }
    }

    $key = Get-ClientSetupKey 'LocalMachine' 'SOFTWARE\Prismestra\Installer\9bb22971-3e88-434d-b212-ab8cf717799a'
    if ($null -eq $key) { throw 'The managed Prismestra policy registration is missing.' }
    try {
        if ($key.GetValueKind('PolicySid') -ne 'String' -or $key.GetValue('PolicySid') -cne $sid) {
            throw 'The current account does not own the managed Prismestra policy.'
        }
    } finally { $key.Dispose() }

    $programData = Get-ClientSetupFolder CommonApplicationData
    Assert-ClientRecoverySystemAncestors $programData 0x116
    Assert-ClientRecoveryProtectedPath (Join-Path $programData Microsoft) -SystemPath
    $shared = Join-Path $programData 'Prismestra'
    $policies = Join-Path $shared 'Policies'
    $policyDirectory = Join-Path $policies $sid
    $startupDirectory = Join-Path $shared 'Startup'
    $ownershipPath = Join-Path $policyDirectory 'installation.json'
    $policyPath = Join-Path $policyDirectory 'policy.json'
    $intentPath = Join-Path $startupDirectory "$sid.json"
    foreach ($path in $shared, $policies, $policyDirectory, $startupDirectory, $ownershipPath, $policyPath, $intentPath) {
        Assert-ClientRecoveryProtectedPath $path
    }
    if ($null -ne (Get-ClientSetupEntry (Join-Path $shared 'update-pending.json'))) {
        throw 'The managed installation has an unfinished Setup operation.'
    }
    $ownership = Read-ClientRecoveryJson $ownershipPath 4KB
    $policy = Read-ClientRecoveryJson $policyPath 128KB
    $image = $ownership.executable -ireplace '\A\\\\\?\\', ''
    if ($ownership.version -ne 1 -or $policy.version -ne 1 -or $ownership.sid -cne $sid -or $policy.sid -cne $sid -or
        $image -ine (Join-Path $install 'Prismestra.exe') -or $policy.endpoint -cne '127.0.0.1:17422' -or
        $ownership.app_sha256 -cne $payload.app_sha256 -or $policy.app_sha256 -cne $payload.app_sha256 -or
        ($ownership.Contains('first_provision_pending') -and
            ($ownership.first_provision_pending -isnot [bool] -or $ownership.first_provision_pending))) {
        throw 'The managed policy and completed installation ownership do not match the installed payload.'
    }
    $source = Join-Path $CandidateDirectory "Prismestra-Sources-$($Verified.InstallerVersion).zip"
    $componentPin = Get-ClientRecoveryComponentPin $source $Verified.SourcesSha256
    Assert-ClientRecoveryRuntime $install $policy $payload.backend_sha256 $componentPin
    $intent = Read-ClientRecoveryJson $intentPath 4KB
    if ($intent.Count -ne 4 -or $intent.version -ne 1 -or $intent.sid -cne $sid -or
        ($intent.executable -ireplace '\A\\\\\?\\', '') -ine $image -or
        $intent.nonce -isnot [string] -or $intent.nonce -cnotmatch '\A[0-9a-f]{64}\z') {
        throw 'The installed sign-in task has no matching protected intent.'
    }

    $userRoot = Join-Path (Get-ClientSetupFolder LocalApplicationData) 'Prismestra'
    foreach ($directory in $userRoot, (Join-Path $userRoot state)) {
        if ($null -eq (Get-ClientSetupEntry $directory ([IO.DirectoryInfo]))) { throw 'The installed owner has no saved profile state.' }
    }
    $tasks = Get-ClientRecoveryTaskAuthority $sid $install -StartupNonce $intent.nonce
    $salt = $TrialSalt.ToString('D')
    $snapshot = [ordered]@{
        setup_sha256 = $verified.SetupSha256
        manifest_sha256 = $payload.manifest_sha256
        app_sha256 = $payload.app_sha256
        backend_sha256 = $payload.backend_sha256
        profile_sha256 = Get-ClientSetupFileDigest (Join-Path $userRoot 'profile.json')
        bindings_sha256 = Get-ClientSetupFileDigest (Join-Path $userRoot 'state\lighting-local.json')
        policy_owner_sha256 = Get-ClientSetupDigest "$salt`n$sid"
        policy_app_sha256 = $policy.app_sha256
        policy_backend_sha256 = $policy.runtime_sha256['OpenRGB.exe']
        task_authority_sha256 = Get-ClientSetupDigest "$salt`n$(ConvertTo-Json -InputObject $tasks -Depth 12 -Compress)"
        payload_verified = $true
        tasks_enabled = $true
    }
    if ($Phase -ieq 'After') {
        $snapshot.manifest_commit = $Commit
        $snapshot.manifest_installer_version = $verified.InstallerVersion
    }
    $snapshot
}
