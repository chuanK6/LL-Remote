param([switch]$Portable, [string]$OutputRoot, [ValidatePattern('^v[1-9][0-9]*$')][string]$TrialSuffix)
$ErrorActionPreference = 'Stop'
$taskWorkspace = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$taskVersion = (Get-Content -LiteralPath (Join-Path $taskWorkspace 'package.json') -Raw -Encoding UTF8 | ConvertFrom-Json).version
$taskReleaseRoot = if ($OutputRoot) { [System.IO.Path]::GetFullPath((Join-Path $taskWorkspace $OutputRoot)) } else { Join-Path $taskWorkspace 'release' }
if (-not $taskReleaseRoot.StartsWith($taskWorkspace + '\', [System.StringComparison]::OrdinalIgnoreCase)) { throw 'Package output must stay within the workspace.' }
$taskWorkRoot = Join-Path $taskWorkspace '.work'
if ($taskReleaseRoot -ne (Join-Path $taskWorkspace 'release') -and $taskReleaseRoot -ne (Join-Path $taskWorkRoot 'package-current')) { throw 'Use release for final output or .work/package-current for temporary packaging. Retired task directories must not receive new output.' }
if ((Test-Path -LiteralPath $taskReleaseRoot) -and ((Get-Item -LiteralPath $taskReleaseRoot).Attributes -band [System.IO.FileAttributes]::ReparsePoint)) { throw 'Package output must be a real directory.' }
$taskDeliveryVersion = $taskVersion + $(if ($TrialSuffix) { '-' + $TrialSuffix })
$taskStage = Join-Path $taskReleaseRoot ('LLRemote-Portable-x64-' + $taskDeliveryVersion)
$taskSourceArchiveName = 'LLRemote-Sources-' + $taskDeliveryVersion + '.zip'
$taskCorrespondingSourcesRoot = Join-Path $taskWorkspace 'notices\sources'
$taskSourceManifest = Get-Content -LiteralPath (Join-Path $taskCorrespondingSourcesRoot 'manifest.json') -Raw -Encoding UTF8 | ConvertFrom-Json
foreach ($taskSourcePin in $taskSourceManifest) {
    if ([System.IO.Path]::GetFileName($taskSourcePin.file) -ne $taskSourcePin.file) { throw 'Source manifest filenames must not contain a path.' }
    $taskSourcePath = Join-Path $taskCorrespondingSourcesRoot $taskSourcePin.file
    if (-not (Test-Path -LiteralPath $taskSourcePath -PathType Leaf) -or (Get-FileHash -LiteralPath $taskSourcePath -Algorithm SHA256).Hash -ne $taskSourcePin.sha256) { throw 'Corresponding source archive differs from its manifest.' }
}
$taskLicenseFiles = @(Get-ChildItem -LiteralPath (Join-Path $taskWorkspace 'notices') -File -Recurse | Where-Object {
    -not $_.FullName.StartsWith($taskCorrespondingSourcesRoot + '\', [System.StringComparison]::OrdinalIgnoreCase) -and $_.Name -ne 'README.md'
})
$taskRequired = @('src-tauri\target\release\LLRemote.exe','LLRemote.EngineHost.exe','engines\Moonlight\Moonlight.exe','engines\Sunshine\sunshine.exe','engines\Jiaoyuelian\natpierce.dll','component-tools\VirtualDisplayDriver\MttVDD.inf','component-tools\VirtualDisplayDriver\MttVDD.cat','component-tools\VirtualDisplayDriver\MttVDD.dll')
foreach ($taskRequiredPath in $taskRequired) { if (-not (Test-Path -LiteralPath (Join-Path $taskWorkspace $taskRequiredPath))) { throw "Required complete-package resource missing: $taskRequiredPath" } }
$taskVirtualDisplayManifest = Get-Content -Encoding UTF8 -Raw -LiteralPath (Join-Path $taskWorkspace 'component-tools\virtual-display-package.json') | ConvertFrom-Json
foreach ($taskVirtualDisplayFile in $taskVirtualDisplayManifest.files.PSObject.Properties) {
    $taskVirtualDisplayPath = Join-Path (Join-Path $taskWorkspace 'component-tools\VirtualDisplayDriver') $taskVirtualDisplayFile.Name
    if ((Get-FileHash -LiteralPath $taskVirtualDisplayPath -Algorithm SHA256).Hash -ne $taskVirtualDisplayFile.Value) { throw 'Virtual display driver package differs from the pinned input.' }
}
$taskWin10Manifest = Get-Content -Encoding UTF8 -Raw -LiteralPath (Join-Path $taskWorkspace 'component-tools\virtual-display-win10-package.json') | ConvertFrom-Json
foreach ($taskVirtualDisplayFile in $taskWin10Manifest.files.PSObject.Properties) {
    $taskVirtualDisplayPath = Join-Path (Join-Path $taskWorkspace 'component-tools\VirtualDisplayDriver\Windows10') $taskVirtualDisplayFile.Name
    if ((Get-FileHash -LiteralPath $taskVirtualDisplayPath -Algorithm SHA256).Hash -ne $taskVirtualDisplayFile.Value) { throw 'Windows 10 virtual display package differs from the pinned input.' }
}
$taskManifest = Get-Content -LiteralPath (Join-Path $taskWorkspace 'engines\manifest.json') -Raw -Encoding UTF8 | ConvertFrom-Json
if ($taskManifest.moonlight.extensionProtocol -ne 1) { throw 'The portable package requires the built and verified Moonlight extension.' }
if ($taskManifest.sunshine.runtimeManifest -ne 'utf8') { throw 'Prepare the Sunshine UTF-8 process manifest before packaging.' }
$taskReleaseConfig = Get-Content -LiteralPath (Join-Path $taskWorkspace 'src-tauri\tauri.release.conf.json') -Raw -Encoding UTF8 | ConvertFrom-Json
if ($taskReleaseConfig.bundle.windows.webviewInstallMode.type -ne 'downloadBootstrapper') { throw 'The package must use the shared system WebView2 runtime.' }
if (Test-Path -LiteralPath $taskStage) {
    $taskResolvedStage = (Get-Item -LiteralPath $taskStage).FullName
    if ($taskResolvedStage -ne [System.IO.Path]::GetFullPath($taskStage) -or -not $taskResolvedStage.StartsWith($taskReleaseRoot + '\', [System.StringComparison]::OrdinalIgnoreCase) -or ((Get-Item -LiteralPath $taskStage).Attributes -band [System.IO.FileAttributes]::ReparsePoint)) { throw 'Unsafe package staging directory.' }
    $taskExistingData = Join-Path $taskStage 'Data'
    if ((Test-Path -LiteralPath $taskExistingData) -and @(Get-ChildItem -LiteralPath $taskExistingData -File -Recurse -Force).Count -gt 0) { throw 'Clean packaging must not include existing user Data. Choose a new output version or preserve the directory before packaging.' }
    foreach ($taskProcess in Get-CimInstance Win32_Process -Filter "Name='LLRemote.exe' OR Name='LLRemote.EngineHost.exe' OR Name='sunshine.exe' OR Name='Moonlight.exe'") {
        if ($taskProcess.ExecutablePath -and $taskProcess.ExecutablePath.StartsWith($taskResolvedStage + '\', [System.StringComparison]::OrdinalIgnoreCase)) { throw 'Exit the application in this package directory before updating its files.' }
    }
}
New-Item -ItemType Directory -Path $taskStage -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $taskWorkspace 'src-tauri\target\release\LLRemote.exe') -Destination (Join-Path $taskStage 'LLRemote.exe') -Force
Copy-Item -LiteralPath (Join-Path $taskWorkspace 'LLRemote.EngineHost.exe') -Destination $taskStage -Force
foreach ($taskDirectory in @('engines','component-tools')) {
    $taskTarget = Join-Path $taskStage $taskDirectory
    New-Item -ItemType Directory -Path $taskTarget -Force | Out-Null
    if ($taskDirectory -eq 'engines') {
        $taskSourceRoot = Join-Path $taskWorkspace 'engines'
        foreach ($taskSourceFile in Get-ChildItem -LiteralPath $taskSourceRoot -File -Recurse -Force) {
            $taskRelative = $taskSourceFile.FullName.Substring($taskSourceRoot.Length + 1)
            if ($taskRelative -match '(^|\\)(config|Data|logs|cache)\\' -or $taskSourceFile.Extension -in @('.pem','.key','.p12','.pfx','.log','.ini') -or $taskSourceFile.Name -in @('config','sunshine_state.json','preferences.json','devices.json')) { continue }
            $taskDestination = Join-Path $taskTarget $taskRelative
            New-Item -ItemType Directory -Path ([System.IO.Path]::GetDirectoryName($taskDestination)) -Force | Out-Null
            Copy-Item -LiteralPath $taskSourceFile.FullName -Destination $taskDestination -Force
        }
    } else { Copy-Item -Path (Join-Path (Join-Path $taskWorkspace $taskDirectory) '*') -Destination $taskTarget -Recurse -Force }
}
# Updating a directory preserves its Data path and existing encrypted credentials.
# Repository inputs and Data/WebView2 are outside these exact retired paths.
foreach ($taskLegacyRelativePath in @('docs','notices','runtimes\WebView2','WebView2')) {
    $taskLegacyPath = [System.IO.Path]::GetFullPath((Join-Path $taskStage $taskLegacyRelativePath))
    if (Test-Path -LiteralPath $taskLegacyPath) {
        if (-not $taskLegacyPath.StartsWith([System.IO.Path]::GetFullPath($taskStage) + '\', [System.StringComparison]::OrdinalIgnoreCase)) { throw 'Legacy runtime path is outside the package.' }
        if ((Get-Item -LiteralPath $taskLegacyPath -Force).Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw 'Legacy runtime must be a real directory.' }
        if (@(Get-ChildItem -LiteralPath $taskLegacyPath -Recurse -Force | Where-Object { $_.Attributes -band [System.IO.FileAttributes]::ReparsePoint }).Count) { throw 'Retired resources must not contain links.' }
        Remove-Item -LiteralPath $taskLegacyPath -Recurse -Force
    }
}
Copy-Item -Path (Join-Path $taskWorkspace 'runtimes\VC\x64\*.dll') -Destination $taskStage -Force
New-Item -ItemType Directory -Path (Join-Path $taskStage 'Data') -Force | Out-Null
Set-Content -LiteralPath (Join-Path $taskStage 'portable.flag') -Value 'LLRemote portable data root: ./Data' -Encoding ASCII
$taskUtf8 = [System.Text.UTF8Encoding]::new($false)
$taskLicenseRoot = Join-Path $taskStage 'licenses'
foreach ($taskLicenseFile in $taskLicenseFiles) {
    $taskLicenseRelative = $taskLicenseFile.FullName.Substring((Join-Path $taskWorkspace 'notices').Length + 1)
    $taskLicenseDestination = Join-Path $taskLicenseRoot $taskLicenseRelative
    New-Item -ItemType Directory -Path ([System.IO.Path]::GetDirectoryName($taskLicenseDestination)) -Force | Out-Null
    Copy-Item -LiteralPath $taskLicenseFile.FullName -Destination $taskLicenseDestination -Force
}
$taskReadme = @"
# LL远程 $taskDeliveryVersion

完整解压后运行 LLRemote.exe，并接受 Windows 管理员授权。界面使用系统 Evergreen WebView2；缺少运行时请按提示安装。

升级前从托盘完全退出旧版。请保留自己的整份 Data 和根目录 config，再复制到新版 EXE 同级目录；不要形成 Data/Data。跨电脑或 Windows 用户需要重新认证。

第三方许可证与版权声明见 licenses/THIRD-PARTY-NOTICES.md。与本包对应的源码单独提供为 $taskSourceArchiveName；公开分发时请在程序下载处同时提供该附件。

使用说明、发布信息与源码下载：https://github.com/chuanK6/LL-Remote
"@
[System.IO.File]::WriteAllText((Join-Path $taskStage 'README.md'), $taskReadme + "`n", $taskUtf8)
Copy-Item -LiteralPath (Join-Path $taskWorkspace 'CHANGELOG.md') -Destination $taskStage -Force
$taskForbidden = @(Get-ChildItem -LiteralPath (Join-Path $taskStage 'engines') -Recurse -File | Where-Object { $_.Extension -in @('.pem','.key','.p12','.pfx','.log','.ini') -or $_.Name -in @('config','sunshine_state.json','preferences.json','devices.json') })
if ($taskForbidden.Count -gt 0) { throw 'Engine resources unexpectedly contain user data or credentials.' }
$taskWallpaperHashes = [ordered]@{}
foreach ($taskWallpaperIndex in 1..13) {
    $taskWallpaperName = "$taskWallpaperIndex.png"
    $taskWallpaperHashes[$taskWallpaperName] = (Get-FileHash -LiteralPath (Join-Path $taskStage ('component-tools\privacy-wallpapers\' + $taskWallpaperName)) -Algorithm SHA256).Hash.ToLowerInvariant()
}
$taskPackageManifest = [ordered]@{ version=$taskVersion; trial=$TrialSuffix; target='x86_64-pc-windows-msvc'; portable=$true; components=$taskManifest; windows=[ordered]@{ requestedExecutionLevel='requireAdministrator' }; webview2=[ordered]@{ mode='system-evergreen'; bundled=$false }; delivery='unpacked-directory'; cleanData=$true; packaging=[ordered]@{ layoutVersion=2; licenses='licenses'; sources=$taskSourceArchiveName; documentation='https://github.com/chuanK6/LL-Remote' }; privacyWallpapers=[ordered]@{ count=13; format='png'; sha256=$taskWallpaperHashes }; verification=('https://github.com/chuanK6/LL-Remote/blob/main/docs/validation/' + $taskVersion + $(if ($TrialSuffix) { '-history' }) + '.json') }
[System.IO.File]::WriteAllText((Join-Path $taskStage 'component-manifest.json'), ($taskPackageManifest | ConvertTo-Json -Depth 12) + "`n", $taskUtf8)
# Build a matching source companion outside the runnable directory.
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$taskSourceArchivePath = Join-Path $taskReleaseRoot $taskSourceArchiveName
if (Test-Path -LiteralPath $taskSourceArchivePath) {
    if ((Get-Item -LiteralPath $taskSourceArchivePath -Force).Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw 'Source archive must not be a link.' }
}
$taskArchiveStream = [System.IO.File]::Open($taskSourceArchivePath, [System.IO.FileMode]::Create, [System.IO.FileAccess]::ReadWrite)
try {
    $taskArchive = [System.IO.Compression.ZipArchive]::new($taskArchiveStream, [System.IO.Compression.ZipArchiveMode]::Create, $true)
    try {
        foreach ($taskSourceFile in Get-ChildItem -LiteralPath $taskCorrespondingSourcesRoot -File -Recurse | Sort-Object FullName) {
            $taskRelative = $taskSourceFile.FullName.Substring($taskCorrespondingSourcesRoot.Length + 1).Replace('\','/')
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($taskArchive, $taskSourceFile.FullName, ('sources/' + $taskRelative), [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
        }
        foreach ($taskLicenseFile in $taskLicenseFiles) {
            $taskRelative = $taskLicenseFile.FullName.Substring((Join-Path $taskWorkspace 'notices').Length + 1).Replace('\','/')
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($taskArchive, $taskLicenseFile.FullName, ('licenses/' + $taskRelative), [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
        }
        $taskEntry = $taskArchive.CreateEntry('README.md')
        $taskWriter = [System.IO.StreamWriter]::new($taskEntry.Open(), $taskUtf8)
        try { $taskWriter.Write($taskReadme) } finally { $taskWriter.Dispose() }
    } finally { $taskArchive.Dispose() }
} finally { $taskArchiveStream.Dispose() }
$taskSourceHash = (Get-FileHash -LiteralPath $taskSourceArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
[System.IO.File]::WriteAllText($taskSourceArchivePath + '.sha256.txt', "$taskSourceHash  $taskSourceArchiveName`n", $taskUtf8)
Get-Item -LiteralPath $taskStage | Select-Object FullName
Get-FileHash -LiteralPath (Join-Path $taskStage 'LLRemote.exe') -Algorithm SHA256 | Select-Object Hash,Path
