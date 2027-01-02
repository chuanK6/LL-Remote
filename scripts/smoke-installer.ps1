param([string]$Installer, [switch]$Launch, [switch]$TestCopy, [switch]$FilesOnly, [switch]$FromOriginal)
$ErrorActionPreference = 'Stop'
$workspace = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$version = (Get-Content -LiteralPath (Join-Path $workspace 'package.json') -Raw -Encoding UTF8 | ConvertFrom-Json).version
$work = Join-Path $workspace '.work'
if (-not $Installer) {
    $name = "LLRemote-Setup-x64-$version.exe"
    $Installer = Join-Path $work "package-current\$name"
    if (-not (Test-Path -LiteralPath $Installer)) { $Installer = Join-Path $workspace "release\$name" }
}
$setup = (Get-Item -LiteralPath $Installer -Force).FullName
if ((Get-Item -LiteralPath $setup).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Refusing a linked installer.' }
$releaseName = [IO.Path]::GetFileNameWithoutExtension($setup)
if ($releaseName -notmatch ('^LLRemote-Setup-x64-' + [regex]::Escape($version) + '(-v[1-9][0-9]*)?$')) { throw 'Installer does not match the project release.' }
$sources = Join-Path ([IO.Path]::GetDirectoryName($setup)) ($releaseName.Replace('LLRemote-Setup-x64-', 'LLRemote-Sources-') + '.zip')
$hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
if ($FromOriginal) {
    $originalName = "LLRemote-Setup-x64-$version.exe"
    $original = Join-Path $workspace "release\original-$version\$originalName"
    $receipt = Get-Content -LiteralPath (Join-Path $workspace "docs\releases\$version-publication.json") -Raw -Encoding UTF8 | ConvertFrom-Json
    $expected = @($receipt.assets | Where-Object { $_.name -eq $originalName })
    if ($expected.Count -ne 1 -or $expected[0].sha256 -eq $hash -or
        (Get-Item -LiteralPath $original -Force).Attributes -band [IO.FileAttributes]::ReparsePoint -or
        (Get-FileHash -LiteralPath $original -Algorithm SHA256).Hash -ne $expected[0].sha256) { throw 'Original setup does not match the first release.' }
}
if ([IO.File]::ReadAllText($setup + '.sha256.txt').Trim() -ne "$hash  $([IO.Path]::GetFileName($setup))") { throw 'Installer checksum mismatch.' }
$target = Join-Path $work ('安装 测试 & ' + [guid]::NewGuid().ToString('N'))
$executable = Join-Path $target 'LLRemote.exe'
$uninstall = Join-Path $target 'uninstall.exe'
$userFile = Join-Path $target '保留文件.txt'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\LL远程'
$desktop = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'LL远程.lnk'
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'LL远程.lnk'
if ($FilesOnly -and ($Launch -or $TestCopy)) { throw 'FilesOnly must not launch LLRemote.' }
$skipLinks = $FilesOnly -or (Test-Path -LiteralPath $desktop) -or (Test-Path -LiteralPath $menu)
$arguments = if ($skipLinks) { "/S /NS /D=$target" } else { "/S /D=$target" }
if ((Get-Item -LiteralPath $work -Force).Attributes -band [IO.FileAttributes]::ReparsePoint -or (Test-Path -LiteralPath $target)) { throw 'Unsafe test directory.' }
# The files-only path uses a new random target, no shortcuts and no application
# launch. A running portable copy is independent of that temporary registration.
if ((Test-Path -LiteralPath $uninstallKey) -or (-not $FilesOnly -and (Get-Process -Name LLRemote -ErrorAction SilentlyContinue))) { throw 'Refusing to replace an existing or running LL installation.' }
if ($Launch -and -not [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'The optional native launch requires an elevated console.' }
# Missing WebView2 is an interactive installation scenario. Do not install a runtime as a test side effect.
$webview = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
if (-not (Test-Path -LiteralPath "HKLM:\Software\WOW6432Node\$webview") -and -not (Test-Path -LiteralPath "HKCU:\Software\$webview")) { throw 'System WebView2 is required for this smoke test.' }

function Get-LLStartupSnapshot {
    $name = 'LLRemote-' + [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $service = New-Object -ComObject Schedule.Service
    $service.Connect()
    $task = $service.GetFolder('\').GetTasks(1) | Where-Object { $_.Name -eq $name } | Select-Object -First 1
    $run = [Microsoft.Win32.Registry]::GetValue('HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run', 'LLRemote', '')
    return [string]$task.Xml + '|' + [string]$run
}
function Invoke-LLSetup([int]$Expected, [string]$Package = $setup) {
    $process = Start-Process -FilePath $Package -ArgumentList $arguments -PassThru -WindowStyle Hidden
    if (-not $process.WaitForExit(240000)) { throw 'Installer timed out.' }
    if ($process.ExitCode -ne $Expected) { throw "Unexpected installer exit code $($process.ExitCode), expected $Expected." }
}
function Confirm-LLInstall {
    $entry = Get-ItemProperty -LiteralPath $uninstallKey
    if ($entry.InstallLocation -ne $target -or $entry.LLProduct -ne 'cn.llremote.desktop' -or $entry.DisplayVersion -ne $version -or
        $entry.UninstallString -ne ('"' + $uninstall + '"') -or (Get-FileHash -LiteralPath $uninstall -Algorithm SHA256).Hash -ne $entry.UninstallerHash) { throw 'Unverified installation registration.' }
    if ((Get-Item -LiteralPath $target -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Install directory was replaced.' }
    if (-not $skipLinks) {
        $shell = New-Object -ComObject WScript.Shell
        foreach ($link in @($menu,$desktop)) {
            if (-not [IO.File]::Exists($link) -or $shell.CreateShortcut($link).TargetPath -ne $executable) { throw 'Invalid shortcut.' }
        }
    }
}

$startupBefore = Get-LLStartupSnapshot
$serviceBefore = (Get-Service -Name SunshineService -ErrorAction SilentlyContinue).Status
try {
    # First reject a portable target and then a non-empty folder.
    [void][IO.Directory]::CreateDirectory($target)
    [IO.File]::WriteAllText($userFile, 'fixture')
    $flag = Join-Path $target 'portable.flag'
    [IO.File]::WriteAllText($flag, 'fixture')
    Invoke-LLSetup 12
    [IO.File]::Delete($flag)
    Invoke-LLSetup 15
    if ([IO.File]::ReadAllText($userFile) -ne 'fixture') { throw 'Nonempty directory was modified.' }
    [IO.File]::Delete($userFile)

    if ($FromOriginal) {
        Invoke-LLSetup 0 $original
        Confirm-LLInstall
        $previous = (Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash
        [IO.File]::WriteAllText($userFile, 'fixture')
    }
    Invoke-LLSetup 0
    Confirm-LLInstall
    if ($FromOriginal -and ((Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash -eq $previous -or
        [IO.File]::ReadAllText($userFile) -ne 'fixture')) { throw 'Same-version upgrade failed.' }
    # The clean distribution check requires an exact inventory. Recreate the fixture for the next upgrade below.
    if ($FromOriginal) { [IO.File]::Delete($userFile) }
    $result = & python (Join-Path $PSScriptRoot 'verify-bundle.py') $target --reference $workspace --kind installed --require-clean-data --sources $sources
    if ($LASTEXITCODE -ne 0) { throw 'Installed file inventory or dependencies did not match.' }
    $verified = $result | ConvertFrom-Json
    if ($Launch) {
        & node (Join-Path $PSScriptRoot 'smoke-packaged.mjs') $executable --installed
        if ($LASTEXITCODE -ne 0) { throw 'Installed release launch verification failed.' }
    }
    if ($TestCopy) {
        & node (Join-Path $PSScriptRoot 'smoke-system-webview2.mjs') $target --as-invoker
        if ($LASTEXITCODE -ne 0) { throw 'Isolated installed application verification failed.' }
    }
    [IO.File]::WriteAllText($userFile, 'fixture')
    $lock = [IO.File]::Open($executable, 'Open', 'Read', 'None')
    try { Invoke-LLSetup 16 } finally { $lock.Dispose() }
    Invoke-LLSetup 0
    Confirm-LLInstall
    if ([IO.File]::ReadAllText($userFile) -ne 'fixture') { throw 'Upgrade changed a personal file.' }
} finally {
    if (Test-Path -LiteralPath $uninstallKey) {
        $entry = Get-ItemProperty -LiteralPath $uninstallKey
        if ($entry.InstallLocation -ne $target -or $entry.LLProduct -ne 'cn.llremote.desktop' -or
            (Get-FileHash -LiteralPath $uninstall -Algorithm SHA256).Hash -ne $entry.UninstallerHash) { throw 'Refusing to uninstall an unrelated application.' }
        $process = Start-Process -FilePath $uninstall -ArgumentList '/S' -WindowStyle Hidden -PassThru -Wait
        $deadline = [datetime]::UtcNow.AddSeconds(45)
        while (((Test-Path -LiteralPath $uninstallKey) -or (Test-Path -LiteralPath $executable)) -and [datetime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 200 }
        if ($process.ExitCode -ne 0 -or (Test-Path -LiteralPath $uninstallKey) -or (Test-Path -LiteralPath $executable)) { throw 'Uninstallation did not complete.' }
    }
}
if ((Get-LLStartupSnapshot) -ne $startupBefore) { throw 'LL startup configuration changed.' }
if ((Get-Service -Name SunshineService -ErrorAction SilentlyContinue).Status -ne $serviceBefore) { throw 'External Sunshine service state changed.' }
if (-not $skipLinks -and ((Test-Path -LiteralPath $menu) -or (Test-Path -LiteralPath $desktop))) { throw 'Test shortcuts remained.' }
if ([IO.File]::ReadAllText($userFile) -ne 'fixture') { throw 'Uninstall did not preserve the unowned file.' }
[IO.File]::Delete($userFile)
[IO.Directory]::Delete($target, $false)
$evidence = [ordered]@{
    version=$version; installerSha256=$hash; installAndUninstall=$true; upgradeInPlace=$true; upgradedFromOriginal=[bool]$FromOriginal
    nonEmptyAndPortableRejected=$true; lockedExecutableRejected=$true; extraFilePreserved=$true
    shortcutsTested=(-not $skipLinks); startupUnchanged=$true; externalSunshineServiceUnchanged=$true
    spacesAndChinese=$true; mainProgramLaunched=[bool]$Launch; isolatedTestCopyLaunched=[bool]$TestCopy; installedFiles=$verified
}
$report = $evidence | ConvertTo-Json -Depth 8
$reportName = 'installer-' + $version + '-' + $hash.Substring(0,12) + '-' + [guid]::NewGuid().ToString('N') + '.json'
[IO.File]::WriteAllText((Join-Path $work $reportName), $report, [Text.UTF8Encoding]::new($false))
$report
