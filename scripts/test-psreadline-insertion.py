"""Run from the checkout on Unix with pwsh and pexpect. Uses a disposable home."""
import os
import tempfile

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
