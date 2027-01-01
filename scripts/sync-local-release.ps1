param([Parameter(Mandatory = $true)][string]$Stage, [ValidatePattern('^v[1-9][0-9]*$')][string]$TrialSuffix,
    [ValidatePattern('^LLRemote-Portable-x64-[0-9]+\.[0-9]+\.[0-9]+(-v[1-9][0-9]*)?$')][string]$MigrateFrom,
    [switch]$AttachmentsOnly)
$ErrorActionPreference = 'Stop'
if ($AttachmentsOnly -and $MigrateFrom) { throw 'Attachments-only sync cannot migrate a local profile.' }
$taskWorkspace = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$taskVersion = (Get-Content -LiteralPath (Join-Path $taskWorkspace 'package.json') -Raw -Encoding UTF8 | ConvertFrom-Json).version
if ($taskVersion -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid package version.' }
$taskDeliveryVersion = $taskVersion + $(if ($TrialSuffix) { '-' + $TrialSuffix })
$taskExpectedStage = Join-Path $taskWorkspace ('.work\package-current\LLRemote-Portable-x64-' + $taskDeliveryVersion)
$taskSource = [System.IO.Path]::GetFullPath((Join-Path $taskWorkspace $Stage))
if ($taskSource -ne $taskExpectedStage) { throw 'Sync only the current clean package staging directory.' }
$taskTarget = Join-Path $taskWorkspace ('release\LLRemote-Portable-x64-' + $taskDeliveryVersion)
$taskReleaseRoot = Join-Path $taskWorkspace 'release'
if (-not (Test-Path -LiteralPath $taskReleaseRoot)) { New-Item -ItemType Directory -Path $taskReleaseRoot | Out-Null }
foreach ($taskRoot in @($taskReleaseRoot, (Join-Path $taskWorkspace '.work'), [IO.Path]::GetDirectoryName($taskSource))) {
    if ((Get-Item -LiteralPath $taskRoot -Force).Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw 'Delivery roots must not be links.' }
}
$taskProfileSource = $null
if ($MigrateFrom) {
    $taskProfileSource = Join-Path $taskReleaseRoot $MigrateFrom
    if ((Test-Path -LiteralPath $taskTarget) -or -not (Test-Path -LiteralPath (Join-Path $taskProfileSource 'portable.flag') -PathType Leaf) -or
        -not (Test-Path -LiteralPath (Join-Path $taskProfileSource 'Data') -PathType Container)) { throw 'Initial migration requires an existing portable source and a new release directory.' }
}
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
foreach ($taskPath in @($taskSource, $taskTarget, $taskProfileSource)) {
    if (-not $taskPath) { continue }
    if ($AttachmentsOnly -and $taskPath -eq $taskTarget) { continue }
    if ($taskPath -eq $taskTarget -and -not (Test-Path -LiteralPath $taskTarget)) { continue }
    if (-not (Test-Path -LiteralPath $taskPath -PathType Container)) { throw "Expected existing directory: $taskPath" }
    if ((Get-Item -LiteralPath $taskPath -Force).Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw 'Sync directories must not be links.' }
    foreach ($taskItem in Get-ChildItem -LiteralPath $taskPath -Recurse -Force) {
        if ($taskItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw "Refuse a linked file or directory: $($taskItem.FullName)" }
    }
}
foreach ($taskProcess in Get-CimInstance Win32_Process) {
    $taskImage = $taskProcess.ExecutablePath
    if (-not $taskImage) { $taskImage = [LLReleaseProcessPath]::Read($taskProcess.ProcessId) }
    if (-not $AttachmentsOnly -and $taskImage -and $taskImage.StartsWith($taskTarget + '\', [System.StringComparison]::OrdinalIgnoreCase)) { throw 'Exit the release application before replacing its program files.' }
    if ($taskImage -eq (Join-Path $taskReleaseRoot ('LLRemote-Setup-x64-' + $taskDeliveryVersion + '.exe'))) { throw 'Exit the running installer before replacing that attachment.' }
    if ($taskProfileSource -and $taskImage -and $taskImage.StartsWith($taskProfileSource + '\', [System.StringComparison]::OrdinalIgnoreCase)) { throw 'Exit the original portable copy before migrating local data.' }
}
if (-not (Test-Path -LiteralPath (Join-Path $taskSource 'portable.flag') -PathType Leaf) -or
    (Get-Item -LiteralPath (Join-Path $taskSource 'LLRemote.exe')).VersionInfo.ProductVersion -ne $taskVersion -or
    @(Get-ChildItem -LiteralPath (Join-Path $taskSource 'Data') -Recurse -Force).Count) { throw 'Expected a version-matched, clean portable stage.' }
$taskCompanionNames = @(('LLRemote-Sources-' + $taskDeliveryVersion + '.zip'), ('LLRemote-Portable-x64-' + $taskDeliveryVersion + '.zip'), ('LLRemote-Setup-x64-' + $taskDeliveryVersion + '.exe'))
$taskAttachments = @()
foreach ($taskCompanionName in $taskCompanionNames) {
    $taskPackage = Join-Path ([IO.Path]::GetDirectoryName($taskSource)) $taskCompanionName
    if ($TrialSuffix -and -not (Test-Path -LiteralPath $taskPackage)) { continue }
    foreach ($taskPath in @($taskPackage, ($taskPackage + '.sha256.txt'))) {
        $taskItem = Get-Item -LiteralPath $taskPath -Force
        $taskDestination = Join-Path $taskReleaseRoot $taskItem.Name
        if ($taskItem.PSIsContainer -or ($taskItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Invalid attachment.' }
        if (Test-Path -LiteralPath $taskDestination) {
            $taskExisting = Get-Item -LiteralPath $taskDestination -Force
            if ($taskExisting.PSIsContainer -or ($taskExisting.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Invalid attachment destination.' }
        }
        $taskAttachments += $taskItem
    }
    $taskExpected = (Get-FileHash -LiteralPath $taskPackage -Algorithm SHA256).Hash + '  ' + $taskCompanionName
    if ([IO.File]::ReadAllText($taskPackage + '.sha256.txt').Trim() -ne $taskExpected) { throw 'Delivery checksum mismatch.' }
}
$taskFiles = @(Get-ChildItem -LiteralPath $taskSource -File -Recurse -Force)
$taskCopyPaths = @{}
foreach ($taskFile in $taskFiles) {
    $taskRelative = $taskFile.FullName.Substring($taskSource.Length + 1)
    if ($taskRelative -match '^(Data|config)(\\|$)' -or $taskFile.Extension -in @('.pem','.key','.p12','.pfx','.ini','.log') -or $taskFile.Name -in @('config','preferences.json','devices.json','sunshine_state.json')) { throw "Unexpected user configuration in clean package: $taskRelative" }
    $taskCopyPaths[$taskRelative] = $true
}
function Copy-LLDeliveryAttachments {
    foreach ($taskItem in $taskAttachments) {
        $taskCompanionTarget = Join-Path $taskReleaseRoot $taskItem.Name
        Copy-Item -LiteralPath $taskItem.FullName -Destination $taskCompanionTarget -Force
        if ((Get-FileHash -LiteralPath $taskItem.FullName -Algorithm SHA256).Hash -ne (Get-FileHash -LiteralPath $taskCompanionTarget -Algorithm SHA256).Hash) { throw 'Companion copy hash mismatch.' }
    }
}
if ($AttachmentsOnly) {
    Copy-LLDeliveryAttachments
    [pscustomobject]@{ AttachmentsVerified = $taskAttachments.Count; LocalDirectoryUpdated = $false; UserDataCopied = $false }
    return
}
# Preserve every existing local file absent from the clean package, including
# Data, root config, DPAPI credentials, certificates, pairing and native caches.
if (-not (Test-Path -LiteralPath $taskTarget)) { New-Item -ItemType Directory -Path $taskTarget | Out-Null }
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
$taskMigrated = 0
if ($taskProfileSource) {
    foreach ($taskName in @('Data','config')) {
        $taskOriginal = Join-Path $taskProfileSource $taskName
        if (-not (Test-Path -LiteralPath $taskOriginal)) { continue }
        $taskLocal = Join-Path $taskTarget $taskName
        if (Test-Path -LiteralPath $taskLocal) { throw 'Refusing to overwrite a local profile.' }
        Copy-Item -LiteralPath $taskOriginal -Destination $taskLocal -Recurse -Force
        $taskLocalFiles = if ($taskName -eq 'Data') { Get-ChildItem -LiteralPath $taskOriginal -Recurse -File -Force } else { Get-Item -LiteralPath $taskOriginal -Force }
        foreach ($taskLocalFile in $taskLocalFiles) {
            $taskCopy = Join-Path $taskTarget $taskLocalFile.FullName.Substring($taskProfileSource.Length + 1)
            if ((Get-FileHash -LiteralPath $taskLocalFile.FullName -Algorithm SHA256).Hash -ne (Get-FileHash -LiteralPath $taskCopy -Algorithm SHA256).Hash) { throw 'Local profile verification failed.' }
            $taskMigrated++
        }
    }
}
New-Item -ItemType Directory -Path (Join-Path $taskTarget 'Data') -Force | Out-Null
Copy-LLDeliveryAttachments
[pscustomobject]@{
    Target = $taskTarget
    CopiedFiles = $taskFiles.Count
    PreservedFiles = $taskPreserved.Count
    PreservedHashesUnchanged = $true
    UserDataCopied = [bool]$taskProfileSource
    MigratedFilesVerified = $taskMigrated
    AttachmentsVerified = $taskAttachments.Count
    ExecutableSha256 = (Get-FileHash -LiteralPath (Join-Path $taskTarget 'LLRemote.exe') -Algorithm SHA256).Hash
}
