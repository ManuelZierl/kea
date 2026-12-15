"""Run from the checkout on Unix with pwsh and pexpect. Uses a disposable home."""
import json
import os
import tempfile
from pathlib import Path

import pexpect

SETUP = r"""
$ErrorActionPreference = 'Stop'
Import-Module PSReadLine
. ./crates/kea-app/src/shell/native-multiline.ps1
Set-PSReadLineOption -PredictionSource None -HistorySaveStyle SaveNothing
# This binding belongs exclusively to the disposable test shell.
Set-PSReadLineKeyHandler -Chord Ctrl+g -ScriptBlock {
    try {
        Invoke-KeaMultilineInsertion -Text "Write-Output 'first'`n1..3 | ForEach-Object { Write-Output (`$_ * 7) }"
    } catch { [Console]::WriteLine("DENIED " + $_.Exception.Message) }
}
function global:prompt { 'READY> ' }
"""


def wait(child, pattern):
    # Answer the console's cursor position query on the synthetic PTY.
    while child.expect_exact([pattern, "\x1b[6n"], timeout=10) == 1:
        child.send("\x1b[1;1R")


with tempfile.TemporaryDirectory() as home:
    env = dict(HOME=home, PATH=os.environ["PATH"], TERM="xterm-256color", LANG="C.UTF-8")
    shell = pexpect.spawn("pwsh", ["-NoLogo", "-NoExit", "-Command", SETUP],
                          env=env, encoding="utf8")
    try:
        wait(shell, "READY> ")
        shell.sendcontrol("g")
        wait(shell, "first\r\n7\r\n14\r\n21\r\n")
        wait(shell, "READY> ")
        if "first\r\n7" in shell.before:
            raise AssertionError("duplicate acceptance")
        shell.send("x")
        shell.sendcontrol("g")
        wait(shell, "DENIED The input buffer is no longer empty.")
    finally:
        shell.close(force=True)

    # Exercise the production handler, including its offer, nonce and exact
    # PSConsoleHostReadLine return, without relying on prompt text for delivery.
    handler = Path("crates/kea-app/src/shell/native-handler.ps1").read_text()
    prelude = r"""
Import-Module PSReadLine
Set-PSReadLineOption -PredictionSource None -HistorySaveStyle SaveNothing
. ./crates/kea-app/src/shell/native-multiline.ps1
$global:__kea_token='fixture'
$global:__kea_saved_readline=$function:PSConsoleHostReadLine
function global:PSConsoleHostReadLine { & $global:__kea_saved_readline }
"""
    handler = handler.replace("@INBOX@", home)
    setup = prelude + handler
    shell = pexpect.spawn("pwsh", ["-NoLogo", "-NoExit", "-Command", setup],
                          env=env, encoding="utf8")
    try:
        prefix = "\x1b]779;kea;fixture;native;1;local;"
        wait(shell, prefix + "ready;")
        shell.expect(r"([a-f0-9]{32})\x07", timeout=5)
        nonce = shell.match.group(1)
        request = Path(home) / nonce
        authored = (
            "# preserve comments and blank lines\n$message = @'\nfirst α\nsecond 🦜\n'@\n\n"
            "if ($message) { Write-Output $message }")
        request.write_text(authored, encoding="utf8")
        shell.send("\x1b[24~")
        wait(shell, prefix + "accepted;" + nonce + "\x07")
        wait(shell, "first α\r\nsecond 🦜\r\n")
        assert not request.exists()
        # Inspect both in-memory histories, without enabling disk history.
        wait(shell, prefix + "ready;")
        shell.send(
            "$h = @(Get-History); "
            "$p = @([Microsoft.PowerShell.PSConsoleReadLine]::GetHistoryItems()); "
            '[IO.File]::WriteAllText("$HOME/result.json", (ConvertTo-Json -InputObject '
            "@{engine=@($h.CommandLine); native=@($p.CommandLine)})); "
            "Write-Output ('DONE'+'CHECK')\r")
        wait(shell, "DONECHECK\r\n")
        history = json.loads((Path(home) / "result.json").read_text(encoding="utf8"))
        for kind in ("engine", "native"):
            assert history[kind].count(authored) == 1, kind
        wait(shell, prefix + "ready;")
        shell.expect(r"([a-f0-9]{32})\x07", timeout=5)
        new_nonce = shell.match.group(1)
        assert nonce != new_nonce
        (Path(home) / new_nonce).write_text("if (\n", encoding="utf8")
        shell.send("\x1b[24~")
        wait(shell, prefix + "rejected;" + new_nonce + "\x07")
    finally:
        shell.close(force=True)

    occupied = prelude + (
        "Set-PSReadLineKeyHandler -Chord F12 -BriefDescription Existing "
        "-ScriptBlock { [Console]::WriteLine('PROFILE_BINDING_RAN') }\n"
        "function global:prompt { 'BOUND> ' }\n") + handler
    shell = pexpect.spawn("pwsh", ["-NoLogo", "-NoExit", "-Command", occupied],
                          env=env, encoding="utf8")
    try:
        wait(shell, "BOUND> ")
        shell.send("\x1b[24~")
        wait(shell, "PROFILE_BINDING_RAN")
        assert prefix not in shell.before
    finally:
        shell.close(force=True)
