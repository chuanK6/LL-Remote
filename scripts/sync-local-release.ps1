param([Parameter(Mandatory = $true)][string]$Stage, [ValidatePattern('^v[1-9][0-9]*$')][string]$TrialSuffix)
$ErrorActionPreference = 'Stop'
$taskWorkspace = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$taskVersion = (Get-Content -LiteralPath (Join-Path $taskWorkspace 'package.json') -Raw -Encoding UTF8 | ConvertFrom-Json).version
$taskDeliveryVersion = $taskVersion + $(if ($TrialSuffix) { '-' + $TrialSuffix })
$taskExpectedStage = Join-Path $taskWorkspace ('.work\package-current\LLRemote-Portable-x64-' + $taskDeliveryVersion)
$taskSource = [System.IO.Path]::GetFullPath((Join-Path $taskWorkspace $Stage))
if ($taskSource -ne $taskExpectedStage) { throw 'Sync only the current clean package staging directory.' }
$taskTarget = Join-Path $taskWorkspace ('release\LLRemote-Portable-x64-' + $taskDeliveryVersion)
$taskReleaseRoot = Join-Path $taskWorkspace 'release'
if ((Get-Item -LiteralPath $taskReleaseRoot -Force).Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw 'Release root must not be a link.' }
if ($TrialSuffix -and -not (Test-Path -LiteralPath $taskTarget)) { New-Item -ItemType Directory -Path $taskTarget | Out-Null }
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class LLReleaseProcessPath {
    [DllImport("kernel32.dll", SetLastError=true)] static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern bool QueryFullProcessImageName(IntPtr process, uint flags, StringBuilder name, ref uint size);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr process);
    public static string Read(uint pid) {
        var handle = OpenProcess(0x1000, false, pid);
        if (handle == IntPtr.Zero) return null;
        try { var name = new StringBuilder(32768); uint size = 32768; return QueryFullProcessImageName(handle, 0, name, ref size) ? name.ToString() : null; }
        finally { CloseHandle(handle); }
    }
}
'@
foreach ($taskPath in @($taskSource, $taskTarget)) {
    if (-not (Test-Path -LiteralPath $taskPath -PathType Container)) { throw "Expected existing directory: $taskPath" }
    if ((Get-Item -LiteralPath $taskPath -Force).Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw 'Sync directories must not be links.' }
    foreach ($taskItem in Get-ChildItem -LiteralPath $taskPath -Recurse -Force) {
        if ($taskItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw "Refuse a linked file or directory: $($taskItem.FullName)" }
    }
}
foreach ($taskProcess in Get-CimInstance Win32_Process) {
    $taskImage = $taskProcess.ExecutablePath
    if (-not $taskImage) { $taskImage = [LLReleaseProcessPath]::Read($taskProcess.ProcessId) }
    if ($taskImage -and $taskImage.StartsWith($taskTarget + '\', [System.StringComparison]::OrdinalIgnoreCase)) { throw 'Exit the release application before replacing its program files.' }
}
if (@(Get-ChildItem -LiteralPath (Join-Path $taskSource 'Data') -File -Recurse -Force).Count) { throw 'Staging Data must be empty.' }
$taskFiles = @(Get-ChildItem -LiteralPath $taskSource -File -Recurse -Force)
$taskCopyPaths = @{}
foreach ($taskFile in $taskFiles) {
    $taskRelative = $taskFile.FullName.Substring($taskSource.Length + 1)
    if ($taskRelative -match '^(Data|config)(\\|$)' -or $taskFile.Extension -in @('.pem','.key','.p12','.pfx','.ini','.log') -or $taskFile.Name -in @('config','preferences.json','devices.json','sunshine_state.json')) { throw "Unexpected user configuration in clean package: $taskRelative" }
    $taskCopyPaths[$taskRelative] = $true
}
# Preserve every existing local file absent from the clean package, including
# Data, root config, DPAPI credentials, certificates, pairing and native caches.
$taskPreserved = @{}
foreach ($taskFile in Get-ChildItem -LiteralPath $taskTarget -File -Recurse -Force) {
    $taskRelative = $taskFile.FullName.Substring($taskTarget.Length + 1)
    if (-not $taskCopyPaths.ContainsKey($taskRelative)) {
        $taskPreserved[$taskRelative] = (Get-FileHash -LiteralPath $taskFile.FullName -Algorithm SHA256).Hash
    }
}
foreach ($taskFile in $taskFiles) {
    $taskRelative = $taskFile.FullName.Substring($taskSource.Length + 1)
    $taskDestination = Join-Path $taskTarget $taskRelative
    New-Item -ItemType Directory -Path ([System.IO.Path]::GetDirectoryName($taskDestination)) -Force | Out-Null
    Copy-Item -LiteralPath $taskFile.FullName -Destination $taskDestination -Force
}
foreach ($taskRelative in $taskPreserved.Keys) {
    $taskFile = Join-Path $taskTarget $taskRelative
    if (-not (Test-Path -LiteralPath $taskFile -PathType Leaf) -or (Get-FileHash -LiteralPath $taskFile -Algorithm SHA256).Hash -ne $taskPreserved[$taskRelative]) { throw "Preserved file changed: $taskRelative" }
}
foreach ($taskFile in $taskFiles) {
    $taskRelative = $taskFile.FullName.Substring($taskSource.Length + 1)
    if ((Get-FileHash -LiteralPath $taskFile.FullName -Algorithm SHA256).Hash -ne (Get-FileHash -LiteralPath (Join-Path $taskTarget $taskRelative) -Algorithm SHA256).Hash) { throw "Copied file does not match: $taskRelative" }
}
New-Item -ItemType Directory -Path (Join-Path $taskTarget 'Data') -Force | Out-Null
$taskCompanionNames = @(('LLRemote-Sources-' + $taskDeliveryVersion + '.zip'), ('LLRemote-Portable-x64-' + $taskDeliveryVersion + '.zip'))
foreach ($taskCompanionName in $taskCompanionNames) {
    foreach ($taskSuffix in @('', '.sha256.txt')) {
        $taskCompanionSource = Join-Path ([System.IO.Path]::GetDirectoryName($taskSource)) ($taskCompanionName + $taskSuffix)
        if (Test-Path -LiteralPath $taskCompanionSource -PathType Leaf) {
            $taskCompanionTarget = Join-Path $taskReleaseRoot ($taskCompanionName + $taskSuffix)
            if ((Get-Item -LiteralPath $taskCompanionSource -Force).Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw 'Companion source must not be a link.' }
            if ((Test-Path -LiteralPath $taskCompanionTarget) -and ((Get-Item -LiteralPath $taskCompanionTarget -Force).Attributes -band [System.IO.FileAttributes]::ReparsePoint)) { throw 'Companion target must not be a link.' }
            Copy-Item -LiteralPath $taskCompanionSource -Destination $taskCompanionTarget -Force
            if ((Get-FileHash -LiteralPath $taskCompanionSource -Algorithm SHA256).Hash -ne (Get-FileHash -LiteralPath $taskCompanionTarget -Algorithm SHA256).Hash) { throw 'Companion copy hash mismatch.' }
        }
    }
}
[pscustomobject]@{
    Target = $taskTarget
    CopiedFiles = $taskFiles.Count
    PreservedFiles = $taskPreserved.Count
    PreservedHashesUnchanged = $true
    UserDataCopied = $false
    ExecutableSha256 = (Get-FileHash -LiteralPath (Join-Path $taskTarget 'LLRemote.exe') -Algorithm SHA256).Hash
}
