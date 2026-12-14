# Receiver-side primitive for an already authorized, one-shot PSReadLine handler.
# Loading this file installs no bindings and advertises no capability.
function Invoke-KeaMultilineInsertion {
    param([string] $Text)
    if (-not $Text.Contains("`n") -or $Text.Contains("`r") -or
        $Text -match '[\x00-\x08\x0b-\x1f\x7f-\x9f]' -or
        [Text.Encoding]::UTF8.GetByteCount($Text) -gt 65536) {
        throw 'Unsupported multiline input.'
    }
    $tokens = $null
    $errors = $null
    $null = [Management.Automation.Language.Parser]::ParseInput($Text, [ref]$tokens, [ref]$errors)
    if ($errors.Count) { throw 'Input must be a complete PowerShell statement.' }

    $line = ''
    $cursor = 0
    [Microsoft.PowerShell.PSConsoleReadLine]::GetBufferState([ref]$line, [ref]$cursor)
    if ($line.Length -or $cursor) { throw 'The input buffer is no longer empty.' }
    [Microsoft.PowerShell.PSConsoleReadLine]::Insert($Text)
    [Microsoft.PowerShell.PSConsoleReadLine]::GetBufferState([ref]$line, [ref]$cursor)
    if (-not [string]::Equals($line, $Text, [StringComparison]::Ordinal) -or $cursor -ne $Text.Length) {
        throw 'Input changed during insertion. Inspect the buffer before continuing.'
    }
    [Microsoft.PowerShell.PSConsoleReadLine]::AcceptLine()
}
