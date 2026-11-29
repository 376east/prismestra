#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$CandidateArchive,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{64}\z', Options = 'None')][string]$ArtifactSha256,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{40}\z', Options = 'None')][string]$Commit,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{64}\z', Options = 'None')][string]$SumsSha256,
    [Parameter(Mandatory)][string]$InstallerVersion,
    [Parameter(Mandatory)][guid]$TrialSalt,
    [Parameter(Mandatory)][ValidateSet('Before', 'After')][string]$Phase
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot setup_client_observations.ps1)

if (!$IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64' -or
    [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64' -or $TrialSalt -eq [guid]::Empty) {
    throw 'Use native x64 Windows PowerShell with a nonempty trial salt.'
}
$sid = Get-ClientSetupSid
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
try {
    if (![Security.Principal.WindowsPrincipal]::new($identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Capture recovery state from an elevated PowerShell session of the installed owner.'
    }
} finally { $identity.Dispose() }

$directory = [IO.Directory]::CreateTempSubdirectory('prismestra-recovery-capture-').FullName
try {
    $verified = & (Join-Path $PSScriptRoot expand_promotion_archive.ps1) -Archive $CandidateArchive -Directory $directory `
        -ArtifactSha256 $ArtifactSha256 -Commit $Commit -InstallerVersion $InstallerVersion -SumsSha256 $SumsSha256
    $snapshot = Get-ClientRecoverySnapshot $verified $directory $Commit $sid $TrialSalt $Phase
    ConvertTo-Json -InputObject $snapshot
} finally { [IO.Directory]::Delete($directory, $true) }
