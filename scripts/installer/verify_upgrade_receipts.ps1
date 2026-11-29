[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][ValidatePattern('(?-i:\A[0-9a-f]{40}\z)')][string]$Commit,
    [Parameter(Mandatory)][ValidatePattern('(?-i:\A[0-9a-f]{64}\z)')][string]$SetupSha256,
    [Parameter(Mandatory)][ValidatePattern('(?-i:\A[0-9a-f]{64}\z)')][string]$AlternateSetupSha256,
    [Parameter(Mandatory)][ValidatePattern('(?-i:\A[0-9a-f]{64}\z)')][string]$PreviousSetupSha256,
    [Parameter(Mandatory)][ValidatePattern('(?-i:\A[0-9a-f]{64}\z)')][string]$ManifestSha256,
    [Parameter(Mandatory)][ValidatePattern('(?-i:\A[0-9a-f]{64}\z)')][string]$ProbeSha256
)

$ErrorActionPreference = 'Stop'
function Test-ReceiptObject([object]$Value) {
    $Value -is [pscustomobject] -and $Value -isnot [array]
}

function Test-MatchingText([object]$Value, [string]$Expected) {
    $Value -is [string] -and [string]::Equals($Value, $Expected, [StringComparison]::Ordinal)
}

function Test-Sha256([object]$Value) {
    $Value -is [string] -and $Value -cmatch '\A[0-9a-f]{64}\z'
}

function Test-Integer([object]$Value, [int]$Expected) {
    ($Value -is [int] -or $Value -is [long]) -and $Value -eq $Expected
}

function Read-Receipt([string]$Name, [string]$Scope) {
    $path = Join-Path $Directory $Name
    if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing upgrade receipt: $Name" }
    $receipt = Get-Content -LiteralPath $path -Raw | ConvertFrom-Json -NoEnumerate
    if (-not (Test-ReceiptObject $receipt) -or -not (Test-MatchingText $receipt.commit $Commit) -or
        -not (Test-MatchingText $receipt.installer_sha256 $SetupSha256) -or
        -not (Test-MatchingText $receipt.result 'passed') -or -not (Test-MatchingText $receipt.scope $Scope)) {
        throw "Upgrade receipt is incomplete or does not match the candidate: $Name"
    }
    return $receipt
}

$upgrade = Read-Receipt 'production-upgrade.json' 'production_upgrade_lifecycle'
if (-not (Test-MatchingText $upgrade.manifest_sha256 $ManifestSha256) -or -not (Test-ReceiptObject $upgrade.saved_data_sha256) -or
    $upgrade.upgrade_verified -isnot [bool] -or
    !$upgrade.upgrade_verified -or $upgrade.uninstall_verified -isnot [bool] -or !$upgrade.uninstall_verified -or
    $upgrade.managed_uninstall_verified -isnot [bool] -or !$upgrade.managed_uninstall_verified -or
    $upgrade.startup_preserved_on_upgrade -isnot [bool] -or !$upgrade.startup_preserved_on_upgrade -or
    $upgrade.startup_preserved_on_repair -isnot [bool] -or !$upgrade.startup_preserved_on_repair -or
    $upgrade.loaded_startup_removed -isnot [bool] -or !$upgrade.loaded_startup_removed) {
    throw 'The packaged upgrade or uninstall was not verified against this manifest.'
}
$recovery = $upgrade.recovery
if ($AlternateSetupSha256 -ceq $SetupSha256 -or $PreviousSetupSha256 -ceq $SetupSha256 -or
    $AlternateSetupSha256 -ceq $PreviousSetupSha256 -or
    -not (Test-ReceiptObject $upgrade.previous) -or
    -not (Test-MatchingText $upgrade.previous.installer_sha256 $PreviousSetupSha256) -or
    -not (Test-ReceiptObject $recovery) -or
    -not (Test-MatchingText $recovery.scope 'production_update_file_lock') -or
    -not (Test-MatchingText $recovery.installer_sha256 $SetupSha256) -or
    -not (Test-MatchingText $recovery.previous_setup_sha256 $PreviousSetupSha256) -or
    -not (Test-MatchingText $recovery.alternate_setup_sha256 $AlternateSetupSha256) -or
    -not (Test-Integer $recovery.interrupted_exit_code 5) -or -not (Test-Integer $recovery.alternate_exit_code 7) -or
    -not (Test-Sha256 $recovery.previous_manifest_sha256) -or
    $recovery.previous_manifest_sha256 -ceq $ManifestSha256 -or
    -not (Test-MatchingText $recovery.target_manifest_sha256 $ManifestSha256) -or
    -not (Test-Sha256 $recovery.journal_sha256) -or
    -not (Test-MatchingText $recovery.journal_after_refusal_sha256 $recovery.journal_sha256) -or
    $recovery.refusal_verified -isnot [bool] -or !$recovery.refusal_verified -or
    $recovery.recovered -isnot [bool] -or !$recovery.recovered) {
    throw 'The exact candidate did not prove file replacement interruption, refusal and recovery.'
}
$residue = $recovery.synthetic_copy_residue
if (-not (Test-ReceiptObject $residue) -or
    -not (Test-MatchingText $residue.scope 'synthetic_inno_copy_residue') -or
    $residue.basename -isnot [string] -or $residue.basename -cnotmatch '\Ais-[0-9A-Z]{10}\.tmp\z' -or
    -not (Test-Sha256 $residue.original_sha256) -or
    -not (Test-MatchingText $residue.after_refusal_sha256 $residue.original_sha256) -or
    -not (Test-MatchingText $residue.preserved_sha256 $residue.original_sha256) -or
    $residue.preserved_basename -isnot [string] -or
    $residue.preserved_basename -cnotmatch ('\A' + [regex]::Escape($residue.basename) + '\.[1-9][0-9]*\.[0-9]+\.leftover\z') -or
    $residue.removed_from_runtime -isnot [bool] -or !$residue.removed_from_runtime -or
    $residue.verified -isnot [bool] -or !$residue.verified) {
    throw 'The exact candidate did not preserve the synthetic interrupted Inno copy during recovery.'
}
$repair = $upgrade.runtime_repair
if (-not (Test-ReceiptObject $repair) -or
    -not (Test-MatchingText $repair.scope 'production_missing_pinned_runtime') -or
    -not (Test-MatchingText $repair.installer_sha256 $SetupSha256) -or
    -not (Test-MatchingText $repair.file 'runtime/libusb-1.0.dll') -or
    -not (Test-Sha256 $repair.component_manifest_sha256) -or
    -not (Test-Sha256 $repair.runtime_sha256) -or
    -not (Test-MatchingText $repair.repaired_runtime_sha256 $repair.runtime_sha256) -or
    -not (Test-Integer $repair.exit_code 0) -or
    $repair.removed_before_repair -isnot [bool] -or !$repair.removed_before_repair -or
    $repair.verified -isnot [bool] -or !$repair.verified) {
    throw 'The exact candidate did not prove missing runtime repair.'
}
$conflict = $upgrade.foreign_task
if (-not (Test-ReceiptObject $conflict) -or
    -not (Test-MatchingText $conflict.scope 'production_foreign_backend_task_preflight') -or
    -not (Test-MatchingText $conflict.installer_sha256 $SetupSha256) -or
    -not (Test-Integer $conflict.exit_code 7) -or
    -not (Test-MatchingText $conflict.diagnostic 'Existing task action belongs to a different installation.') -or
    $conflict.protected_state_unchanged -isnot [bool] -or !$conflict.protected_state_unchanged) {
    throw 'The exact candidate did not prove refusal of a foreign backend task during upgrade preflight.'
}
foreach ($file in 'profile.json', 'state/sensor-sources.json', 'state/lighting-local.json', 'state/assets/ci-upgrade.txt') {
    if (-not (Test-Sha256 $upgrade.saved_data_sha256.$file)) {
        throw "Missing upgrade evidence for synthetic profile data: $file"
    }
}

$routes = Read-Receipt 'temperature-routes.json' 'saved_catalog_resolution'
if (-not (Test-MatchingText $routes.probe_sha256 $ProbeSha256) -or
    -not (Test-ReceiptObject $routes.before) -or -not (Test-ReceiptObject $routes.after) -or
    -not (Test-Sha256 $routes.before.scope_sha256) -or
    -not (Test-MatchingText $routes.after.scope_sha256 $routes.before.scope_sha256) -or
    $routes.before.routes -isnot [array] -or $routes.after.routes -isnot [array] -or
    $routes.before.routes.Count -ne 5 -or $routes.after.routes.Count -ne 5) {
    throw 'Missing the five temperature assignments and matching profile scope.'
}
for ($i = 0; $i -lt 5; $i++) {
    $before = $routes.before.routes[$i]
    $after = $routes.after.routes[$i]
    if (-not (Test-ReceiptObject $before) -or -not (Test-ReceiptObject $after) -or
        -not (Test-MatchingText $before.input "ci_sensor_$i") -or -not (Test-MatchingText $after.input $before.input) -or
        -not (Test-MatchingText $before.source "physical/ci-sensor-$i") -or
        -not (Test-MatchingText $after.source $before.source) -or
        -not (Test-Integer $before.revision 1) -or -not (Test-Integer $after.revision 1)) {
        throw "Temperature assignment $i is missing or changed."
    }
}

$configuration = Read-Receipt 'openrgb-configuration.json' 'preexisting_protected_fixture'
if (-not (Test-ReceiptObject $configuration.before) -or -not (Test-ReceiptObject $configuration.after) -or
    -not (Test-Sha256 $configuration.before.sha256) -or
    -not (Test-Sha256 $configuration.before.acl_sha256) -or
    -not (Test-MatchingText $configuration.after.sha256 $configuration.before.sha256) -or
    -not (Test-MatchingText $configuration.after.acl_sha256 $configuration.before.acl_sha256)) {
    throw 'Missing matching bytes and ACL evidence for protected OpenRGB Configuration.json.'
}
