function Get-PromotionDraftPinFromTagMessage([string]$Message, [switch]$AllowLegacy) {
    # A signed tag may append a signature after the annotation.
    $annotation = ($Message -split '(?m)^-----BEGIN (?:PGP|SSH) SIGNATURE-----\r?$', 2)[0]
    $pins = [regex]::Matches($annotation, '(?im)^[ \t]*Prismestra-Promotion-Draft-SHA256\b[^\r\n]*')
    if ($pins.Count -eq 0 -and $AllowLegacy) { return }
    if ($pins.Count -ne 1 -or $pins[0].Value -cnotmatch '\APrismestra-Promotion-Draft-SHA256: ([0-9a-f]{64})\z') {
        throw 'The annotated tag must contain one exact Prismestra-Promotion-Draft-SHA256 pin.'
    }
    $Matches[1]
}

function Get-SealedPromotionDraft([string]$Record, [string]$TagObject) {
    # Sealing appends one member to the exact compact approved draft.
    $suffix = ',"tag_object":"' + $TagObject + '"}'
    if (!$Record.EndsWith($suffix, [StringComparison]::Ordinal)) {
        throw 'The sealed promotion record must retain the exact approved draft and tag suffix.'
    }
    $Record.Substring(0, $Record.Length - $suffix.Length) + '}'
}

function Confirm-PromotionTagChronology([datetimeoffset]$ApprovedAt, [long]$TaggerUnixTime) {
    if ($TaggerUnixTime -lt $ApprovedAt.ToUnixTimeSeconds()) {
        throw 'The release tag predates the approved promotion draft.'
    }
}
