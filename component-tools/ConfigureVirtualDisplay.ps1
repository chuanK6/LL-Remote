param()
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
[Console]::InputEncoding = New-Object System.Text.UTF8Encoding($false)
$script:mutex = $null
$script:lease = $false
$script:state = $null
$script:stateFile = $null
$script:phase = 'read-input'
$script:configXml = "<?xml version='1.0' encoding='utf-8'?><vdd_settings><monitors><count>1</count></monitors><gpu><friendlyname>default</friendlyname></gpu><resolutions><resolution><width>1920</width><height>1080</height><refresh_rate>60</refresh_rate></resolution><resolution><width>1920</width><height>1080</height><refresh_rate>30</refresh_rate></resolution><resolution><width>2560</width><height>1440</height><refresh_rate>60</refresh_rate></resolution><resolution><width>2560</width><height>1440</height><refresh_rate>30</refresh_rate></resolution></resolutions><logging><SendLogsThroughPipe>false</SendLogsThroughPipe><logging>false</logging><debuglogging>false</debuglogging></logging><colour><SDR10bit>false</SDR10bit><HDRPlus>false</HDRPlus><ColourFormat>RGB</ColourFormat></colour><cursor><HardwareCursor>false</HardwareCursor></cursor></vdd_settings>"
$script:registryPath = 'SOFTWARE\MikeTheTech\VirtualDisplayDriver'
$script:expectedInstance = 'ROOT\LLREMOTE_VIRTUALDISPLAY\0000'

function Phase([string]$Value) { $script:phase = $Value }
function Fail([string]$Code) { throw [InvalidOperationException]::new($Code) }
function ConfigHash {
    $sha=[Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($script:configXml))).Replace('-','') }
    finally { $sha.Dispose() }
}
function FailNativeResult($Result, [string]$Fallback) {
    $code=[string]$Result.error
    if($code -notmatch '^[a-z][a-z0-9-]{1,64}$'){ $code=$Fallback }
    $number=[int]$Result.nativeErrorCode
    if($number -ne 0){ throw [ComponentModel.Win32Exception]::new($number,$code) }
    Fail $code
}
function IsAdministrator {
    $identity=[Security.Principal.WindowsIdentity]::GetCurrent()
    $principal=New-Object Security.Principal.WindowsPrincipal($identity)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}
function NormalPath([string]$Path) {
    if ([string]::IsNullOrWhiteSpace($Path)) { Fail 'invalid-path' }
    if ($Path.StartsWith('\\?\')) { $Path = $Path.Substring(4) }
    if (-not [IO.Path]::IsPathRooted($Path) -or $Path.StartsWith('\\')) { Fail 'invalid-path' }
    return [IO.Path]::GetFullPath($Path)
}
function NoReparse([string]$Path) {
    $current = $Path
    while (-not [string]::IsNullOrEmpty($current)) {
        if ([IO.File]::Exists($current) -or [IO.Directory]::Exists($current)) {
            if (([IO.File]::GetAttributes($current) -band [IO.FileAttributes]::ReparsePoint) -ne 0) { Fail 'reparse-path' }
        }
        $current = [IO.Path]::GetDirectoryName($current)
    }
}
function ReadState {
    if (-not [IO.File]::Exists($script:stateFile)) { return $null }
    NoReparse $script:stateFile
    $value = [IO.File]::ReadAllText($script:stateFile) | ConvertFrom-Json
    if ($value.schema -ne 1 -or $value.deviceInstance -ne $script:expectedInstance -or $value.installRoot -ne $script:installRoot) { Fail 'invalid-recovery-record' }
    return $value
}
function WriteState {
    Phase 'write-state'
    NoReparse $script:stateFile
    $temporary = $script:stateFile + '.tmp'
    NoReparse $temporary
    [IO.File]::WriteAllText($temporary, ($script:state | ConvertTo-Json -Depth 12), (New-Object Text.UTF8Encoding($false)))
    if ([IO.File]::Exists($script:stateFile)) { [IO.File]::Replace($temporary, $script:stateFile, [System.Management.Automation.Language.NullString]::Value) }
    else { [IO.File]::Move($temporary, $script:stateFile) }
}
function OwnedDevice {
    $all = @([LLRemote.VirtualDisplayDevice]::Enumerate())
    $foreign = @($all | Where-Object { $_.instanceId -ne $script:expectedInstance })
    if ($foreign.Count -gt 0) { Fail 'foreign-driver-present' }
    $owned = @($all | Where-Object { $_.instanceId -eq $script:expectedInstance })
    if ($owned.Count -gt 1) { Fail 'device-identity-ambiguous' }
    if ($owned.Count -eq 0) { return $null }
    if ($null -eq $script:state) { Fail 'unmanaged-device' }
    if (-not [string]::IsNullOrEmpty($owned[0].driverInf) -and -not [string]::IsNullOrEmpty($script:state.publishedInf) -and $owned[0].driverInf -ne $script:state.publishedInf) { Fail 'device-driver-mismatch' }
    return $owned[0]
}
function RequireInstalled {
    if ($null -eq $script:state -or $script:state.phase -ne 'installed') { Fail 'driver-not-ready' }
    $device = OwnedDevice
    if ($null -eq $device) { Fail 'device-missing' }
    return $device
}
function ProtectDirectory {
    Phase 'prepare-directory'
    NoReparse $script:installRoot
    if ([IO.Directory]::Exists($script:installRoot) -and $null -eq $script:state -and @([IO.Directory]::EnumerateFileSystemEntries($script:installRoot)).Count -gt 0) { Fail 'install-directory-conflict' }
    [IO.Directory]::CreateDirectory($script:installRoot) | Out-Null
    $security = New-Object Security.AccessControl.DirectorySecurity
    $security.SetAccessRuleProtection($true, $false)
    $administrators = New-Object Security.Principal.SecurityIdentifier('S-1-5-32-544')
    $system = New-Object Security.Principal.SecurityIdentifier('S-1-5-18')
    $security.SetOwner($administrators)
    foreach ($identity in @($administrators, $system)) {
        $rule = New-Object Security.AccessControl.FileSystemAccessRule($identity, 'FullControl', 'ContainerInherit,ObjectInherit', 'None', 'Allow')
        $security.AddAccessRule($rule)
    }
    # UMDF's default host uses LOCAL SERVICE. It can read the signed package and
    # configuration, while only administrators and SYSTEM can modify them.
    $localService = New-Object Security.Principal.SecurityIdentifier('S-1-5-19')
    $readRule = New-Object Security.AccessControl.FileSystemAccessRule($localService, 'ReadAndExecute', 'ContainerInherit,ObjectInherit', 'None', 'Allow')
    $security.AddAccessRule($readRule)
    Phase 'protect-directory'
    [IO.Directory]::SetAccessControl($script:installRoot, $security)
}
function VerifyPackage([string]$Directory) {
    Phase 'validate-package'
    foreach ($name in @('MttVDD.inf','MttVDD.cat','MttVDD.dll')) {
        $file = [IO.Path]::Combine($Directory, $name)
        NoReparse $file
        if (-not [IO.File]::Exists($file)) { Fail 'package-missing' }
        $expected = $script:manifest.files.PSObject.Properties[$name].Value
        if ((Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash -ne $expected) { Fail 'package-hash-mismatch' }
    }
    foreach ($name in @('MttVDD.cat','MttVDD.dll')) {
        $signature = Get-AuthenticodeSignature -LiteralPath ([IO.Path]::Combine($Directory, $name))
        if ($signature.Status -ne 'Valid' -or $null -eq $signature.SignerCertificate -or $signature.SignerCertificate.Thumbprint -ne $script:manifest.signerThumbprint) { Fail 'package-signature-invalid' }
    }
    [LLRemote.VirtualDisplayDevice]::VerifyCatalogMember([IO.Path]::Combine($Directory,'MttVDD.cat'),[IO.Path]::Combine($Directory,'MttVDD.inf'))
    [LLRemote.VirtualDisplayDevice]::VerifyCatalogMember([IO.Path]::Combine($Directory,'MttVDD.cat'),[IO.Path]::Combine($Directory,'MttVDD.dll'))
}
function RegistryValue {
    $key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($script:registryPath)
    if ($null -eq $key) { return @{ keyPresent=$false; present=$false; value=$null; kind=$null } }
    try {
        $present = @($key.GetValueNames()) -contains 'VDDPATH'
        if (-not $present) { return @{ keyPresent=$true; present=$false; value=$null; kind=$null } }
        return @{ keyPresent=$true; present=$true; value=$key.GetValue('VDDPATH',$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames); kind=$key.GetValueKind('VDDPATH').ToString() }
    }
    finally { $key.Close() }
}
function RestoreRegistry {
    Phase 'restore-registry'
    if (-not $script:state.registryApplied) { return }
    $current = RegistryValue
    if ($current.present -and $current.kind -eq 'String' -and $current.value -eq $script:state.configRoot) {
        $key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($script:registryPath,$true)
        try {
            if ($script:state.originalRegistry.present) { $kind=[Enum]::Parse([Microsoft.Win32.RegistryValueKind],[string]$script:state.originalRegistry.kind); $key.SetValue('VDDPATH',$script:state.originalRegistry.value,$kind) }
            else { $key.DeleteValue('VDDPATH',$false) }
            $key.Flush()
        }
        finally { $key.Close() }
    }
    # Keep later edits. Only the VDDPATH value written by this transaction is restored.
    $script:state.registryApplied = $false
    WriteState
    if (-not $script:state.originalRegistry.keyPresent) {
        $key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($script:registryPath)
        if ($null -ne $key) {
            try { $empty = $key.ValueCount -eq 0 -and $key.SubKeyCount -eq 0 }
            finally { $key.Close() }
            if ($empty) { [Microsoft.Win32.Registry]::LocalMachine.DeleteSubKey($script:registryPath,$false) }
        }
    }
}
function RestoreInstallLayout([bool]$Explicit = $false) {
    Phase 'restore-install-layout'
    if ([string]::IsNullOrEmpty($script:state.originalInstallLayout)) { return }
    if ([string]::IsNullOrEmpty($script:state.monitorInstance)) {
        $script:state.monitorInstance=[LLRemote.VirtualDisplayDevice]::FindMonitor()
        WriteState
    }
    Phase 'restore-install-layout'
    $result = [LLRemote.VirtualDisplayTopology]::Restore($script:state.originalInstallLayout, $script:state.appliedInstallLayout, $script:state.monitorInstance, $Explicit) | ConvertFrom-Json
    if (-not $result.restored) { FailNativeResult $result 'display-restore-pending' }
    $script:state.originalInstallLayout = $null
    WriteState
}
function RequireSafeDisable {
    $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
    if ([string]::IsNullOrEmpty($monitor)) { return }
    $layout=[LLRemote.VirtualDisplayTopology]::Capture() | ConvertFrom-Json
    $targets=@($layout.targetIdentities)
    if ($targets.Count -eq 1 -and ([string]$targets[0]).Replace('\\','\') -eq $monitor) { Fail 'display-restore-pending' }
}
function RemoveManaged([bool]$RecoverInstall, [bool]$Explicit = $false) {
    Phase 'cleanup-driver'
    if ($null -eq $script:state) { return }
    $device = OwnedDevice
    if ($null -ne $device -and $device.enabled) {
        if (-not $RecoverInstall) { Fail 'device-in-use' }
        # Recover a failed installation only after the original physical layout can be restored.
        RestoreInstallLayout $Explicit
        RequireSafeDisable
        [LLRemote.VirtualDisplayDevice]::Disable()
    }
    if ($null -ne $device) { [LLRemote.VirtualDisplayDevice]::Remove() }
    $script:state.deviceRegistered = $false
    WriteState
    RestoreInstallLayout $Explicit
    if ($script:state.createdInf -and -not [string]::IsNullOrEmpty($script:state.publishedInf)) {
        $published = [IO.Path]::Combine($env:windir,'INF',$script:state.publishedInf)
        if ([IO.File]::Exists($published)) {
            if ((Get-FileHash -Algorithm SHA256 -LiteralPath $published).Hash -ne $script:manifest.files.'MttVDD.inf') { Fail 'published-inf-changed' }
            [LLRemote.VirtualDisplayDevice]::Unstage($script:state.publishedInf)
        }
        $script:state.createdInf = $false
        WriteState
    }
    if ($script:state.phase -eq 'staging' -and [string]::IsNullOrEmpty($script:state.publishedInf)) { RestoreRegistry; Fail 'driver-stage-recovery-pending' }
    RestoreRegistry
    $packageRoot=[IO.Path]::Combine($script:installRoot,'package')
    NoReparse $packageRoot
    foreach($name in @('MttVDD.inf','MttVDD.cat','MttVDD.dll')) {
        $file=[IO.Path]::Combine($packageRoot,$name)
        NoReparse $file
        if([IO.File]::Exists($file) -and (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash -eq $script:manifest.files.PSObject.Properties[$name].Value) { [IO.File]::Delete($file) }
    }
    $configFile=[IO.Path]::Combine($script:state.configRoot,'vdd_settings.xml')
    NoReparse $configFile
    if([IO.File]::Exists($configFile) -and (Get-FileHash -Algorithm SHA256 -LiteralPath $configFile).Hash -eq $(if([string]::IsNullOrEmpty($script:state.configHash)){ ConfigHash }else{$script:state.configHash})) { [IO.File]::Delete($configFile) }
    foreach($directory in @($packageRoot,$script:state.configRoot)) {
        if([IO.Directory]::Exists($directory) -and @([IO.Directory]::EnumerateFileSystemEntries($directory)).Count -eq 0) { [IO.Directory]::Delete($directory,$false) }
    }
    [IO.File]::Delete($script:stateFile)
    $script:state = $null
    if(@([IO.Directory]::EnumerateFileSystemEntries($script:installRoot)).Count -eq 0) { [IO.Directory]::Delete($script:installRoot,$false) }
}
function InstallManaged {
    Phase 'inspect-environment'
    if ($null -ne $script:state) {
        if ($script:state.phase -eq 'installed') { RequireInstalled | Out-Null; return }
        RemoveManaged $true ([bool]$request.explicitRestore)
    }
    if (@([LLRemote.VirtualDisplayDevice]::Enumerate()).Count -ne 0) { Fail 'foreign-driver-present' }
    $originalRegistry = RegistryValue
    if ($originalRegistry.keyPresent) { Fail 'foreign-driver-config' }
    VerifyPackage $script:sourcePackage
    Phase 'capture-layout'
    $originalLayout=[LLRemote.VirtualDisplayTopology]::Capture()
    if (($originalLayout | ConvertFrom-Json).pathCount -lt 1) { Fail 'physical-display-required-for-install' }
    ProtectDirectory
    $configRoot = [IO.Path]::Combine($script:installRoot,'config')
    $packageRoot = [IO.Path]::Combine($script:installRoot,'package')
    NoReparse $configRoot
    NoReparse $packageRoot
    $script:state = [pscustomobject]@{
        schema=1; version=$script:manifest.version; installRoot=$script:installRoot; configRoot=$configRoot;
        deviceInstance=$script:expectedInstance; monitorInstance=$null; phase='preparing'; deviceRegistered=$false;
        publishedInf=$null; createdInf=$false; registryApplied=$false; originalRegistry=$originalRegistry;
        originalInstallLayout=$originalLayout; appliedInstallLayout=$null; configHash=(ConfigHash); lastPhysicalLayout=$originalLayout
    }
    WriteState
    [IO.Directory]::CreateDirectory($packageRoot) | Out-Null
    [IO.Directory]::CreateDirectory($configRoot) | Out-Null
    foreach ($name in @('MttVDD.inf','MttVDD.cat','MttVDD.dll')) { [IO.File]::Copy([IO.Path]::Combine($script:sourcePackage,$name),[IO.Path]::Combine($packageRoot,$name),$true) }
    VerifyPackage $packageRoot
    $xml = $script:configXml
    [IO.File]::WriteAllText([IO.Path]::Combine($configRoot,'vdd_settings.xml'),$xml,(New-Object Text.UTF8Encoding($false)))
    $script:state.configHash=(Get-FileHash -Algorithm SHA256 -LiteralPath ([IO.Path]::Combine($configRoot,'vdd_settings.xml'))).Hash
    $script:state.registryApplied = $true
    WriteState
    Phase 'write-registry'
    $key = [Microsoft.Win32.Registry]::LocalMachine.CreateSubKey($script:registryPath)
    try { $key.SetValue('VDDPATH',$configRoot,[Microsoft.Win32.RegistryValueKind]::String); $key.Flush() }
    finally { $key.Close() }
    $script:state.phase = 'staging'
    WriteState
    Phase 'stage-driver'
    $staged = [LLRemote.VirtualDisplayDevice]::Stage([IO.Path]::Combine($packageRoot,'MttVDD.inf'))
    $script:state.publishedInf=$staged.publishedInf
    $script:state.createdInf=$staged.created
    $script:state.phase='registering'
    $script:state.deviceRegistered=$true
    WriteState
    Phase 'register-device'
    [LLRemote.VirtualDisplayDevice]::Register()
    $script:state.phase='installing'
    WriteState
    Phase 'bind-driver'
    $reboot = [LLRemote.VirtualDisplayDevice]::Install()
    $script:state.appliedInstallLayout=[LLRemote.VirtualDisplayTopology]::Capture()
    WriteState
    $device = OwnedDevice
    if ($null -eq $device -or $device.driverInf -ne $script:state.publishedInf) { Fail 'driver-bind-mismatch' }
    Phase 'identify-monitor'
    $script:state.monitorInstance = [LLRemote.VirtualDisplayDevice]::FindMonitor()
    WriteState
    RestoreInstallLayout
    RequireSafeDisable
    Phase 'disable-device'
    [LLRemote.VirtualDisplayDevice]::Disable()
    if ($reboot) { Fail 'driver-reboot-required' }
    $script:state.phase='installed'
    WriteState
}
function CurrentStatus {
    $all = @([LLRemote.VirtualDisplayDevice]::Enumerate())
    $owned = @($all | Where-Object { $_.instanceId -eq $script:expectedInstance })
    $managed = $null -ne $script:state -and $owned.Count -eq 1 -and ($owned[0].driverInf -eq $script:state.publishedInf -or [string]::IsNullOrEmpty($owned[0].driverInf))
    $monitor = $null
    if ($managed -and $owned[0].enabled) { $monitor = [LLRemote.VirtualDisplayDevice]::FindMonitor() }
    return @{ driverInstalled=($all.Count -gt 0); driverManaged=$managed; deviceInstance=$(if($managed){$script:expectedInstance}else{$null}); monitorInstance=$monitor; recoveryPending=($null -ne $script:state -and $script:state.phase -ne 'installed'); deviceEnabled=($managed -and $owned[0].enabled) }
}
function CapturePhysicalLayout {
    # Only an actual successful empty QueryDisplayConfig result allows the cache
    # fallback. Other native query errors remain visible to the caller.
    $layout=[LLRemote.VirtualDisplayTopology]::Capture()
    $parsed=$layout | ConvertFrom-Json
    if($parsed.pathCount -eq 0) {
        if($null -ne $script:state -and $script:state.phase -eq 'installed' -and -not [string]::IsNullOrEmpty($script:state.lastPhysicalLayout)) {
            $saved=$script:state.lastPhysicalLayout | ConvertFrom-Json
            if($saved.schema -eq 1 -and $saved.pathCount -gt 0) { return @{ layout=$script:state.lastPhysicalLayout; fallback=$true } }
        }
        Fail 'physical-display-history-unavailable'
    }
    if($null -ne $script:state -and $script:state.phase -eq 'installed') {
        $device=OwnedDevice
        $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
        if($null -ne $device -and $device.enabled -and [string]::IsNullOrEmpty($monitor)){ Fail 'monitor-identity-unavailable' }
        $includesVirtual=$false
        foreach($target in @($parsed.targetIdentities)) {
            if(-not [string]::IsNullOrEmpty($monitor) -and ([string]$target).Replace('\\','\') -eq $monitor) { $includesVirtual=$true }
        }
        if($null -ne $device -and -not $includesVirtual) { $script:state.lastPhysicalLayout=$layout; WriteState }
    }
    return @{ layout=$layout; fallback=$false }
}

try {
    $request = [Console]::In.ReadToEnd() | ConvertFrom-Json
    if ($request.operation -notin @('status','plan','install','remove','recover','enable','disable','capture','activate','restore')) { Fail 'invalid-operation' }
    Phase 'load-native'
    $scriptDirectory = NormalPath $PSScriptRoot
    Add-Type -TypeDefinition ([IO.File]::ReadAllText([IO.Path]::Combine($scriptDirectory,'VirtualDisplayDevice.cs')))
    Add-Type -TypeDefinition ([IO.File]::ReadAllText([IO.Path]::Combine($scriptDirectory,'VirtualDisplayTopology.cs'))) -ReferencedAssemblies 'System.Web.Extensions','System.Core'
    $script:manifest = [IO.File]::ReadAllText([IO.Path]::Combine($scriptDirectory,'virtual-display-package.json')) | ConvertFrom-Json
    if ($script:manifest.version -ne '26.12.3') { Fail 'invalid-package-manifest' }
    $script:installRoot = [IO.Path]::Combine((NormalPath $env:ProgramData),'LLRemote','VirtualDisplayDriver')
    $script:stateFile = [IO.Path]::Combine($script:installRoot,'state.json')
    NoReparse $script:installRoot
    $script:mutex = New-Object Threading.Mutex($false,'Global\LLRemote-VirtualDisplayDriver-v1')
    try { $script:lease = $script:mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $script:lease=$true }
    if (-not $script:lease) { Fail 'busy' }
    Phase 'read-state'
    $script:state=ReadState
    if($request.operation -in @('install','remove','enable','disable','activate','restore') -or ($request.operation -eq 'recover' -and $null -ne $script:state -and $script:state.phase -ne 'installed')) {
        Phase 'admin-check'
        if(-not (IsAdministrator)) { Fail 'administrator-required' }
    }
    $data=$null
    switch ($request.operation) {
        'status' { Phase 'inspect-environment'; $data=CurrentStatus }
        'plan' {
            $resourceRoot=NormalPath $request.resourceRoot
            $script:sourcePackage=[IO.Path]::Combine($resourceRoot,'component-tools','VirtualDisplayDriver')
            if([IO.File]::Exists([IO.Path]::Combine($resourceRoot,'MttVDD.inf'))) { $script:sourcePackage=$resourceRoot }
            VerifyPackage $script:sourcePackage
            $all=@([LLRemote.VirtualDisplayDevice]::Enumerate())
            $conflicting=@($all | Where-Object { $_.instanceId -ne $script:expectedInstance -or $null -eq $script:state }).Count -gt 0
            $registry=RegistryValue
            $layout=[LLRemote.VirtualDisplayTopology]::Capture() | ConvertFrom-Json
            $data=@{ packageVerified=$true; signatureVerified=$true; conflictingVdd=$conflicting; registryConflict=($registry.keyPresent -and $null -eq $script:state); physicalLayoutAvailable=($layout.pathCount -gt 0); requiresAdministrator=$true; administrator=(IsAdministrator); version=$script:manifest.version }
        }
        'capture' { $data=CapturePhysicalLayout }
        'install' {
            $resourceRoot=NormalPath $request.resourceRoot
            $script:sourcePackage=[IO.Path]::Combine($resourceRoot,'component-tools','VirtualDisplayDriver')
            if ([IO.File]::Exists([IO.Path]::Combine($resourceRoot,'MttVDD.inf'))) { $script:sourcePackage=$resourceRoot }
            InstallManaged
            $data=CurrentStatus
        }
        'remove' { $recover=$null -ne $script:state -and $script:state.phase -ne 'installed'; RemoveManaged $recover ([bool]$request.explicitRestore); $data=CurrentStatus }
        'recover' { if($null -ne $script:state -and $script:state.phase -ne 'installed'){ RemoveManaged $true ([bool]$request.explicitRestore) }; $data=CurrentStatus }
        'enable' {
            Phase 'enable-device'
            RequireInstalled | Out-Null
            [LLRemote.VirtualDisplayDevice]::Enable()
            $monitor=$null
            $deadline=[DateTime]::UtcNow.AddSeconds(15)
            do {
                $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
                if (-not [string]::IsNullOrEmpty($monitor)) { break }
                Start-Sleep -Milliseconds 200
            } while ([DateTime]::UtcNow -lt $deadline)
            if ([string]::IsNullOrEmpty($monitor)) { Fail 'monitor-not-ready' }
            $script:state.monitorInstance=$monitor
            WriteState
            $data=@{ deviceInstance=$script:expectedInstance; monitorInstance=$monitor }
        }
        'disable' {
            Phase 'disable-device'
            $device=OwnedDevice
            if ($null -ne $device -and $device.enabled) { RequireSafeDisable; [LLRemote.VirtualDisplayDevice]::Disable() }
            $data=@{ disabled=$true }
        }
        'activate' {
            Phase 'activate-display'
            RequireInstalled | Out-Null
            $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
            if ([string]::IsNullOrEmpty($monitor)) { Fail 'monitor-not-ready' }
            $width=[int]$request.width; $height=[int]$request.height; $refresh=[int]$request.refreshRate
            if (($width -ne 1920 -or $height -ne 1080) -and ($width -ne 2560 -or $height -ne 1440)) { Fail 'unsupported-display-mode' }
            if ($refresh -notin @(30,60)) { Fail 'unsupported-display-mode' }
            $result=[LLRemote.VirtualDisplayTopology]::Activate($monitor,$width,$height,$refresh) | ConvertFrom-Json
            if (-not $result.ok) { FailNativeResult $result 'display-activation-failed' }
            $data=@{ outputName=$result.outputName; layout=$result.layout }
        }
        'restore' {
            Phase 'restore-display'
            $monitor=$(if($null -ne $script:state){$script:state.monitorInstance}else{$null})
            if ([string]::IsNullOrEmpty($monitor) -and $null -ne $script:state) { $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor() }
            $result=[LLRemote.VirtualDisplayTopology]::Restore([string]$request.originalLayout,[string]$request.appliedLayout,$monitor,[bool]$request.explicitRestore) | ConvertFrom-Json
            $data=@{ restored=[bool]$result.restored; conflict=[bool]$result.conflict }
        }
    }
    [Console]::WriteLine((@{ok=$true;data=$data} | ConvertTo-Json -Depth 16 -Compress))
}
catch {
    $failedPhase=$script:phase
    $errorObject=$_.Exception
    while ($null -ne $errorObject.InnerException) { $errorObject=$errorObject.InnerException }
    $code=$errorObject.Message
    if ($code -notmatch '^[a-z][a-z0-9-]{1,64}$') { $code='native-operation-failed' }
    $exceptionType=$errorObject.GetType().Name
    if($exceptionType -notmatch '^[A-Za-z][A-Za-z0-9]{0,63}$'){ $exceptionType='Exception' }
    $hresult=([long]$errorObject.HResult -band 4294967295)
    $win32=$null
    if ($errorObject -is [ComponentModel.Win32Exception]) { $win32=([long]$errorObject.NativeErrorCode -band 4294967295) }
    elseif (($hresult -band 4294901760) -eq 2147942400) { $win32=$hresult -band 65535 }
    if($exceptionType -eq 'PrivilegeNotHeldException'){ $code='privilege-not-held' }
    elseif($exceptionType -eq 'UnauthorizedAccessException'){ $code='access-denied' }
    if ($null -ne $request -and $request.operation -eq 'install' -and $null -ne $script:state) {
        try { RemoveManaged $true } catch { }
    }
    $response=@{ ok=$false;code=$code;phase=$failedPhase;exceptionType=$exceptionType;hresult=$hresult;recoveryPending=($null -ne $script:state) }
    if ($null -ne $win32) { $response.win32Code=$win32 }
    # Persist bounded diagnostic identifiers only; never raw exception text or paths.
    if($null -ne $request -and -not [string]::IsNullOrWhiteSpace($request.dataRoot)) {
        try {
            $diagnosticRoot=NormalPath $request.dataRoot
            NoReparse $diagnosticRoot
            if([IO.Directory]::Exists($diagnosticRoot)) {
                $diagnosticFile=[IO.Path]::Combine($diagnosticRoot,'virtual-display-last-error.json')
                NoReparse $diagnosticFile
                [IO.File]::WriteAllText($diagnosticFile,($response | ConvertTo-Json -Depth 8 -Compress),(New-Object Text.UTF8Encoding($false)))
            }
        } catch { }
    }
    [Console]::WriteLine(($response | ConvertTo-Json -Depth 8 -Compress))
    exit 1
}
finally {
    if ($script:lease) { $script:mutex.ReleaseMutex() }
    if ($null -ne $script:mutex) { $script:mutex.Dispose() }
}
