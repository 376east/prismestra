# Shared checks for the normalized release minimum in an already verified archive.
function Read-ReleaseMinimum([string]$Path, $Verified, [string]$Commit, [string]$InstallerVersion, $BaselineSha256) {
    if (!$PSBoundParameters.ContainsKey('BaselineSha256')) {
        $baseline = Get-Content -LiteralPath (Join-Path $PSScriptRoot stable-upgrade-baseline.lock.json) -Raw | ConvertFrom-Json
        $BaselineSha256 = $baseline.sha256
    }
    if ($BaselineSha256 -isnot [string] -or $BaselineSha256 -cnotmatch '\A[0-9a-f]{64}\z') {
        throw 'Expected the exact current Stable upgrade baseline digest.'
    }
    $expected = [ordered]@{
        commit = $Commit
        installer_version = $InstallerVersion
        baseline_setup_sha256 = $BaselineSha256
        setup_sha256 = $Verified.SetupSha256
        offline_setup_sha256 = $Verified.OfflineSetupSha256
        sources_sha256 = $Verified.SourcesSha256
    }
    $reportFields = 'light_report_sha256', 'offline_report_sha256', 'upgrade_report_sha256'
    $fields = @($expected.Keys) + $reportFields
    $result = [ordered]@{}

    # Recheck the bytes against the archive verifier before reading the extra evidence.
    if ((Get-Item -LiteralPath $Path).Length -gt 64KB) { throw 'Build receipt exceeds the expected input size.' }
    $bytes = [IO.File]::ReadAllBytes($Path)
    $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
    if ($digest -cne $Verified.BuildReceiptSha256) { throw 'Build receipt changed after candidate verification.' }
    $json = [Text.UTF8Encoding]::new($false, $true).GetString($bytes)
    $document = [System.Text.Json.JsonDocument]::Parse($json)
    try {
        $sections = @($document.RootElement.EnumerateObject() | Where-Object Name -CEQ 'release_minimum')
        if ($sections.Count -ne 1 -or $sections[0].Value.ValueKind -ne 'Object') {
            throw 'Expected one release_minimum object in the build receipt.'
        }
        $proof = $sections[0].Value
        if (@($proof.EnumerateObject()).Count -ne $fields.Count) {
            throw 'Unexpected or missing release_minimum fields in the build receipt.'
        }
        foreach ($field in $fields) {
            $property = [System.Text.Json.JsonElement]::new()
            if (!$proof.TryGetProperty($field, [ref]$property) -or $property.ValueKind -ne 'String') {
                throw "Expected a release_minimum string field: $field."
            }
            $value = $property.GetString()
            if ($field -cin $reportFields) {
                if ($value -cnotmatch '\A[0-9a-f]{64}\z') { throw "Invalid release_minimum digest: $field." }
            } elseif ($value -cne $expected[$field]) {
                throw "Release minimum evidence differs from the retained candidate or Stable baseline ($field)."
            }
            $result[$field] = $value
        }
    } finally { $document.Dispose() }
    $result
}

function Get-ReleaseMinimumDigest($Minimum) {
    $bytes = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json -InputObject $Minimum -Compress))
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
}

function Assert-ReleaseMinimumPins($Verified, $Pins, [switch]$UseArchivedBaseline) {
    $receipt = Join-Path (Split-Path -Parent $Verified.Setup) 'build-receipt.json'
    $inputs = @{ Path = $receipt; Verified = $Verified; Commit = $Pins.commit; InstallerVersion = $Pins.installer_version }
    # Client trials can replay a verified receipt after the checkout's Stable baseline advances.
    if ($UseArchivedBaseline) { $inputs.BaselineSha256 = $Pins.baseline_setup_sha256 }
    $minimum = Read-ReleaseMinimum @inputs
    if ($Pins.baseline_setup_sha256 -isnot [string] -or $minimum.baseline_setup_sha256 -cne $Pins.baseline_setup_sha256 -or
        $Pins.release_minimum_sha256 -isnot [string] -or (Get-ReleaseMinimumDigest $minimum) -cne $Pins.release_minimum_sha256) {
        throw 'Release minimum evidence in the candidate archive differs from the receipt.'
    }
}
