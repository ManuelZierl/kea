# Installed only by an opted-in local process, after the user's profile.
if ($global:__kea_saved_readline -and (Get-Module PSReadLine | Where-Object Version -ge ([version]'2.2.0'))) {
    try {
        if (Get-PSReadLineKeyHandler -Chord F12 -ErrorAction Stop) { return }
        $global:__kea_inbox = '@INBOX@'
        Set-PSReadLineKeyHandler -Chord F12 -BriefDescription KeaInsert -ErrorAction Stop -ScriptBlock {
            $nonce = $global:__kea_nonce
            if (-not $nonce) { return }
            $path = [IO.Path]::Combine($global:__kea_inbox, $nonce)
            if (-not [IO.File]::Exists($path)) { return }
            $global:__kea_nonce = $null
            try {
                $file = [IO.FileInfo]::new($path)
                if ($file.Length -gt 65536 -or $file.LastWriteTimeUtc -lt [DateTime]::UtcNow.AddSeconds(-5)) {
                    throw 'Expired or oversized request.'
                }
                $text = [IO.File]::ReadAllText($path, [Text.UTF8Encoding]::new($false, $true))
                [IO.File]::Delete($path)
                Invoke-KeaMultilineInsertion -Text $text
                $global:__kea_inserted = $text
            } catch {
                [Console]::Write("$([char]27)]779;kea;${global:__kea_token};native;1;local;rejected;$nonce$([char]7)")
            }
        }
        $global:__kea_native_readline = $global:__kea_saved_readline
        $global:__kea_saved_readline = {
            $global:__kea_inserted = $null
            $nonce = [guid]::NewGuid().ToString('N')
            $global:__kea_nonce = $nonce
            if ((Get-PSReadLineKeyHandler -Chord F12 -ErrorAction SilentlyContinue).Function -eq 'KeaInsert') {
                [Console]::Write("$([char]27)]779;kea;${global:__kea_token};native;1;local;ready;$nonce$([char]7)")
            }
            try {
                $line = & $global:__kea_native_readline
                if ($null -ne $global:__kea_inserted -and [string]::Equals($line, $global:__kea_inserted, [StringComparison]::Ordinal)) {
                    [Console]::Write("$([char]27)]779;kea;${global:__kea_token};native;1;local;accepted;$nonce$([char]7)")
                }
                $line
            } finally {
                $global:__kea_nonce = $null
                $global:__kea_inserted = $null
            }
        }
    } catch { Write-Warning 'Kea native multiline insertion is unavailable.' }
}
