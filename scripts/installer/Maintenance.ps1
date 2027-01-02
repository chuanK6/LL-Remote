# Embedded by NSIS. Run in Windows PowerShell as the current user, never from the installed tree.
param([ValidateSet('Check','Install','Uninstall','WebView')] [string]$Action,
      [string]$Version, [string]$InventoryHash, [int]$SizeKB,
      [ValidateRange(0,2)][int]$Links=0, [ValidateRange(0,1)][int]$Erase=0)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3
$llKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\LL远程'
$llProduct = 'cn.llremote.desktop'
$llCompare = [StringComparison]::OrdinalIgnoreCase

function Get-LLDigest([string]$Path) {
    $stream = [IO.File]::OpenRead($Path)
    $sha = [Security.Cryptography.SHA256]::Create()
    try { [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '').ToLowerInvariant() }
    finally { $sha.Dispose(); $stream.Dispose() }
}

function Get-LLDirectory([string]$Path) {
    if ($Path -notmatch '^[a-z]:\\[^\\]' -or $Path -match '(^|\\)\.{1,2}(\\|$)|[ .](\\|$)|[<>|"?*]' -or $Path.Substring(2).Contains(':')) { throw 'path' }
    $full = [IO.Path]::GetFullPath($Path).TrimEnd('\')
    if ($full.Length -le 3 -or $full -ne $Path.TrimEnd('\')) { throw 'path' }
    if ([IO.DriveInfo]::new([IO.Path]::GetPathRoot($full)).DriveType -eq [IO.DriveType]::Network) { throw 'path' }
    $parent = [IO.DirectoryInfo]::new($full)
    while ($parent) {
        if ([IO.File]::Exists($parent.FullName)) { throw 'path' }
        if ($parent.Exists -and ($parent.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'path' }
        $parent = $parent.Parent
    }
    return $full
}

function Test-LLOverlap([string]$A, [string]$B) {
    return ($A + '\').StartsWith($B + '\', $llCompare) -or ($B + '\').StartsWith($A + '\', $llCompare)
}

# Walk one directory at a time so neither copying nor removal can follow a junction.
function Get-LLFiles([string]$Root) {
    $queue = [Collections.Generic.Stack[IO.DirectoryInfo]]::new()
    $queue.Push([IO.DirectoryInfo]::new($Root))
    while ($queue.Count) {
        $folder = $queue.Pop()
        if (-not $folder.Exists -or ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'path' }
        foreach ($item in $folder.EnumerateFileSystemInfos()) {
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'path' }
            if ($item -is [IO.DirectoryInfo]) { $queue.Push($item) }
            else { $item.FullName.Substring($Root.Length + 1) }
        }
    }
}

function Test-LLPending([string]$DataRoot) {
    foreach ($record in @('virtual-display-session.json','annotation-firewall.json','annotation-firewall.json.pending',
            'network-firewall\sunshine.json','network-firewall\sunshine.json.pending','network-firewall\sunshine-direct.active')) {
        if ([IO.File]::Exists([IO.Path]::Combine($DataRoot, $record))) { return $true }
    }
    return $false
}

function Assert-LLIdle([string]$Root) {
    $programs = @('LLRemote.exe','LLRemote.EngineHost.exe','engines\Sunshine\sunshine.exe','engines\Moonlight\Moonlight.exe')
    foreach ($program in $programs) {
        $file = [IO.Path]::Combine($Root, $program)
        if (-not [IO.File]::Exists($file)) { continue }
        # An exclusive handle also catches elevated processes invisible to a normal user.
        try { [IO.File]::Open($file, 'Open', 'ReadWrite', 'None').Dispose() }
        catch { throw 'busy' }
    }
}

function Get-LLInventory([string]$Path, [string]$ExpectedHash) {
    if (-not [IO.File]::Exists($Path) -or (Get-LLDigest $Path) -ne $ExpectedHash) { throw 'inventory' }
    $index = [IO.File]::ReadAllText($Path) | ConvertFrom-Json
    if ($index.product -ne $llProduct) { throw 'inventory' }
    $map = @{}
    foreach ($entry in $index.files) {
        $name = $entry.path
        if ($name -notmatch '^((engines|component-tools|licenses)\\.+|LLRemote(\.EngineHost)?\.exe|[^\\]+\.dll|component-manifest\.json|README\.md|CHANGELOG\.md)$' -or
            $name -match '(^|\\)\.{1,2}(\\|$)|[:/*?"<>|]|[ .](\\|$)|\\\\' -or
            $entry.sha256 -notmatch '^[a-f0-9]{64}$' -or $map.ContainsKey($name)) { throw 'inventory' }
        $map[$name] = $entry.sha256
    }
    if (-not $map.ContainsKey('LLRemote.exe') -or -not $map.ContainsKey('engines\manifest.json')) { throw 'inventory' }
    $map['install-files.json'] = $ExpectedHash
    return $map
}

function Assert-LLTarget([string]$Root, [string]$ProfileRoot, $Existing, [string]$Version) {
    if ((Test-LLOverlap $Root $ProfileRoot) -or $Root.Length -gt 120) { throw 'path' }
    $folder = [IO.DirectoryInfo]::new($Root)
    for ($p = $folder; $null -ne $p; $p = $p.Parent) {
        if ([IO.File]::Exists([IO.Path]::Combine($p.FullName, 'portable.flag'))) { throw 'portable' }
    }
    if ($Existing) {
        if ($Existing.GetValue('LLProduct') -ne $llProduct -or $Existing.GetValue('InstallLocation') -ne $Root) { throw 'registered' }
        if ([version]$Existing.GetValue('DisplayVersion') -gt [version]$Version) { throw 'downgrade' }
        [void](Get-LLFiles $Root)
        Assert-LLIdle $Root
    } elseif ($folder.Exists -and $folder.GetFileSystemInfos().Length) { throw 'not-empty' }
}

function Assert-LLImport([string]$Source, [string]$ProfileRoot, [string]$Target) {
    if ((Test-LLOverlap $Source $Target) -or (Test-LLOverlap $Source $ProfileRoot)) { throw 'path' }
    if ([IO.Directory]::Exists($ProfileRoot) -and [IO.Directory]::GetFileSystemEntries($ProfileRoot).Length) { throw 'profile' }
    foreach ($name in @('portable.flag','LLRemote.exe','Data\preferences.json')) {
        $file = [IO.FileInfo]::new([IO.Path]::Combine($Source, $name))
        if (-not $file.Exists -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'source' }
    }
    $config = [IO.FileInfo]::new([IO.Path]::Combine($Source, 'config'))
    if ([IO.Directory]::Exists($config.FullName) -or ($config.Exists -and ($config.Attributes -band [IO.FileAttributes]::ReparsePoint))) { throw 'source' }
    $data = Get-LLDirectory ([IO.Path]::Combine($Source, 'Data'))
    if (Test-LLPending $data) { throw 'pending' }
    Assert-LLIdle $Source
}

function Copy-LLProfile([string]$Source, [string]$Destination) {
    $data = [IO.Path]::Combine($Source, 'Data')
    $files = @(Get-LLFiles $data)
    foreach ($name in $files) {
        $from = [IO.Path]::Combine($data, $name)
        $to = [IO.Path]::Combine($Destination, $name)
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($to))
        [IO.File]::Copy($from, $to, $false)
        if ((Get-LLDigest $from) -ne (Get-LLDigest $to)) { throw 'copy' }
    }
    $config = [IO.Path]::Combine($Source, 'config')
    if ([IO.File]::Exists($config)) {
        $to = [IO.Path]::Combine($Destination, 'config')
        if (-not [IO.File]::Exists($to)) { [IO.File]::Copy($config, $to, $false) }
        if ((Get-LLDigest $config) -ne (Get-LLDigest $to)) { throw 'copy' }
    }
    Assert-LLIdle $Source
}

function Assert-LLCanErase([string]$ProfileRoot) {
    if (-not [IO.Directory]::Exists($ProfileRoot)) { return }
    $files = @(Get-LLFiles $ProfileRoot)
    if ($files.Count -and 'preferences.json' -notin $files) { throw 'profile' }
    if (Test-LLPending $ProfileRoot) { throw 'pending' }
}

function Test-LLLogonTask($Definition, [string]$Sid, [string]$Executable) {
    if ($Definition.Actions.Count -ne 1 -or $Definition.Triggers.Count -ne 1) { return $false }
    $action = $Definition.Actions.Item(1)
    $trigger = $Definition.Triggers.Item(1)
    if ($action.Type -ne 0 -or $trigger.Type -ne 9 -or $Definition.Principal.LogonType -ne 3 -or
        $Definition.Principal.RunLevel -ne 1 -or $action.Path.Trim('"') -ne $Executable -or
        $action.Arguments.Trim() -ne '--background' -or $action.WorkingDirectory.Trim('"') -ne [IO.Path]::GetDirectoryName($Executable)) { return $false }
    foreach ($account in @($Definition.Principal.UserId, $trigger.UserId)) {
        if (-not $account) { return $false }
        if ($account -ne $Sid) {
            try {
                if ([Security.Principal.NTAccount]::new($account).Translate([Security.Principal.SecurityIdentifier]).Value -ne $Sid) { return $false }
            } catch { return $false }
        }
    }
    return $true
}

function Remove-LLStartup([string]$Executable) {
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $name = 'LLRemote-' + $sid
    $scheduler = New-Object -ComObject Schedule.Service
    $scheduler.Connect()
    $folder = $scheduler.GetFolder('\')
    $task = $folder.GetTasks(1) | Where-Object { $_.Name -eq $name } | Select-Object -First 1
    if ($task -and (Test-LLLogonTask $task.Definition $sid $Executable)) {
        try {
            if (-not (Test-LLLogonTask $folder.GetTask($name).Definition $sid $Executable)) { throw 'startup' }
            $folder.DeleteTask($name, 0)
            if (@($folder.GetTasks(1) | Where-Object { $_.Name -eq $name }).Count) { throw 'startup' }
        } catch { throw 'startup' }
    }
    $run = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Run', $true)
    if ($run) {
        try {
            if ($run.GetValue('LLRemote') -eq ('"' + $Executable + '" --background')) {
                $run.DeleteValue('LLRemote')
            }
        } finally { $run.Dispose() }
    }
}

function Set-LLShortcut([string]$Link, [string]$Executable, [bool]$Wanted, [bool]$Owned) {
    $exists = [IO.File]::Exists($Link)
    if ($exists -and (-not $Owned -or ([IO.File]::GetAttributes($Link) -band [IO.FileAttributes]::ReparsePoint))) { return $false }
    if (-not $exists -and -not $Wanted) { return $false }
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($Link)
    if ($exists) {
        if ($shortcut.TargetPath -ne $Executable -or $shortcut.Arguments -ne '') { return $false }
        if (-not $Wanted) { [IO.File]::Delete($Link) }
    } elseif ($Wanted) {
        $shortcut.TargetPath = $Executable
        $shortcut.Description = 'LL远程'
        $shortcut.WorkingDirectory = [IO.Path]::GetDirectoryName($Executable)
        $shortcut.IconLocation = $Executable + ',0'
        $shortcut.Save()
    }
    return $Wanted
}

function Install-LLWebView {
    $file = [IO.Path]::Combine($PSScriptRoot, 'MicrosoftEdgeWebview2Setup.exe')
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -Uri 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $file -UseBasicParsing -TimeoutSec 60
    $signature = Get-AuthenticodeSignature -LiteralPath $file
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.GetNameInfo('SimpleName', $false) -ne 'Microsoft Corporation') { throw 'runtime' }
    $process = Start-Process -FilePath $file -ArgumentList '/silent /install' -WindowStyle Hidden -PassThru
    if (-not $process.WaitForExit(300000) -or $process.ExitCode -ne 0) { throw 'runtime' }
}

function Move-LLProgramFiles([string]$Source, [string]$Target, $Names, $Moved) {
    foreach ($name in $Names) {
        $to = [IO.Path]::Combine($Target, $name)
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($to))
        [IO.File]::Move([IO.Path]::Combine($Source, $name), $to)
        if ($null -ne $Moved) { $Moved.Add($name) }
    }
}

function Remove-LLEmptyFolders([string]$Root, $Names) {
    $folders = @{}
    foreach ($name in $Names) {
        $part = [IO.Path]::GetDirectoryName($name)
        while ($part -and -not $folders.ContainsKey($part)) {
            $folders[$part] = $true
            $part = [IO.Path]::GetDirectoryName($part)
        }
    }
    foreach ($part in @($folders.Keys | Sort-Object Length -Descending) + @('')) {
        $path = [IO.Path]::Combine($Root, $part)
        if ([IO.Directory]::Exists($path) -and -not [IO.Directory]::GetFileSystemEntries($path).Length) {
            try { [IO.Directory]::Delete($path, $false) } catch { } # Never recurse into unowned files.
        }
    }
}

function Remove-LLScratch([string]$Path, [string]$Parent) {
    if (-not [IO.Directory]::Exists($Path)) { return }
    $full = Get-LLDirectory $Path
    if ([IO.Path]::GetDirectoryName($full) -ne $Parent -or [IO.Path]::GetFileName($full) -notmatch '^\.llremote-[a-f0-9]{32}$') { throw 'path' }
    [void](Get-LLFiles $full)
    Remove-Item -LiteralPath $full -Recurse -Force
}

function Set-LLRegistration($Key, [string]$Root, [string]$Version, [string]$Hash, [string]$UninstallerHash, [int]$Size) {
    $exe = [IO.Path]::Combine($Root, 'LLRemote.exe')
    $command = '"' + [IO.Path]::Combine($Root, 'uninstall.exe') + '"'
    $values = @{
        LLProduct = $llProduct; InstallLocation = $Root; DisplayName = 'LL远程'; DisplayVersion = $Version
        DisplayIcon = '"' + $exe + '",0'; Publisher = 'LL远程'; URLInfoAbout = 'https://github.com/chuanK6/LL-Remote'
        UninstallString = $command; QuietUninstallString = $command + ' /S'
        InstallDate = [DateTime]::Now.ToString('yyyyMMdd'); InventoryHash = $Hash; UninstallerHash = $UninstallerHash
        NoModify = 1; NoRepair = 1; EstimatedSize = $Size
    }
    foreach ($name in $values.Keys) { $Key.SetValue($name, $values[$name]) }
}

function Invoke-LLMaintenance($Context) {
    $root = Get-LLDirectory $Context.Target
    $profileRoot = Get-LLDirectory $Context.Profile
    $parent = [IO.Path]::GetDirectoryName($root)
    $profileParent = [IO.Path]::GetDirectoryName($profileRoot)
    $exe = [IO.Path]::Combine($root, 'LLRemote.exe')
    $uninstall = $Action -eq 'Uninstall'
    $existing = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($llKey)
    $old = @{}
    $oldValues = @{}
    try {
        Assert-LLTarget $root $profileRoot $existing $Version
        if ($Context['Online'] -and (-not $existing -or $Context.Source -or $uninstall -or
            $Context.Links -ne 0 -or $exe -ne $env:LL_UPDATE_EXE -or $Version -ne $env:LL_UPDATE_TO -or
            $existing.GetValue('DisplayVersion') -ne $env:LL_UPDATE_FROM -or [version]$env:LL_UPDATE_FROM -ge [version]$Version)) {
            throw 'registered'
        }
        if ($existing) {
            foreach ($name in $existing.GetValueNames()) { $oldValues[$name] = $existing.GetValue($name) }
        }
        if ($uninstall -and (-not $existing -or $oldValues.InventoryHash -ne $InventoryHash)) { throw 'registered' }
        if ($Context.Source) {
            if ($existing -or $uninstall) { throw 'profile' }
            $source = Get-LLDirectory $Context.Source
            Assert-LLImport $source $profileRoot $root
        }
        if ($Action -eq 'Check') { return }
        if ($uninstall -and $Context.Erase) { Assert-LLCanErase $profileRoot }
        if ($existing) {
            # Use the uninstaller's embedded list for removal. Only trust an old
            # version during upgrade if its inventory matches the registered hash.
            $listRoot = if ($uninstall) { $PSScriptRoot } else { $root }
            $old = Get-LLInventory ([IO.Path]::Combine($listRoot, 'install-files.json')) $oldValues.InventoryHash
            $old['uninstall.exe'] = $oldValues.UninstallerHash
        }
    } finally { if ($existing) { $existing.Dispose() } }

    $payload = [IO.Path]::Combine($PSScriptRoot, 'payload')
    $new = @{}
    if (-not $uninstall) {
        $new = Get-LLInventory ([IO.Path]::Combine($payload, 'install-files.json')) $InventoryHash
        $new['uninstall.exe'] = Get-LLDigest ([IO.Path]::Combine($payload, 'uninstall.exe'))
    }
    $saved = [Collections.Generic.List[string]]::new()
    $added = [Collections.Generic.List[string]]::new()
    $replace = [Collections.Generic.List[string]]::new()
    foreach ($name in $old.Keys) {
        $path = [IO.Path]::Combine($root, $name)
        if (-not [IO.File]::Exists($path)) { continue }
        if ((Get-LLDigest $path) -eq $old[$name]) { $replace.Add($name) }
        elseif ($new.ContainsKey($name)) { throw 'modified' }
    }
    foreach ($name in $new.Keys) {
        if (-not $old.ContainsKey($name) -and [IO.File]::Exists([IO.Path]::Combine($root, $name))) { throw 'modified' }
    }
    $staged = [IO.Path]::Combine($parent, '.llremote-' + [guid]::NewGuid().ToString('N'))
    $backup = [IO.Path]::Combine($parent, '.llremote-' + [guid]::NewGuid().ToString('N'))
    $private = [IO.Path]::Combine($profileParent, '.llremote-' + [guid]::NewGuid().ToString('N'))
    $profileMoved = $false
    $registryChanged = $false
    $keepBackup = $false
    $changedLinks = @{}
    try {
        if (-not $uninstall) {
            # Stage on the destination volume before touching an existing install.
            foreach ($name in $new.Keys) {
                $to = [IO.Path]::Combine($staged, $name)
                [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($to))
                [IO.File]::Copy([IO.Path]::Combine($payload, $name), $to, $false)
                if ((Get-LLDigest $to) -ne $new[$name]) { throw 'copy' }
            }
            if ($Context.Source) {
                Copy-LLProfile $source $private
                Assert-LLImport $source $profileRoot $root
            }
        }
        Assert-LLIdle $root
        Move-LLProgramFiles $root $backup $replace $saved
        Move-LLProgramFiles $staged $root $new.Keys $added
        if ($Context.Source) {
            if ([IO.Directory]::Exists($profileRoot)) { [IO.Directory]::Delete($profileRoot, $false) }
            [IO.Directory]::Move($private, $profileRoot)
            $profileMoved = $true
        } elseif ($uninstall -and $Context.Erase -and [IO.Directory]::Exists($profileRoot)) {
            Assert-LLCanErase $profileRoot
            [IO.Directory]::Move($profileRoot, $private)
            $profileMoved = $true
        }

        $links = @{}
        foreach ($id in @('Menu','Desktop')) {
            $owned = $oldValues[$id] -eq 1
            $wanted = -not $uninstall -and ($Context.Links -eq 2 -or ($Context.Links -eq 1 -and $id -eq 'Menu'))
            if ($Context.Links -eq 0 -and -not $uninstall) { $links[$id] = [int]$owned; continue }
            $links[$id] = [int](Set-LLShortcut $Context[$id] $exe $wanted $owned)
            if ($links[$id] -ne [int]$owned) { $changedLinks[$id] = $owned }
        }
        $registryChanged = $true
        if ($uninstall) {
            Remove-LLStartup $exe
            [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKey($llKey)
        } else {
            $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($llKey)
            try {
                Set-LLRegistration $key $root $Version $InventoryHash $new['uninstall.exe'] $SizeKB
                foreach ($id in $links.Keys) { $key.SetValue($id, $links[$id]) }
            } finally { $key.Dispose() }
        }
    } catch {
        $failure = $_
        $keepBackup = $true
        if ($profileMoved) {
            if ($uninstall) { [IO.Directory]::Move($private, $profileRoot) }
            else { [IO.Directory]::Move($profileRoot, $private) }
        }
        Move-LLProgramFiles $root $staged $added $null
        Move-LLProgramFiles $backup $root $saved $null
        if ($registryChanged) {
            if ($oldValues.Count) {
                $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($llKey)
                try { foreach ($name in $oldValues.Keys) { $key.SetValue($name, $oldValues[$name]) } }
                finally { $key.Dispose() }
            } else { [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKey($llKey, $false) }
        }
        foreach ($id in $changedLinks.Keys) { [void](Set-LLShortcut $Context[$id] $exe $changedLinks[$id] $true) }
        $keepBackup = $false
        throw $failure
    } finally {
        if (-not $keepBackup) {
            Remove-LLScratch $staged $parent
            Remove-LLScratch $backup $parent
            Remove-LLScratch $private $profileParent
        }
    }
    if ($uninstall) { Remove-LLEmptyFolders $root $old.Keys }
}

# Dot-sourcing exposes the same functions for disposable fixture tests.
if ($MyInvocation.InvocationName -eq '.') { return }
try {
    if ($Action -eq 'WebView') { Install-LLWebView; exit 0 }
    if (-not $Action -or $InventoryHash -notmatch '^[a-f0-9]{64}$') { throw 'inventory' }
    Invoke-LLMaintenance @{
        Target = $env:LL_SETUP_TARGET
        Source = $env:LL_SETUP_SOURCE
        Online = $env:LL_SETUP_ONLINE -eq '1'
        Links = $Links
        Erase = $Erase -eq 1
        Profile = [IO.Path]::Combine([Environment]::GetFolderPath('LocalApplicationData'), 'LLRemote')
        Menu = [IO.Path]::Combine([Environment]::GetFolderPath('Programs'), 'LL远程.lnk')
        Desktop = [IO.Path]::Combine([Environment]::GetFolderPath('DesktopDirectory'), 'LL远程.lnk')
    }
    exit 0
} catch {
    # Only fixed status codes cross the installer boundary. Never print personal paths or file contents.
    $codes = @{path=11; portable=12; registered=13; downgrade=14; 'not-empty'=15; busy=16; profile=17;
               source=18; pending=19; inventory=20; modified=21; copy=22; startup=23; runtime=24}
    $reason = $_.Exception.Message
    if ($codes.ContainsKey($reason)) { exit $codes[$reason] }
    exit 30
}
