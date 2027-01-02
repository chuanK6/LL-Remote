# Embedded in LLRemote.exe. The main process only sends INSTALL after the final session check.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3
$llUpdateKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\LL远程'

function Get-LLUpdateDigest($Stream) {
    $sha = [Security.Cryptography.SHA256]::Create()
    try { [BitConverter]::ToString($sha.ComputeHash($Stream)).Replace('-', '').ToLowerInvariant() }
    finally { $sha.Dispose() }
}

function Assert-LLUpdateInstall([string]$Exe, [string]$Version) {
    $root = [IO.Path]::GetDirectoryName($Exe)
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($llUpdateKey)
    if (-not $key) { throw 'registration' }
    try {
        if ($key.GetValue('LLProduct') -ne 'cn.llremote.desktop' -or $key.GetValue('InstallLocation') -ne $root -or
            $key.GetValue('DisplayVersion') -ne $Version -or [IO.Path]::GetFileName($Exe) -ne 'LLRemote.exe' -or
            [IO.File]::Exists([IO.Path]::Combine($root, 'portable.flag'))) { throw 'registration' }
        $index = [IO.Path]::Combine($root, 'install-files.json')
        $stream = [IO.File]::OpenRead($index)
        try {
            if ((Get-LLUpdateDigest $stream) -ne $key.GetValue('InventoryHash')) { throw 'inventory' }
            $inventory = [IO.File]::ReadAllText($index) | ConvertFrom-Json
            $main = @($inventory.files | Where-Object { $_.path -eq 'LLRemote.exe' })
            if ($inventory.product -ne 'cn.llremote.desktop' -or $inventory.version -ne $Version -or $main.Count -ne 1) { throw 'inventory' }
            $program = [IO.File]::OpenRead($Exe)
            try {
                if ((Get-LLUpdateDigest $program) -ne $main[0].sha256) { throw 'program' }
            } finally { $program.Dispose() }
        } finally { $stream.Dispose() }
    } finally { $key.Dispose() }
}

function Invoke-LLUpdateInstall([string]$Setup, [string]$Exe, [string]$From, [string]$To) {
    Assert-LLUpdateInstall $Exe $From
    $root = [IO.Path]::GetDirectoryName($Exe)
    $start = [Diagnostics.ProcessStartInfo]::new($Setup, '/LLUPDATE /NS /D=' + $root)
    $start.UseShellExecute = $false
    $installer = [Diagnostics.Process]::Start($start)
    try {
        if (-not $installer.WaitForExit(600000)) { throw 'timeout' }
        if ($installer.ExitCode -ne 0) { throw 'installer' }
    } finally { $installer.Dispose() }
    # Hold the new image read-only across verification and launch.
    $lock = [IO.File]::OpenRead($Exe)
    try {
        Assert-LLUpdateInstall $Exe $To
        foreach ($name in 'PARENT','EXE','FROM','TO','SETUP','SHA256') {
            [Environment]::SetEnvironmentVariable("LL_UPDATE_$name", $null)
        }
        $launch = [Diagnostics.ProcessStartInfo]::new($Exe)
        $launch.WorkingDirectory = $root
        $launch.UseShellExecute = $true
        [void][Diagnostics.Process]::Start($launch)
    } finally { $lock.Dispose() }
}

if ($MyInvocation.InvocationName -eq '.') { return }
$committed = $false
$setup = $env:LL_UPDATE_SETUP
$exe = $env:LL_UPDATE_EXE
$from = $env:LL_UPDATE_FROM
$to = $env:LL_UPDATE_TO
$handle = $null
if ([IO.Path]::GetFileName($setup) -cnotmatch '^LLRemote-Update-[a-zA-Z0-9]+\.exe$' -or
    [IO.Path]::GetDirectoryName($setup) -ne [IO.Path]::GetTempPath().TrimEnd('\')) { exit 1 }
try {
    $parent = [Diagnostics.Process]::GetProcessById([int]$env:LL_UPDATE_PARENT)
    [void]$parent.Handle
    if ($parent.MainModule.FileName -ne $exe -or [version]$from -ge [version]$to) { throw 'parent' }
    Assert-LLUpdateInstall $exe $from
    # Never execute a file that changed after the Rust download. Keep this handle until setup exits.
    $handle = [IO.File]::OpenRead($setup)
    if ((Get-LLUpdateDigest $handle) -ne $env:LL_UPDATE_SHA256) { throw 'checksum' }
    [Console]::WriteLine('READY')
    if ([Console]::ReadLine() -ne 'INSTALL') { return }
    $committed = $true
    if (-not $parent.WaitForExit(60000)) { throw 'busy' }
    Invoke-LLUpdateInstall $setup $exe $from $to
} catch {
    if ($committed) {
        Add-Type -AssemblyName System.Windows.Forms
        $message = '升级或自动启动未完成。请检查安装程序提示，从开始菜单打开 LL远程核对版本，必要时从 GitHub 发布页手动升级。'
        [void][Windows.Forms.MessageBox]::Show($message, 'LL远程更新', 'OK', 'Warning')
    }
    exit 1
} finally {
    if ($handle) { $handle.Dispose() }
    try { [IO.File]::Delete($setup) } catch { }
}
