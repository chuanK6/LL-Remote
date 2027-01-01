# Exercise the shipped maintenance code with synthetic program files and an isolated registry key.
$ErrorActionPreference = 'Stop'
$workspace = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$work = Join-Path $workspace '.work'
$id = [guid]::NewGuid().ToString('N')
$testRoot = Join-Path $work ('installer-fixture-' + $id)
if ((Get-Item -LiteralPath $work -Force).Attributes -band [IO.FileAttributes]::ReparsePoint -or (Test-Path -LiteralPath $testRoot)) { throw 'Unsafe fixture directory.' }
[void][IO.Directory]::CreateDirectory($testRoot)
$script = Join-Path $testRoot 'Maintenance.ps1'
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'installer\Maintenance.ps1') -Destination $script
. $script
$llKey = 'Software\LLRemote-InstallerTest-' + $id
$SizeKB = 100
$llUtf8 = [Text.UTF8Encoding]::new($false)
$checks = [Collections.Generic.List[string]]::new()
$payloadDir = Join-Path $testRoot 'payload'
$portableDir = Join-Path $testRoot '旧版 & 便携 [1]'
$appDir = Join-Path $testRoot '安装 目录'
$dataDir = Join-Path $testRoot '模拟用户\LLRemote'
$context = @{Target=$appDir; Profile=$dataDir; Source=$portableDir; Links=2; Erase=$false
    Menu=(Join-Path $testRoot '菜单.lnk'); Desktop=(Join-Path $testRoot '桌面.lnk')}
# Never change real login entries, including on failed assertions.
function Remove-LLStartup([string]$Executable) {
    if ($Executable -ne (Join-Path $appDir 'LLRemote.exe')) { throw 'Unexpected startup target.' }
}

function Set-LLTestFile([string]$Path, [string]$Value) {
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Path))
    [IO.File]::WriteAllText($Path, $Value, $llUtf8)
}
function New-LLTestPayload([string]$Release) {
    $entries = foreach ($name in @('LLRemote.exe','engines\manifest.json','component-tools\test.ps1','licenses\notice.md')) {
        $file = Join-Path $payloadDir $name
        Set-LLTestFile $file ($Release + $name)
        @{path=$name;sha256=(Get-LLDigest $file)}
    }
    Set-LLTestFile (Join-Path $payloadDir 'uninstall.exe') 'fixture'
    $index = Join-Path $payloadDir 'install-files.json'
    Set-LLTestFile $index (@{product=$llProduct;version=$Release;files=$entries} | ConvertTo-Json -Depth 4)
    [IO.File]::Copy($index, (Join-Path $testRoot 'install-files.json'), $true)
    Get-LLDigest $index
}
function Confirm-LLCheck([bool]$Success, [string]$Name) {
    if (-not $Success) { throw "Installer check failed: $Name" }
    $checks.Add($Name)
}
function Confirm-LLDenied([scriptblock]$Operation, [string]$Reason, [string]$Name) {
    try { & $Operation } catch {
        if ($_.Exception.Message -eq $Reason) { $checks.Add($Name); return }
        throw
    }
    throw "Unexpected installer acceptance: $Name"
}

try {
    $Version = '0.1.27'
    $InventoryHash = New-LLTestPayload $Version
    $Action = 'Check'
    Confirm-LLDenied { Invoke-LLMaintenance $context } 'source' 'invalid portable source'
    $sourceFiles = @('portable.flag','LLRemote.exe','config','Data\preferences.json','Data\accounts\test\devices.json',
        'Data\credentials\synthetic.bin','Data\engines\Sunshine\config\sunshine_state.json','Data\wallpapers\图 1.jpg')
    foreach ($name in $sourceFiles) { Set-LLTestFile (Join-Path $portableDir $name) ('fixture:' + $name) }
    $context.Target = $portableDir
    Confirm-LLDenied { Invoke-LLMaintenance $context } 'portable' 'portable overwrite blocked'
    $context.Target = $dataDir
    Confirm-LLDenied { Invoke-LLMaintenance $context } 'path' 'data and program overlap blocked'
    $context.Target = $appDir
    Set-LLTestFile (Join-Path $appDir 'example.txt') 'existing user file'
    Confirm-LLDenied { Invoke-LLMaintenance $context } 'not-empty' 'unrelated directory protected'
    [IO.File]::Delete((Join-Path $appDir 'example.txt'))
    $link = Join-Path $portableDir 'Data\linked'
    [void](New-Item -Path $link -ItemType Junction -Value $payloadDir)
    try { Confirm-LLDenied { Copy-LLProfile $portableDir $dataDir } 'path' 'junction in data refused' }
    finally { [IO.Directory]::Delete($link, $false) }
    $pending = Join-Path $portableDir 'Data\annotation-firewall.json.pending'
    Set-LLTestFile $pending 'fixture'
    Confirm-LLDenied { Invoke-LLMaintenance $context } 'pending' 'live recovery journal protected'
    [IO.File]::Delete($pending)
    $Action = 'Install'
    Invoke-LLMaintenance $context
    foreach ($name in $sourceFiles) {
        $original = Join-Path $portableDir $name
        if ([IO.File]::ReadAllText($original) -ne ('fixture:' + $name)) { throw 'Source changed' }
        if ($name -notin @('LLRemote.exe','portable.flag')) {
            $copy = Join-Path $dataDir ($name -replace '^Data\\','')
            if ((Get-LLDigest $original) -ne (Get-LLDigest $copy)) { throw 'Imported file differs' }
        }
    }
    $checks.Add('credentials, devices, wallpaper, host pairing and config copied byte-for-byte')
    Confirm-LLCheck ((Test-Path -LiteralPath $context.Menu) -and (Test-Path -LiteralPath $context.Desktop)) 'two shortcuts created'
    Confirm-LLDenied { Invoke-LLMaintenance $context } 'profile' 'cannot replace installed user data'
    $context.Source = ''
    $Version = '0.1.26'
    Confirm-LLDenied { Invoke-LLMaintenance $context } 'downgrade' 'downgrade blocked'
    $Version = '0.1.28'
    $InventoryHash = New-LLTestPayload $Version
    $executable = Join-Path $appDir 'LLRemote.exe'
    $userFile = Join-Path $appDir '用户文件.txt'
    Set-LLTestFile $userFile 'unchanged'
    $oldHash = Get-LLDigest $executable
    $lock = [IO.File]::Open($executable, 'Open', 'Read', 'None')
    try { Confirm-LLDenied { Invoke-LLMaintenance $context } 'busy' 'running app not replaced' }
    finally { $lock.Dispose() }
    Set-LLTestFile (Join-Path $payloadDir 'LLRemote.exe') 'corrupt'
    Confirm-LLDenied { Invoke-LLMaintenance $context } 'copy' 'corrupt payload refused'
    Confirm-LLCheck ((Get-LLDigest $executable) -eq $oldHash) 'failed staging preserved old build'
    $InventoryHash = New-LLTestPayload $Version
    $testIndex = Join-Path $appDir 'install-files.json'
    $oldBytes = [IO.File]::ReadAllBytes($testIndex)
    Set-LLTestFile $testIndex '{"files":[]}'
    Confirm-LLDenied { Invoke-LLMaintenance $context } 'inventory' 'tampered old inventory refused'
    [IO.File]::WriteAllBytes($testIndex, $oldBytes)
    # Inject an exception after file replacement to exercise reverse moves.
    $register = (Get-Item -LiteralPath Function:\Set-LLRegistration).ScriptBlock
    function Set-LLRegistration { throw 'fixture-failure' }
    try { Confirm-LLDenied { Invoke-LLMaintenance $context } 'fixture-failure' 'late error simulated' }
    finally { Set-Item -LiteralPath Function:\Set-LLRegistration -Value $register }
    Confirm-LLCheck ((Get-LLDigest $executable) -eq $oldHash -and [IO.File]::Exists($testIndex)) 'upgrade rollback'
    Invoke-LLMaintenance $context
    Confirm-LLCheck ((Get-LLDigest $executable) -ne $oldHash -and [IO.File]::ReadAllText($userFile) -eq 'unchanged') 'version upgrade and extra file retained'
    Confirm-LLCheck ([IO.File]::ReadAllText((Join-Path $dataDir 'config')) -eq 'fixture:config') 'config preserved across upgrade'
    $Action = 'Uninstall'
    $context.Erase = $true
    foreach ($marker in @('virtual-display-session.json','network-firewall\sunshine.json','network-firewall\sunshine-direct.active')) {
        $path = Join-Path $dataDir $marker
        Set-LLTestFile $path 'fixture'
        Confirm-LLDenied { Invoke-LLMaintenance $context } 'pending' ('recovery record retained ' + $marker)
        [IO.File]::Delete($path)
    }
    $context.Erase = $false
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($context.Desktop)
    $shortcut.TargetPath = Join-Path $portableDir 'LLRemote.exe'
    $shortcut.Save()
    $modified = Join-Path $appDir 'licenses\notice.md'
    Set-LLTestFile $modified 'user edit'
    Invoke-LLMaintenance $context
    Confirm-LLCheck ([IO.File]::Exists((Join-Path $dataDir 'preferences.json')) -and -not [IO.File]::Exists($executable)) 'default uninstall retains profile'
    Confirm-LLCheck ([IO.File]::Exists($context.Desktop) -and -not [IO.File]::Exists($context.Menu)) 'retargeted shortcut kept'
    Confirm-LLCheck ([IO.File]::ReadAllText($modified) -eq 'user edit' -and [IO.File]::ReadAllText($userFile) -eq 'unchanged') 'edited and personal files kept'
    $appDir = Join-Path $testRoot '重新安装'
    $context.Target = $appDir
    $Action = 'Install'
    $context.Source = $portableDir
    Confirm-LLDenied { Invoke-LLMaintenance $context } 'profile' 'reinstall cannot overwrite retained profile'
    $context.Source = ''
    Invoke-LLMaintenance $context
    $Action = 'Uninstall'
    $context.Erase = $true
    Invoke-LLMaintenance $context
    Confirm-LLCheck (-not [IO.Directory]::Exists($dataDir) -and [IO.File]::Exists((Join-Path $portableDir 'config'))) 'explicit purge limited to installed fixture'
    Confirm-LLCheck (-not [IO.Directory]::Exists($appDir)) 'empty program tree removed'
    $sid = 'S-1-5-21-1-2-3-1001'
    $fake = @{Actions=@{1=@{Type=0;Path=$executable;Arguments='--background';WorkingDirectory=[IO.Path]::GetDirectoryName($executable)}}
        Triggers=@{1=@{Type=9;UserId=$sid}};Principal=@{LogonType=3;RunLevel=1;UserId=$sid}}
    Confirm-LLCheck (Test-LLLogonTask $fake $sid $executable) 'matching scheduled task recognized'
    Confirm-LLCheck (-not (Test-LLLogonTask $fake $sid (Join-Path $portableDir 'LLRemote.exe'))) 'other path not removed'
    $fake.Actions[1].Arguments = '--different'
    Confirm-LLCheck (-not (Test-LLLogonTask $fake $sid $executable)) 'edited task not removed'
    [pscustomobject]@{passed=$checks.Count; checks=$checks} | ConvertTo-Json -Depth 4
} finally {
    if ($llKey -eq ('Software\LLRemote-InstallerTest-' + $id)) { [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKey($llKey, $false) }
    if ((Get-LLDirectory $testRoot) -ne [IO.Path]::Combine($workspace, '.work', 'installer-fixture-' + $id)) { throw 'Unexpected fixture root.' }
    [void](Get-LLFiles $testRoot)
    Remove-Item -LiteralPath $testRoot -Force -Recurse
}
