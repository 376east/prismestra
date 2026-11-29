$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (-not (Get-Command Get-AuthenticodeSignature -ErrorAction SilentlyContinue)) {
    function Get-AuthenticodeSignature { [pscustomobject]@{ Status = 'NotSigned' } }
}

$verifier = Join-Path $PSScriptRoot verify_release_tag.ps1
$candidateVerifier = Join-Path $PSScriptRoot verify_candidate.ps1
$publisher = Join-Path $PSScriptRoot publish_release.ps1
$fixture = Join-Path ([System.IO.Path]::GetTempPath()) "prismestra-release-tag-$([guid]::NewGuid())"
New-Item -ItemType Directory -Path $fixture | Out-Null
Push-Location -LiteralPath $fixture
try {
    git init --quiet
    git -c user.name=Fixture -c user.email=fixture@example.invalid -c commit.gpgsign=false commit --quiet --allow-empty -m Fixture
    $fixtureCommit = git rev-parse HEAD
    $recordPath = Join-Path $fixture 'sealed-promotion-record.json'
    $approvedAt = [DateTime]::UtcNow.AddMinutes(-1).ToString('o')
    $draft = '{"approved_at":"' + $approvedAt + '"}'
    [IO.File]::WriteAllText($recordPath, $draft)
    $draftDigest = (Get-FileHash -LiteralPath $recordPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $trailer = "Prismestra-Promotion-Draft-SHA256: $draftDigest"
    git -c user.name=Fixture -c user.email=fixture@example.invalid -c tag.gpgsign=false tag -a v1.2.3 -m Fixture -m $trailer
    $tagObject = git rev-parse refs/tags/v1.2.3
    $sealed = $draft.Substring(0, $draft.Length - 1) + ',"tag_object":"' + $tagObject + '"}'
    [IO.File]::WriteAllText($recordPath, $sealed)
    git -c tag.gpgsign=false tag v1.2.4
    $fixtureState = @{
        Tag = $tagObject
        TagMessage = "Fixture`n`n$trailer`n"
        TaggerDate = [DateTime]::UtcNow.ToString('o')
        TagTarget = $fixtureCommit
        Master = $fixtureCommit
        Conclusion = 'success'
        Comparison = 'ahead'
        Releases = @(
            @{ Tag = 'v1.2.2'; Draft = $false; Prerelease = $false }
            @{ Tag = 'build-inputs-v1'; Draft = $false; Prerelease = $false }
            @{ Tag = 'v9.0.0'; Draft = $true; Prerelease = $false }
            @{ Tag = 'v8.0.0'; Draft = $false; Prerelease = $true }
        )
        Calls = @()
        Waits = @()
        VisibilityDelay = 0
        DraftReads = 0
        TagChecks = 0
        MasterChecks = 0
    }
    $repository = 'fixture/prismestra'
    $fixtureUrl = 'https://example.invalid/release/v1.2.3'

    function Start-Sleep([int]$Seconds) { $fixtureState.Waits += $Seconds }

    function gh {
        $global:LASTEXITCODE = 0
        if ($args[0] -ceq 'api') {
            if ($args[1] -cne '--hostname' -or $args[2] -cne 'github.com') {
                throw 'Expected the public GitHub API host.'
            }
            if ($args[5] -cnotlike 'https://uploads.github.com/*') {
                $args = @('api') + @($args[3..($args.Count - 1)])
            }
        }
        $request = $args -join ' '
        if ($args[0] -ceq 'release' -and $args[2] -ceq 'v1.2.3') {
            $fixtureState.Calls += $args[1]
            switch -Exact ($args[1]) {
                'create' {
                    if ($args[$args.IndexOf('--repo') + 1] -cne "github.com/$repository" -or
                        $args -cnotcontains '--verify-tag' -or $args -cnotcontains '--draft' -or $args -ccontains '--latest') {
                        throw 'Expected an unpublished draft for an existing tag.'
                    }
                    $fixtureState.Draft = [ordered]@{
                        id = 42; tag_name = 'v1.2.3'; draft = $true; prerelease = $false
                        name = $args[$args.IndexOf('--title') + 1]
                        body = $args[$args.IndexOf('--notes') + 1]
                        assets = @()
                    }
                }
                default { throw "Unexpected GitHub release request: $request" }
            }
            return
        }
        if ($args[0] -ceq 'api' -and $args[1] -ceq '--hostname' -and $args[2] -ceq 'github.com' -and
            $args[3] -ceq '--method' -and $args[4] -ceq 'POST') {
            $path = $args[$args.IndexOf('--input') + 1]
            $file = Get-Item -LiteralPath $path
            if ($args[5] -cne "https://uploads.github.com/repos/$repository/releases/42/assets?name=$($file.Name)" -or
                $args -cnotcontains 'Content-Type: application/octet-stream' -or
                $args -cnotcontains "Content-Length: $($file.Length)") {
                throw 'Expected a streaming upload to the validated draft ID.'
            }
            $fixtureState.Calls += 'upload'
            if ($fixtureState.FailUploadOnce) {
                $fixtureState.FailUploadOnce = $false
                $fixtureState.Draft.assets += @{ id = 1001; name = $file.Name; state = 'starter'; size = 0; digest = $null }
                $global:LASTEXITCODE = 1
                return
            }
            $digest = (Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant()
            if ($fixtureState.Corrupt) { $digest = '0' * 64 }
            $fixtureState.Draft.assets += @{ name = $file.Name; state = 'uploaded'; digest = "sha256:$digest" }
            if ($fixtureState.TagAfterUpload) { $fixtureState.Tag = $fixtureState.TagAfterUpload }
            if ($fixtureState.AdvanceVersion -and $fixtureState.Draft.assets.Count -eq 3) {
                $fixtureState.Releases += @{ Tag = 'v1.2.4'; Draft = $false; Prerelease = $false }
            }
            return
        }
        switch -Exact ($request) {
            "api repos/$repository/git/ref/tags/v1.2.3 --jq .object.sha" {
                $fixtureState.TagChecks++
                $fixtureState.Tag
            }
            "api repos/$repository/git/tags/$($fixtureState.Tag)" {
                @{
                    sha = $fixtureState.Tag; tag = 'v1.2.3'; message = $fixtureState.TagMessage
                    tagger = @{ date = $fixtureState.TaggerDate }
                    object = @{ type = 'commit'; sha = $fixtureState.TagTarget }
                } | ConvertTo-Json -Depth 3 -Compress
            }
            "api repos/$repository/git/ref/heads/master --jq .object.sha" {
                $fixtureState.MasterChecks++
                $fixtureState.Master
            }
            "api repos/$repository/git/ref/heads/master --header Cache-Control: no-cache --jq .object.sha" {
                $fixtureState.MasterChecks++
                if ($fixtureState.RollbackOnPublicationCheck) { $fixtureState.Master = $otherObject }
                $fixtureState.Master
            }
            "api --method GET repos/$repository/compare/$fixtureCommit...$($fixtureState.Master) -F per_page=1 --jq if .merge_base_commit.sha == `"$fixtureCommit`" then .status else `"wrong-base`" end" {
                $fixtureState.Comparison
            }
            "api --method GET repos/$repository/actions/workflows/windows.yml/runs -f branch=master -f event=push -f head_sha=$fixtureCommit -F per_page=1 --jq .workflow_runs[0].conclusion" {
                $fixtureState.Conclusion
            }
            "api --paginate --method GET repos/$repository/releases -F per_page=100 --jq .[] | select(.draft == false and .prerelease == false) | .tag_name" {
                $fixtureState.Releases | Where-Object { !$_.Draft -and !$_.Prerelease } | ForEach-Object Tag
                if ($fixtureState.Draft -and !$fixtureState.Draft.draft -and !$fixtureState.Draft.prerelease) {
                    $fixtureState.Draft.tag_name
                }
            }
            "api --paginate --method GET repos/$repository/releases -F per_page=100 --jq .[] | select(.tag_name == `"v1.2.3`") | .id" {
                if ($fixtureState.TagOnLookup) { $fixtureState.Tag = $fixtureState.TagOnLookup }
                if ($fixtureState.Draft) {
                    if ($fixtureState.VisibilityDelay -gt 0) { $fixtureState.VisibilityDelay-- }
                    else { $fixtureState.Draft.id }
                }
            }
            "api repos/$repository/releases/tags/v1.2.3" {
                $fixtureState.Draft | ConvertTo-Json -Depth 4 -Compress
            }
            "api repos/$repository/releases/42" {
                $fixtureState.DraftReads++
                if ($fixtureState.DraftReads -eq $fixtureState.TamperOnDraftRead) {
                    $fixtureState.Draft.assets[0].digest = 'sha256:' + ('0' * 64)
                }
                if ($fixtureState.DraftReads -eq $fixtureState.RollbackOnDraftRead) {
                    $fixtureState.Master = $otherObject
                    $fixtureState.Comparison = 'diverged'
                }
                $fixtureState.Draft | ConvertTo-Json -Depth 4 -Compress
            }
            "api repos/$repository/releases/assets/1001 --header Accept: application/vnd.github+json" {
                $asset = if ($fixtureState.DirectAsset) { $fixtureState.DirectAsset } else {
                    $fixtureState.Draft.assets | Where-Object id -EQ 1001
                }
                $asset | ConvertTo-Json -Compress
            }
            "api --method DELETE repos/$repository/releases/assets/1001" {
                if (!$fixtureState.Draft.draft) { throw 'Expected recovery on a draft.' }
                $fixtureState.Calls += 'delete'
                $fixtureState.Draft.assets = @($fixtureState.Draft.assets | Where-Object id -NE 1001)
            }
            "api --method PATCH repos/$repository/releases/42 -F draft=false -F prerelease=false -f make_latest=true" {
                $fixtureState.Calls += 'publish'
                $fixtureState.Draft.draft = $false
                $fixtureState.Draft.html_url = $fixtureUrl
                $data = $fixtureState.Draft | ConvertTo-Json -Depth 4 | ConvertFrom-Json -AsHashtable
                switch -Exact ($fixtureState.CorruptPublishResponse) {
                    'wrong-digest' { $data.assets[0].digest = 'sha256:' + ('0' * 64) }
                    'wrong-download' {
                        $data.body = $data.body.Replace("https://github.com/$repository/releases/download/v1.2.3/Prismestra-Setup-1.2.3.0-x64.exe", 'https://example.invalid/unverified.exe')
                    }
                    'array-digest' { $data.assets[0].digest = @() }
                    'array-state' { $data.assets[0].state = @() }
                    'array-asset' { $data.assets[0] = @($data.assets[0]) }
                    'array-tag' { $data.tag_name = @() }
                    'array-id' { $data.id = @($data.id) }
                    'array-root' { return (ConvertTo-Json -InputObject @($data) -Depth 5 -Compress) }
                }
                $data | ConvertTo-Json -Depth 4 -Compress
            }
            default { throw "Unexpected GitHub request: $request" }
        }
    }

    function Assert-Rejected([string]$Tag, [string]$Message, [string]$ExpectedTagObject,
        [string]$PromotionRecordPath, [switch]$VerifyExisting) {
        $params = @{ Tag = $Tag; Commit = $fixtureCommit; Repository = $repository; VerifyExisting = $VerifyExisting }
        if ($ExpectedTagObject) { $params.ExpectedTagObject = $ExpectedTagObject }
        if ($PromotionRecordPath) { $params.PromotionRecordPath = $PromotionRecordPath }
        try {
            $null = & $verifier @params
        } catch {
            if ($_.Exception.Message.Contains($Message)) { return }
            throw
        }
        throw "Expected $Tag to be rejected: $Message"
    }

    $result = & $verifier -Tag v1.2.3 -Commit $fixtureCommit -Repository $repository
    if ($result.Version -cne '1.2.3.0' -or $result.TagObject -cne $fixtureState.Tag) {
        throw 'The verified release did not return the correct version and tag identity.'
    }
    $null = & $verifier -Tag v1.2.3 -Commit $fixtureCommit -Repository $repository -PromotionRecordPath $recordPath
    $validAnnotation = $fixtureState.TagMessage
    $fixtureState.TagMessage = "Fixture`n"
    Assert-Rejected v1.2.3 'one exact Prismestra-Promotion-Draft-SHA256 pin' $tagObject $recordPath
    $fixtureState.TagMessage = "Fixture`n`nPrismestra-Promotion-Draft-SHA256: $('0' * 64)`n"
    Assert-Rejected v1.2.3 'pins a different approved promotion draft' $tagObject $recordPath
    $fixtureState.TagMessage = $validAnnotation
    $validTaggerDate = $fixtureState.TaggerDate
    $fixtureState.TaggerDate = [DateTime]::UtcNow.AddMinutes(-5).ToString('o')
    Assert-Rejected v1.2.3 'tag predates the approved promotion draft' $tagObject $recordPath
    $fixtureState.TaggerDate = $validTaggerDate
    [IO.File]::WriteAllText($recordPath, $sealed + "`n")
    Assert-Rejected v1.2.3 'must retain the exact approved draft and tag suffix' $tagObject $recordPath
    [IO.File]::WriteAllText($recordPath, $sealed)

    $otherObject = '0' * 40
    Assert-Rejected 'v1.2.3-preview.1' 'stable vMAJOR.MINOR.PATCH'
    Assert-Rejected 'v01.2.3' 'stable vMAJOR.MINOR.PATCH'
    Assert-Rejected 'v65536.2.3' 'stable vMAJOR.MINOR.PATCH'
    Assert-Rejected 'v1.2.4' 'requires an annotated tag'
    Assert-Rejected 'v1.2.3' 'match the release inputs' $otherObject
    $fixtureState.Tag = $otherObject
    Assert-Rejected 'v1.2.3' 'live release tag differs'
    $fixtureState.Tag = $result.TagObject
    $fixtureState.Master = $otherObject
    $null = & $verifier -Tag v1.2.3 -Commit $fixtureCommit -Repository $repository
    $fixtureState.Comparison = 'diverged'
    Assert-Rejected 'v1.2.3' 'reachable from master'
    $fixtureState.Comparison = 'wrong-base'
    Assert-Rejected 'v1.2.3' 'reachable from master'
    $fixtureState.Comparison = 'ahead'
    $fixtureState.Conclusion = 'failure'
    Assert-Rejected 'v1.2.3' 'successful Windows CI'
    $fixtureState.Conclusion = $null
    Assert-Rejected 'v1.2.3' 'successful Windows CI'
    $fixtureState.Conclusion = 'success'
    $originalReleases = $fixtureState.Releases
    $fixtureState.Releases += @{ Tag = 'v1.2.10'; Draft = $false; Prerelease = $false }
    Assert-Rejected 'v1.2.3' 'newer than the already published v1.2.10'
    $fixtureState.Releases = $originalReleases + @{ Tag = 'v1.2.3'; Draft = $false; Prerelease = $false }
    Assert-Rejected 'v1.2.3' 'newer than the already published v1.2.3'
    $fixtureState.Releases = $originalReleases

    $payload = New-Item -ItemType Directory -Path (Join-Path $fixture candidate)
    $setupName = "Prismestra-Setup-$($result.Version)-x64.exe"
    $offlineName = "Prismestra-Setup-Offline-$($result.Version)-x64.exe"
    $sourceName = "Prismestra-Sources-$($result.Version).zip"
    foreach ($file in $setupName, $offlineName, $sourceName) {
        Set-Content -LiteralPath (Join-Path $payload.FullName $file) -Value $file
    }
    $manifest = @{ product = 'Prismestra'; commit = $fixtureCommit; installer_version = $result.Version
        app_sha256 = 'a' * 64; backend = @{ sha256 = 'b' * 64 } }
    $manifest.prerequisites = @{ webview2_bootstrapper = @{ file = 'MicrosoftEdgeWebview2Setup.exe' } }
    $manifest | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $payload.FullName 'install-manifest.json')
    $manifest.prerequisites = @{ webview2_x64 = @{ file = 'MicrosoftEdgeWebView2RuntimeInstallerX64.exe' } }
    $manifest | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $payload.FullName 'offline-install-manifest.json')
    $sums = Join-Path $payload.FullName 'SHA256SUMS.txt'
    $candidateHashes = @{}
    Get-ChildItem -LiteralPath $payload.FullName -File | ForEach-Object {
        $digest = (Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant()
        $candidateHashes[$_.Name] = $digest
        "$digest  $($_.Name)"
    } | Set-Content -LiteralPath $sums
    $sumsHash = (Get-FileHash -LiteralPath $sums).Hash.ToLowerInvariant()
    $receiptPath = Join-Path $payload.FullName 'build-receipt.json'
    @{
        commit = $fixtureCommit; installer_version = $result.Version; sums_sha256 = $sumsHash
        native_build_scope = @('app', 'setup_helpers', 'upgrade_route_probe', 'openrgb_component')
        runner = @{ image = 'win22'; version = '20261122.1.0' }
        rustc = "rustc 1.99.1`nhost: x86_64-pc-windows-msvc`nrelease: 1.99.1"
        cargo = 'cargo 1.99.1'; cargo_lock_sha256 = '1' * 64
        msvc = @{ toolset = '14.44.35207'; linker = 'C:\VC\bin\Hostx64\x64\link.exe'; linker_sha256 = '2' * 64 }
        windows_sdk = @{ version = '10.0.26100.0'; rc_sha256 = '3' * 64; kernel32_lib_sha256 = '4' * 64 }
        inno = @{ pinned_version = '6.7.4'; bootstrap_sha256 = '5' * 64; iscc_sha256 = '6' * 64 }
        openrgb = @{ origin = 'current_runner'; cache_key = '7' * 64; bundle_sha256 = '8' * 64 }
        prerequisites_sha256 = @{ 'MicrosoftEdgeWebview2Setup.exe' = '9' * 64 }
        executables_sha256 = @{
            'Prismestra.exe' = $manifest.app_sha256
            $setupName = $candidateHashes[$setupName]
            $offlineName = $candidateHashes[$offlineName]
        }
        install_manifests_sha256 = @{
            'install-manifest.json' = $candidateHashes['install-manifest.json']
            'offline-install-manifest.json' = $candidateHashes['offline-install-manifest.json']
        }
        sources_sha256 = $candidateHashes[$sourceName]
    } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $receiptPath
    $verified = & $candidateVerifier -Directory $payload.FullName -Commit $fixtureCommit -SumsSha256 $sumsHash
    if ($verified.BuildReceiptSha256 -cne (Get-FileHash -LiteralPath $receiptPath).Hash.ToLowerInvariant()) {
        throw 'Expected the exact build receipt digest for a verified direct candidate.'
    }
    $publishInputs = @{
        Directory = $payload.FullName; Tag = 'v1.2.3'; Commit = $fixtureCommit; Repository = $repository
        TagObject = $result.TagObject; SumsSha256 = $sumsHash; RunId = '180'
    }
    function Assert-PublishRejected([string]$Message, [switch]$VerifyExisting) {
        try {
            $null = & $publisher @publishInputs -VerifyExisting:$VerifyExisting
        } catch {
            if ($_.Exception.Message.Contains($Message) -and $fixtureState.Calls -cnotcontains 'publish' -and
                (!$VerifyExisting -or !$fixtureState.Calls.Count)) { return }
            throw
        }
        throw "Expected publication to fail before promotion: $Message"
    }

    $fixtureState.TagOnLookup = $otherObject
    Assert-PublishRejected 'live release tag differs'
    if ($fixtureState.Calls.Count) { throw 'A moved tag must block draft creation.' }
    $fixtureState.Tag = $result.TagObject
    $fixtureState.TagOnLookup = $null

    $fixtureState.VisibilityDelay = 99
    Assert-PublishRejected 'The new release draft was not found'
    if (($fixtureState.Calls -join ',') -cne 'create' -or ($fixtureState.Waits -join ',') -cne '1,2,4,8') {
        throw 'An invisible draft must exhaust bounded lookup without a second create.'
    }
    $fixtureState.Draft = $null
    $fixtureState.Calls = @()
    $fixtureState.Waits = @()
    $fixtureState.VisibilityDelay = 0

    $fixtureState.TagAfterUpload = $otherObject
    Assert-PublishRejected 'live release tag differs'
    if (($fixtureState.Calls -join ',') -cne 'create,upload') {
        throw 'A moved tag must block further uploads to the draft.'
    }
    $fixtureState.Tag = $result.TagObject
    $fixtureState.TagAfterUpload = $null
    $fixtureState.Draft = $null
    $fixtureState.Calls = @()

    $fixtureState.FailUploadOnce = $true
    Assert-PublishRejected 'Could not upload the verified release asset'
    if (($fixtureState.Calls -join ',') -cne 'create,upload') { throw 'Expected one failed upload.' }
    $fixtureState.Calls = @()
    $starter = $fixtureState.Draft.assets[0].Clone()
    foreach ($field in 'size', 'id', 'name', 'digest') {
        $bad = $starter.Clone()
        $bad[$field] = @{ size = 1; id = '1001'; name = 'Unexpected.exe'; digest = 'sha256:unexpected' }[$field]
        $fixtureState.Draft.assets = @($bad)
        $message = if ($field -ceq 'name') { 'does not match the verified candidate' } else { 'starter asset is ambiguous' }
        Assert-PublishRejected $message
    }
    $bad = $starter.Clone()
    $bad.Remove('size')
    $fixtureState.Draft.assets = @($bad)
    Assert-PublishRejected 'starter asset is ambiguous'
    $fixtureState.Draft.assets = @($starter, @{
        name = 'Prismestra-Sources-1.2.3.0.zip'; state = 'uploaded'; digest = 'sha256:unexpected'
    })
    Assert-PublishRejected 'Draft asset does not match the verified candidate'
    $fixtureState.Draft.assets = @($starter)
    $fixtureState.DirectAsset = $starter.Clone()
    $fixtureState.DirectAsset.size = 1
    Assert-PublishRejected 'Draft starter asset differs from its direct record'
    $fixtureState.DirectAsset = $null
    $fixtureState.TagOnLookup = $otherObject
    Assert-PublishRejected 'live release tag differs'
    $fixtureState.TagOnLookup = $null
    $fixtureState.Tag = $result.TagObject
    if ($fixtureState.Calls.Count) { throw 'Unverified starter recovery must not mutate the draft.' }
    $null = & $publisher @publishInputs
    if (($fixtureState.Calls -join ',') -cne 'delete,upload,upload,upload,publish') {
        throw 'Expected recovery to remove the empty starter and upload into the same draft.'
    }
    $fixtureState.Draft = $null
    $fixtureState.Calls = @()

    $fixtureState.Corrupt = $true
    Assert-PublishRejected 'Draft asset does not match the verified candidate'
    $fixtureState.Draft = $null
    $fixtureState.Calls = @()
    $fixtureState.Corrupt = $false
    $fixtureState.AdvanceVersion = $true
    $fixtureState.VisibilityDelay = 2
    Assert-PublishRejected 'newer than the already published v1.2.4'
    if (($fixtureState.Calls -join ',') -cne 'create,upload,upload,upload' -or
        ($fixtureState.Waits -join ',') -cne '1,2' -or $fixtureState.Draft.assets.Count -ne 3) {
        throw 'Expected verified draft assets to be retained after a newer publication.'
    }
    $fixtureState.Calls = @()
    $fixtureState.Releases = $originalReleases
    $fixtureState.AdvanceVersion = $false
    $fixtureState.DraftReads = 0
    $savedDigest = $fixtureState.Draft.assets[0].digest
    $fixtureState.TamperOnDraftRead = 2
    Assert-PublishRejected 'Draft asset does not match the verified candidate'
    if ($fixtureState.Calls.Count) { throw 'A changed resumed draft must block all writes.' }
    $fixtureState.Draft.assets[0].digest = $savedDigest
    $fixtureState.TamperOnDraftRead = $null

    $fixtureState.DraftReads = 0
    $fixtureState.Master = $fixtureCommit
    $fixtureState.RollbackOnDraftRead = 2
    Assert-PublishRejected 'live master ref changed'
    if ($fixtureState.Calls.Count -or !$fixtureState.Draft.draft) {
        throw 'A rollback during draft verification must leave the draft private.'
    }
    $fixtureState.RollbackOnDraftRead = $null
    $fixtureState.Master = $fixtureCommit
    $fixtureState.Comparison = 'ahead'

    $fixtureState.RollbackOnPublicationCheck = $true
    Assert-PublishRejected 'live master ref changed'
    if ($fixtureState.Calls.Count -or !$fixtureState.Draft.draft) {
        throw 'Movement after final ancestry and CI verification must leave the draft private.'
    }
    $fixtureState.RollbackOnPublicationCheck = $false
    $fixtureState.Master = $fixtureCommit

    $validBody = $fixtureState.Draft.body
    $lightLine = [regex]::Match($validBody, '(?m)^Setup SHA-256: [a-f0-9]{64}').Value
    $offlineLine = [regex]::Match($validBody, '(?m)^Offline Setup SHA-256: [a-f0-9]{64}').Value
    foreach ($badBody in @(
        $validBody.Replace($lightLine, 'Setup SHA-256: ' + ('0' * 64))
        $validBody.Replace($lightLine, '')
        ($validBody + [Environment]::NewLine + $lightLine)
        $validBody.Replace($offlineLine, 'Offline Setup SHA-256: ' + ('0' * 64))
    )) {
        $fixtureState.Draft.body = $badBody
        Assert-PublishRejected 'Release notes must advertise the exact candidate hash'
        if ($fixtureState.Calls.Count) { throw 'Incorrect release notes must block all draft mutations.' }
    }
    foreach ($name in 'Prismestra-Setup-1.2.3.0-x64.exe', 'Prismestra-Setup-Offline-1.2.3.0-x64.exe') {
        $expectedUrl = "https://github.com/$repository/releases/download/v1.2.3/$name"
        $fixtureState.Draft.body = $validBody.Replace($expectedUrl, 'https://example.invalid/unverified.exe')
        Assert-PublishRejected 'notes must link directly to the verified Light and Offline Setup downloads'
        if ($fixtureState.Calls.Count) { throw 'A different download link must block publication.' }
    }
    $quotedLight = 'Setup SHA-256: `{0}`' -f $lightLine.Substring('Setup SHA-256: '.Length)
    $fixtureState.Draft.body = $validBody.Replace($lightLine, $quotedLight) -replace '\r?\n', "`r`n"
    if ((& $publisher @publishInputs) -cne $fixtureUrl -or ($fixtureState.Calls -join ',') -cne 'publish') {
        throw 'Expected verified draft to resume without uploading again.'
    }
    foreach ($response in 'wrong-digest', 'wrong-download', 'array-digest', 'array-state', 'array-asset', 'array-tag', 'array-id', 'array-root') {
        $fixtureState.Calls = @()
        $fixtureState.Draft.draft = $true
        $fixtureState.CorruptPublishResponse = $response
        $message = if ($response -cin 'array-tag', 'array-id', 'array-root') {
            'Published release does not belong to this verified tag and workflow run'
        } elseif ($response -ceq 'wrong-download') {
            'Published release notes must link directly to the verified Light and Offline Setup downloads'
        } else {
            'Published release asset does not match the verified candidate'
        }
        try {
            $null = & $publisher @publishInputs
            throw "Expected the $response response to fail verification."
        } catch {
            if (!$_.Exception.Message.Contains($message)) { throw }
        }
        if (($fixtureState.Calls -join ',') -cne 'publish' -or $fixtureState.Draft.draft) {
            throw 'A disputed publication response must stop after one mutation.'
        }
    }
    $fixtureState.CorruptPublishResponse = $null
    $fixtureState.Calls = @()
    Assert-PublishRejected 'newer than the already published v1.2.3'

    git -c user.name=Fixture -c user.email=fixture@example.invalid -c commit.gpgsign=false commit --quiet --allow-empty -m 'Different checkout'
    Assert-Rejected 'v1.2.3' 'match the release inputs'

    $fixtureState.Master = $otherObject
    $fixtureState.Conclusion = 'failure'
    $masterChecks = $fixtureState.MasterChecks
    if ((& $publisher @publishInputs -VerifyExisting) -cne $fixtureUrl -or
        $fixtureState.MasterChecks -ne $masterChecks -or $fixtureState.Calls.Count) {
        throw 'Expected a read-only verification of the archived release after history changed.'
    }
    $archiveInputs = @{
        Tag = 'v1.2.3'; Commit = $fixtureCommit; Repository = $repository
        ExpectedTagObject = $tagObject; PromotionRecordPath = $recordPath; VerifyExisting = $true
    }
    $null = & $verifier @archiveInputs
    $fixtureState.TagMessage = "Fixture`n"
    $null = & $verifier @archiveInputs
    $fixtureState.TagMessage = "Prismestra-Promotion-Draft-SHA256: $('0' * 64)`n"
    Assert-Rejected v1.2.3 'pins a different approved promotion draft' $tagObject $recordPath -VerifyExisting
    $fixtureState.TagMessage = $validAnnotation

    $fixtureState.Draft.draft = $true
    $tagChecks = $fixtureState.TagChecks
    Assert-PublishRejected 'Expected an already published stable release' -VerifyExisting
    if ($fixtureState.TagChecks -ne $tagChecks) { throw 'Archive checks must start with published release state.' }
    $fixtureState.Draft.draft = $false
    $savedAssets = $fixtureState.Draft.assets
    $fixtureState.Draft.assets = @($starter)
    Assert-PublishRejected 'Published release asset does not match the verified candidate' -VerifyExisting
    $fixtureState.Draft.assets = $savedAssets
    $fixtureState.Tag = $otherObject
    Assert-PublishRejected 'live release tag differs' -VerifyExisting
    $fixtureState.Tag = $result.TagObject
    $fixtureState.TagTarget = $otherObject
    Assert-PublishRejected 'does not resolve to the expected commit' -VerifyExisting
    $fixtureState.TagTarget = $fixtureCommit
    $savedBody = $fixtureState.Draft.body
    $fixtureState.Draft.body = $savedBody -replace 'release run 180', 'release run 181'
    Assert-PublishRejected 'does not belong to this verified tag and workflow run' -VerifyExisting
    $fixtureState.Draft.body = $savedBody + ($savedBody -replace 'release run 180', 'release run 181')
    Assert-PublishRejected 'does not belong to this verified tag and workflow run' -VerifyExisting
    $fixtureState.Draft.body = $savedBody
    $fixtureState.Draft.assets[0].digest = 'sha256:' + ('0' * 64)
    Assert-PublishRejected 'Published release asset does not match the verified candidate' -VerifyExisting
    Write-Output 'Release tag verification passed.'
} finally {
    Pop-Location
    $resolved = (Resolve-Path -LiteralPath $fixture).Path
    if ($resolved -ceq $fixture) { Remove-Item -LiteralPath $resolved -Recurse -Force }
}
