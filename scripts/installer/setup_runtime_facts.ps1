function ConvertTo-SetupRuntimeVersion($Value) {
    if ($Value -isnot [string] -or $Value -cnotmatch '\A(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){3}\z') { return }
    $version = [version]$Value
    if ($version -gt [version]'0.0.0.0' -and
        $version.Major -le [uint16]::MaxValue -and $version.Minor -le [uint16]::MaxValue -and
        $version.Build -le [uint16]::MaxValue -and $version.Revision -le [uint16]::MaxValue) {
        $version
    }
}

function Get-SetupRuntimeItem([string]$Path) {
    try { Get-Item -LiteralPath $Path -Force -ErrorAction Stop }
    catch [System.Management.Automation.ItemNotFoundException] { return }
}

function Get-SetupRuntimeFiles([string]$Directory, [string[]]$Names) {
    $files = [ordered]@{}
    foreach ($name in $Names) {
        $item = Get-SetupRuntimeItem (Join-Path $Directory $name)
        $files[$name] = if ($null -eq $item) { 'missing' }
        elseif ($item -is [IO.FileInfo] -and $item.Length -gt 0 -and
            !($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { 'present' }
        else { 'inconsistent' }
    }
    $files
}

function Get-SetupVcRuntime {
    $facts = [ordered]@{
        key_present = $false; registration = 'absent'; installed = $null; version = $null
        files = Get-SetupRuntimeFiles ([Environment]::SystemDirectory) @('vcruntime140.dll', 'vcruntime140_1.dll', 'msvcp140.dll')
    }
    $hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', 'Registry64')
    try {
        $key = $hive.OpenSubKey('SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64')
        if (!$key) { return $facts }
        try {
            $facts.key_present = $true
            $facts.registration = 'malformed'
            $values = [ordered]@{}
            foreach ($name in 'Installed', 'Major', 'Minor', 'Bld', 'Rbld') {
                $value = $key.GetValue($name)
                if ($value -is [int] -and $key.GetValueKind($name) -eq 'DWord') { $values[$name] = $value }
            }
            $facts.installed = $values['Installed']
            $version = ConvertTo-SetupRuntimeVersion ("$($values['Major']).$($values['Minor']).$($values['Bld']).$($values['Rbld'])")
            if ($version) { $facts.version = $version.ToString() }
            if ($values.Count -eq 5 -and $values.Installed -in @(0, 1) -and $version) { $facts.registration = 'valid' }
        } finally { $key.Dispose() }
    } finally { $hive.Dispose() }
    $facts
}

function Get-SetupWebViewRuntime([Microsoft.Win32.RegistryHive]$Hive, [Microsoft.Win32.RegistryView]$View, [string]$Base) {
    $payloadRoot = Join-Path $Base 'Microsoft\EdgeWebView\Application'
    $rootItem = Get-SetupRuntimeItem $payloadRoot
    $facts = [ordered]@{
        key_present = $false; pv_present = $false; registration = 'absent'; version = $null
        payload_root_present = $null -ne $rootItem
        files = [ordered]@{ 'msedgewebview2.exe' = 'missing'; 'msedge.dll' = 'missing' }
    }
    $baseKey = [Microsoft.Win32.RegistryKey]::OpenBaseKey($Hive, $View)
    try {
        $key = $baseKey.OpenSubKey('Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}')
        if ($key) {
            try {
                $facts.key_present = $true
                $facts.registration = 'malformed'
                $facts.pv_present = 'pv' -in $key.GetValueNames()
                if ($facts.pv_present -and $key.GetValueKind('pv') -eq 'String') {
                    $version = ConvertTo-SetupRuntimeVersion ($key.GetValue('pv'))
                    if ($version) {
                        $facts.registration = 'valid'
                        $facts.version = $version.ToString()
                    }
                }
            } finally { $key.Dispose() }
        }
    } finally { $baseKey.Dispose() }

    if ($facts.payload_root_present) {
        $usableRoot = $rootItem -is [IO.DirectoryInfo] -and !($rootItem.Attributes -band [IO.FileAttributes]::ReparsePoint)
        if ($usableRoot -and $facts.version) {
            $directory = Join-Path $payloadRoot $facts.version
            $directoryItem = Get-SetupRuntimeItem $directory
            if ($null -eq $directoryItem) { return $facts }
            if ($directoryItem -is [IO.DirectoryInfo] -and !($directoryItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                $facts.files = Get-SetupRuntimeFiles $directory @('msedgewebview2.exe', 'msedge.dll')
                return $facts
            }
        }
        $facts.files = [ordered]@{ 'msedgewebview2.exe' = 'inconsistent'; 'msedge.dll' = 'inconsistent' }
    }
    $facts
}

function Get-SetupRuntimeFacts {
    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or ![Environment]::Is64BitProcess -or
        [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64') {
        throw 'Setup runtime observation requires a native x64 Windows PowerShell process.'
    }
    [ordered]@{
        vc_runtime = Get-SetupVcRuntime
        webview2 = [ordered]@{
            machine = Get-SetupWebViewRuntime 'LocalMachine' 'Registry32' ([Environment]::GetFolderPath('ProgramFilesX86'))
            user = Get-SetupWebViewRuntime 'CurrentUser' 'Default' ([Environment]::GetFolderPath('LocalApplicationData'))
        }
    }
}

function Test-SetupRuntimeFiles($Files, [string[]]$Names, [string]$State) {
    if ($Files -isnot [Collections.IDictionary]) { return $false }
    foreach ($name in $Names) {
        if ($Files[$name] -isnot [string] -or $Files[$name] -cne $State) { return $false }
    }
    $true
}

function Get-SetupPrerequisiteState($Facts, [version]$MinimumVc) {
    $vc = $Facts.vc_runtime
    $vcVersion = ConvertTo-SetupRuntimeVersion $vc.version
    $vcFiles = 'vcruntime140.dll', 'vcruntime140_1.dll', 'msvcp140.dll'
    $vcState = if ($vc.key_present -is [bool] -and $vc.key_present -and $vc.registration -ceq 'valid' -and
        ($vc.installed -is [int] -or $vc.installed -is [long]) -and $vc.installed -eq 1 -and
        $null -ne $vcVersion -and $null -ne $MinimumVc -and $vcVersion -ge $MinimumVc -and
        (Test-SetupRuntimeFiles $vc.files $vcFiles 'present')) { 'present' }
    elseif ($vc.key_present -is [bool] -and !$vc.key_present -and $vc.registration -ceq 'absent' -and
        $null -eq $vc.installed -and $null -eq $vc.version -and (Test-SetupRuntimeFiles $vc.files $vcFiles 'missing')) { 'missing' }
    else { 'inconsistent' }

    $webviewState = 'missing'
    $webviewFiles = 'msedgewebview2.exe', 'msedge.dll'
    foreach ($scope in $Facts.webview2.machine, $Facts.webview2.user) {
        $version = ConvertTo-SetupRuntimeVersion $scope.version
        if ($scope.key_present -is [bool] -and $scope.key_present -and $scope.pv_present -is [bool] -and $scope.pv_present -and
            $scope.payload_root_present -is [bool] -and $scope.payload_root_present -and $scope.registration -ceq 'valid' -and
            $null -ne $version -and $version -ge [version]'105.0.0.0' -and
            (Test-SetupRuntimeFiles $scope.files $webviewFiles 'present')) {
            $webviewState = 'present'
            break
        }
        if ($scope.key_present -isnot [bool] -or $scope.key_present -or $scope.pv_present -isnot [bool] -or $scope.pv_present -or
            $scope.payload_root_present -isnot [bool] -or $scope.payload_root_present -or $scope.registration -cne 'absent' -or
            $null -ne $scope.version -or !(Test-SetupRuntimeFiles $scope.files $webviewFiles 'missing')) { $webviewState = 'inconsistent' }
    }
    [ordered]@{ vc_runtime = $vcState; webview2 = $webviewState }
}
