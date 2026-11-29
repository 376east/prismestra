[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{64}$')][string]$SumsSha256
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $Directory).Path
$sums = Join-Path $root SHA256SUMS.txt
function Sha256([string]$Path) {
    (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLowerInvariant()
}
if ((Sha256 $sums) -cne $SumsSha256) { throw 'Checksum list differs from the build output.' }

$manifestPath = Join-Path $root install-manifest.json
$manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
$version = $manifest.installer_version
if ($manifest.product -cne 'Prismestra' -or $manifest.commit -cne $Commit -or
    $null -ne $manifest.data_namespace -or $version -cnotmatch '^\d{1,5}(\.\d{1,5}){3}$') {
    throw 'Expected the production installer manifest for this commit.'
}
$setupName = "Prismestra-Setup-$version-x64.exe"
$offlineName = "Prismestra-Setup-Offline-$version-x64.exe"
$expected = @($setupName, $offlineName, "Prismestra-Sources-$version.zip",
    'install-manifest.json', 'offline-install-manifest.json')
$actual = @(Get-ChildItem -LiteralPath $root -Force | ForEach-Object Name)
if (Compare-Object -ReferenceObject ($expected + 'SHA256SUMS.txt' + 'build-receipt.json') -DifferenceObject $actual -CaseSensitive) {
    throw 'Unexpected candidate files.'
}
$hashes = @{}
foreach ($line in Get-Content -LiteralPath $sums) {
    if ($line -cnotmatch '^([0-9a-f]{64})  ([a-zA-Z0-9._-]+)$') { throw 'Invalid checksum entry.' }
    $hash, $name = $Matches[1], $Matches[2]
    if ($name -cnotin $expected -or $hashes.ContainsKey($name)) { throw "Unexpected checksum entry: $name" }
    if ((Sha256 (Join-Path $root $name)) -cne $hash) { throw "File SHA-256 mismatch: $name" }
    $hashes[$name] = $hash
}
if ($hashes.Count -ne $expected.Count) { throw 'Candidate is missing file checksums.' }
$offline = Get-Content -LiteralPath (Join-Path $root 'offline-install-manifest.json') -Raw | ConvertFrom-Json
if ($manifest.app_sha256 -isnot [string] -or $manifest.app_sha256 -cnotmatch '\A[0-9a-f]{64}\z' -or
    $manifest.backend.sha256 -isnot [string] -or $manifest.backend.sha256 -cnotmatch '\A[0-9a-f]{64}\z' -or
    $offline.product -cne $manifest.product -or $offline.commit -cne $Commit -or
    $offline.installer_version -cne $version -or $null -ne $offline.data_namespace -or
    $offline.app_sha256 -cne $manifest.app_sha256 -or $offline.backend.sha256 -cne $manifest.backend.sha256 -or
    $null -eq $manifest.prerequisites.webview2_bootstrapper -or $null -ne $manifest.prerequisites.webview2_x64 -or
    $null -eq $offline.prerequisites.webview2_x64 -or $null -ne $offline.prerequisites.webview2_bootstrapper) {
    throw 'Expected two installer variants for the same Prismestra payload.'
}
# The receipt names the checksum digest, so the outer archive pins its bytes.
$receiptPath = Join-Path $root 'build-receipt.json'
if ((Get-Item -LiteralPath $receiptPath).Length -gt 64KB) {
    throw 'Build receipt exceeds the expected input size.'
}
$receiptBytes = [IO.File]::ReadAllBytes($receiptPath)
$receipt = [Text.UTF8Encoding]::new($false, $true).GetString($receiptBytes) | ConvertFrom-Json -AsHashtable -NoEnumerate
if ($receipt -isnot [Collections.IDictionary] -or
    $receipt.executables_sha256 -isnot [Collections.IDictionary] -or
    $receipt.install_manifests_sha256 -isnot [Collections.IDictionary]) {
    throw 'Expected the Windows build receipt and payload digest maps.'
}
function Confirm-BuildValue($Value, [string]$Expected, [string]$Field) {
    if ($Value -isnot [string] -or $Value -cne $Expected) {
        throw "Build receipt differs from the candidate ($Field)."
    }
}
Confirm-BuildValue $receipt.commit $Commit 'commit'
Confirm-BuildValue $receipt.installer_version $version 'installer_version'
Confirm-BuildValue $receipt.sums_sha256 $SumsSha256 'sums_sha256'
Confirm-BuildValue $receipt.executables_sha256['Prismestra.exe'] $manifest.app_sha256 'Prismestra.exe'
foreach ($name in $setupName, $offlineName) {
    Confirm-BuildValue $receipt.executables_sha256[$name] $hashes[$name] $name
}
foreach ($name in 'install-manifest.json', 'offline-install-manifest.json') {
    Confirm-BuildValue $receipt.install_manifests_sha256[$name] $hashes[$name] $name
}
Confirm-BuildValue $receipt.sources_sha256 $hashes["Prismestra-Sources-$version.zip"] 'sources_sha256'

$toolchainHashes = $receipt.cargo_lock_sha256, $receipt.msvc.linker_sha256, $receipt.windows_sdk.rc_sha256,
    $receipt.windows_sdk.kernel32_lib_sha256, $receipt.inno.bootstrap_sha256,
    $receipt.inno.iscc_sha256, $receipt.openrgb.bundle_sha256
if ($toolchainHashes.Where({ $_ -isnot [string] -or $_ -cnotmatch '\A[0-9a-f]{64}\z' }).Count -or
    $receipt.rustc -isnot [string] -or $receipt.rustc -cnotmatch '(?m)^host: x86_64-pc-windows-msvc\r?$' -or
    $receipt.cargo -isnot [string] -or $receipt.cargo -cnotmatch '\Acargo [0-9]' -or
    $receipt.msvc.toolset -isnot [string] -or $receipt.msvc.toolset -cnotmatch '\A[0-9]+(?:\.[0-9]+){2}\z' -or
    $receipt.windows_sdk.version -isnot [string] -or $receipt.windows_sdk.version -cnotmatch '\A[0-9]+(?:\.[0-9]+){3}\z' -or
    $receipt.inno.pinned_version -isnot [string] -or $receipt.inno.pinned_version -cnotmatch '\A[0-9]+(?:\.[0-9]+){2}\z') {
    throw 'The build receipt is missing native Windows toolchain evidence.'
}

[pscustomobject]@{
    BuildReceiptSha256 = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($receiptBytes)).ToLowerInvariant()
    InstallerVersion = $version
    AppSha256 = $manifest.app_sha256
    BackendSha256 = $manifest.backend.sha256
    OfflineSetup = Join-Path $root $offlineName
    OfflineSetupSha256 = $hashes[$offlineName]
    OfflineManifestSha256 = $hashes['offline-install-manifest.json']
    Setup = Join-Path $root $setupName
    SetupSha256 = $hashes[$setupName]
    ManifestSha256 = $hashes['install-manifest.json']
    SourcesSha256 = $hashes["Prismestra-Sources-$version.zip"]
}
