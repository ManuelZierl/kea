# Only for disposable hosted Windows runners: exercise the actual NSIS payload.
param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][string]$Version
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:KEA_RUNNER_TYPE -ne 'github-hosted') {
    throw 'Requires a disposable GitHub-hosted runner'
}
$install = Join-Path $env:LOCALAPPDATA 'Programs\Kea'
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'Kea'
$appKey = 'HKCU:\Software\Kea'
$entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Kea'
$paths = @($install, $menu, $appKey, $entry)
foreach ($path in $paths) {
    if (Test-Path -LiteralPath $path) { throw "Existing Kea state: $path" }
}

function Invoke-Silent([string]$File) {
    $process = Start-Process -FilePath $File -ArgumentList '/S' -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "$File exited with $($process.ExitCode)" }
}

Invoke-Silent $Installer
$registration = Get-ItemProperty -LiteralPath $entry
if ($registration.DisplayVersion -ne $Version -or $registration.InstallLocation -ne $install -or
    (Get-ItemPropertyValue -LiteralPath $appKey -Name InstallDir) -ne $install) {
    throw 'Incorrect current-user registration'
}
$shortcut = Join-Path $menu 'Kea.lnk'
$shell = New-Object -ComObject WScript.Shell
if ($shell.CreateShortcut($shortcut).TargetPath -ne (Join-Path $install 'kea.exe')) {
    throw 'Unexpected Start menu shortcut target'
}
$files = @{
    'kea.exe' = 'target/release/kea.exe'
    'LICENSE' = 'LICENSE'
    'licenses/gpui-LICENSE-APACHE' = 'vendor/gpui/LICENSE-APACHE'
    'licenses/gpui-patches.md' = 'vendor/gpui/README.kea.md'
    'licenses/gpui-component-LICENSE-APACHE' = 'vendor/gpui-component/LICENSE-APACHE'
    'licenses/gpui-component-patches.md' = 'vendor/gpui-component/README.kea.md'
}
foreach ($file in $files.Keys) {
    if ((Get-FileHash (Join-Path $install $file)).Hash -ne (Get-FileHash $files[$file]).Hash) {
        throw "Installed content mismatch: $file"
    }
}
Get-FileHash $Installer | Format-List
Invoke-Silent (Join-Path $install 'Uninstall.exe')
foreach ($path in $paths) {
    if (Test-Path -LiteralPath $path) { throw "Uninstall left behind: $path" }
}
Write-Host "Verified installation, registration, shortcut, payload and removal of Kea $Version"
