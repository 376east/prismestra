#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{64}$')][string]$ArtifactSha256,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
    [Parameter(Mandatory)][ValidatePattern('\A(0|[1-9][0-9]{0,4})(?:\.(0|[1-9][0-9]{0,4})){3}\z')][string]$InstallerVersion,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{64}$')][string]$SumsSha256
)

$ErrorActionPreference = 'Stop'
if ($InstallerVersion.Split('.').Where({ [int]$_ -gt 65535 }).Count) { throw 'Invalid installer version.' }
$archivePath = (Resolve-Path -LiteralPath $Archive).Path
$root = (Resolve-Path -LiteralPath $Directory).Path
$expected = @("Prismestra-Setup-$InstallerVersion-x64.exe", "Prismestra-Setup-Offline-$InstallerVersion-x64.exe",
    "Prismestra-Sources-$InstallerVersion.zip", 'install-manifest.json', 'offline-install-manifest.json', 'SHA256SUMS.txt',
    'build-receipt.json')
$file = [IO.File]::Open($archivePath, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
try {
    # Hash and unpack the same opened file.
    $hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($file)).ToLowerInvariant()
    if ($hash -cne $ArtifactSha256) { throw 'Candidate artifact ZIP SHA-256 differs from the pin.' }
    $file.Position = 0
    $zip = [IO.Compression.ZipArchive]::new($file, [IO.Compression.ZipArchiveMode]::Read, $true)
    try {
        $names = @($zip.Entries | ForEach-Object FullName)
        if ($names.Count -ne $expected.Count -or
            (Compare-Object -ReferenceObject $expected -DifferenceObject $names -CaseSensitive)) {
            throw 'Unexpected files in the candidate artifact ZIP for the pinned installer version.'
        }
        foreach ($entry in $zip.Entries) {
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $root $entry.FullName), $false)
        }
    }
    finally { $zip.Dispose() }
}
finally { $file.Dispose() }

$verified = & (Join-Path $PSScriptRoot verify_candidate.ps1) -Directory $root -Commit $Commit -SumsSha256 $SumsSha256
if ($verified.InstallerVersion -cne $InstallerVersion) { throw 'Candidate installer version differs from the explicit pin.' }
$verified
