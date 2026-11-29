[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
    [Parameter(Mandatory)][string]$Repository,
    [ValidatePattern('^[0-9a-f]{40}$')][string]$ExpectedTagObject,
    [string]$PromotionRecordPath,
    [switch]$VerifyExisting
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot promotion_tag_binding.ps1)
if ($Tag -cnotmatch '^v(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})$' -or
    @($Matches[1], $Matches[2], $Matches[3]).Where({ [int]$_ -gt 65535 }).Count) {
    throw 'Expected a stable vMAJOR.MINOR.PATCH tag that fits the Windows version fields.'
}
$version = "$($Tag.Substring(1)).0"
$ref = "refs/tags/$Tag"
if ($VerifyExisting) {
    if (!$ExpectedTagObject) { throw 'Verification of a published release requires the original tag object.' }
    $data = gh api --hostname github.com "repos/$Repository/releases/tags/$Tag"
    if ($LASTEXITCODE -ne 0) { throw 'Could not load the published stable release.' }
    $published = $data | ConvertFrom-Json
    if ([string]$published.id -cnotmatch '^[1-9][0-9]*$' -or $published.tag_name -cne $Tag -or
        $published.draft -ne $false -or $published.prerelease -ne $false) {
        throw 'Expected an already published stable release for this tag.'
    }
    $tagObject = $ExpectedTagObject
}
else {
    $type = git cat-file -t $ref
    if ($LASTEXITCODE -ne 0 -or $type -cne 'tag') { throw 'The release requires an annotated tag.' }
    $tagObject, $tagCommit, $head = git rev-parse $ref "${ref}^{commit}" HEAD
    if ($LASTEXITCODE -ne 0 -or $tagCommit -cne $Commit -or $head -cne $Commit -or
        ($ExpectedTagObject -and $tagObject -cne $ExpectedTagObject)) {
        throw 'The checked-out commit and tag must match the release inputs.'
    }
}
function Confirm-LiveTag {
    $remoteTagObject = gh api --hostname github.com "repos/$Repository/git/ref/tags/$Tag" --jq .object.sha
    if ($LASTEXITCODE -ne 0 -or $remoteTagObject -cne $tagObject) {
        throw 'The live release tag differs from the expected tag object.'
    }
}
function Get-LiveTagAnnotation([string]$ObjectId) {
    $data = gh api --hostname github.com "repos/$Repository/git/tags/$ObjectId"
    if ($LASTEXITCODE -ne 0) { throw 'Could not load the live annotated tag object.' }
    $annotation = $data | ConvertFrom-Json
    if ($annotation.sha -cne $ObjectId) { throw 'The live annotated tag object differs from the expected tag.' }
    $annotation
}
function Confirm-PromotionDraft($Annotation, [switch]$AllowLegacy) {
    if (!$PromotionRecordPath) { return }
    $pin = Get-PromotionDraftPinFromTagMessage $Annotation.message -AllowLegacy:$AllowLegacy
    if (!$pin) { return }

    $item = Get-Item -LiteralPath $PromotionRecordPath -Force
    if ($item -isnot [IO.FileInfo] -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $item.Length -gt 48KB) {
        throw 'Expected the sealed promotion record as a regular file of at most 48 KB.'
    }
    $utf8 = [Text.UTF8Encoding]::new($false, $true)
    $recordText = $utf8.GetString([IO.File]::ReadAllBytes($item.FullName))
    $draft = Get-SealedPromotionDraft $recordText $tagObject
    $actual = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($utf8.GetBytes($draft))).ToLowerInvariant()
    if ($pin -cne $actual) { throw 'The annotated tag pins a different approved promotion draft.' }
    if (!$Annotation.tagger.date) { throw 'The live annotated tag is missing its tagger date.' }
    $approved = ($draft | ConvertFrom-Json -AsHashtable).approved_at
    Confirm-PromotionTagChronology ([datetimeoffset]$approved) (([datetimeoffset]$Annotation.tagger.date).ToUnixTimeSeconds())
}
if ($VerifyExisting) {
    Confirm-LiveTag
    # Peel nested annotated tags just as the strict path does with git rev-parse.
    $objectId = $tagObject
    for ($depth = 0; $depth -lt 8; $depth++) {
        $annotation = Get-LiveTagAnnotation $objectId
        if ($depth -eq 0) { Confirm-PromotionDraft $annotation -AllowLegacy }
        if ($annotation.object.sha -cnotmatch '^[0-9a-f]{40}$') { break }
        if ($annotation.object.type -ceq 'commit' -and $annotation.object.sha -ceq $Commit) {
            return [pscustomobject]@{ Version = $version; TagObject = $tagObject; PublishedReleaseId = [string]$published.id }
        }
        if ($annotation.object.type -cne 'tag') { break }
        $objectId = $annotation.object.sha
    }
    throw 'The published release tag does not resolve to the expected commit.'
}
$masterCommit = gh api --hostname github.com "repos/$Repository/git/ref/heads/master" --jq .object.sha
if ($LASTEXITCODE -ne 0 -or $masterCommit -cnotmatch '^[0-9a-f]{40}$') {
    throw 'Could not verify the live master ref.'
}
if ($masterCommit -cne $Commit) {
    $comparison = gh api --hostname github.com --method GET "repos/$Repository/compare/$Commit...$masterCommit" -F per_page=1 `
        --jq "if .merge_base_commit.sha == `"$Commit`" then .status else `"wrong-base`" end"
    if ($LASTEXITCODE -ne 0 -or $comparison -cne 'ahead') {
        throw 'The release commit must be reachable from master.'
    }
}

$masterCheck = gh api --hostname github.com --method GET "repos/$Repository/actions/workflows/windows.yml/runs" `
    -f branch=master -f event=push -f "head_sha=$Commit" -F per_page=1 `
    --jq '.workflow_runs[0].conclusion'
if ($LASTEXITCODE -ne 0 -or $masterCheck -cne 'success') {
    throw 'The exact release commit must have successful Windows CI on a master push.'
}

$publishedTags = gh api --hostname github.com --paginate --method GET "repos/$Repository/releases" -F per_page=100 `
    --jq '.[] | select(.draft == false and .prerelease == false) | .tag_name'
if ($LASTEXITCODE -ne 0) { throw 'Could not read the public release versions.' }
$candidateVersion = [version]$Tag.Substring(1)
foreach ($publishedTag in $publishedTags) {
    if ($publishedTag -cmatch '^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$' -and
        $candidateVersion -le [version]$publishedTag.Substring(1)) {
        throw "The release version must be newer than the already published $publishedTag."
    }
}

Confirm-LiveTag
if ($PromotionRecordPath) { Confirm-PromotionDraft (Get-LiveTagAnnotation $tagObject) }
[pscustomobject]@{ Version = $version; TagObject = $tagObject; MasterCommit = $masterCommit }
