param([switch]$CheckCapture)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
[Console]::InputEncoding = New-Object System.Text.UTF8Encoding($false)
$script:mutex = $null
$script:lease = $false
$script:state = $null
$script:stateFile = $null
$script:phase = 'read-input'
$script:preserveFailedInstall = $false
$script:windowsBuild = $null
$script:configXml = "<?xml version='1.0' encoding='utf-8'?><vdd_settings><monitors><count>1</count></monitors><gpu><friendlyname>default</friendlyname></gpu><resolutions><resolution><width>1920</width><height>1080</height><refresh_rate>60</refresh_rate></resolution><resolution><width>1920</width><height>1080</height><refresh_rate>30</refresh_rate></resolution><resolution><width>2560</width><height>1440</height><refresh_rate>60</refresh_rate></resolution><resolution><width>2560</width><height>1440</height><refresh_rate>30</refresh_rate></resolution></resolutions><logging><SendLogsThroughPipe>false</SendLogsThroughPipe><logging>false</logging><debuglogging>false</debuglogging></logging><colour><SDR10bit>false</SDR10bit><HDRPlus>false</HDRPlus><ColourFormat>RGB</ColourFormat></colour><cursor><HardwareCursor>false</HardwareCursor></cursor></vdd_settings>"
$script:registryPath = 'SOFTWARE\MikeTheTech\VirtualDisplayDriver'
$script:expectedInstance = 'ROOT\LLREMOTE_VIRTUALDISPLAY\0000'

function Phase([string]$Value) { $script:phase = $Value }
function Fail([string]$Code) { throw [InvalidOperationException]::new($Code) }
function SelectDisplayPackage([int]$Build) {
    if($Build -lt 17134){ Fail 'windows-version-unsupported' }
    if($Build -lt 22000){ return @{manifest='virtual-display-win10-package.json';directory='Windows10';version='24.12.24'} }
    return @{manifest='virtual-display-package.json';directory='';version='26.12.3'}
}
function PackagePending {
    return $null -ne $script:state -and ($script:state.version -ne $script:manifest.version -or -not [string]::IsNullOrEmpty($script:state.bindingFromInf))
}
function ConfigHash([string]$Xml=$script:configXml) {
    $sha=[Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($Xml))).Replace('-','') }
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
    if($null -eq $value.PSObject.Properties['originalRestoreDeferred']) { Add-Member -InputObject $value -MemberType NoteProperty -Name originalRestoreDeferred -Value $false }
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
function SaveDeferredLayout([string]$Original, [string]$Applied) {
    if($null -eq $script:state){ Fail 'driver-not-ready' }
    $script:state.originalInstallLayout=$Original
    $script:state.appliedInstallLayout=$Applied
    $script:state.lastPhysicalLayout=$Original
    if($null -eq $script:state.PSObject.Properties['originalRestoreDeferred']) {
        Add-Member -InputObject $script:state -MemberType NoteProperty -Name originalRestoreDeferred -Value $true
    } else { $script:state.originalRestoreDeferred=$true }
    WriteState
}
function ClearDeferredLayout {
    $script:state.originalInstallLayout=$null
    $script:state.appliedInstallLayout=$null
    $script:state.originalRestoreDeferred=$false
    WriteState
}
function RememberActiveLayout([string]$Original,[string]$Applied,[string]$Monitor) {
    # A portable Data directory may disappear while the adapter is live.
    # Save only the exact transition already verified by this installation.
    if(-not $Original -or -not $Applied -or $script:state.monitorInstance -ne $Monitor -or
        $script:state.lastPhysicalLayout -cne $Original -or
        -not [LLRemote.VirtualDisplayTopology]::ValidateAppliedForRestore($Original,$Applied,$Monitor) -or
        -not [LLRemote.VirtualDisplayTopology]::SoleOwnedOutput($Monitor) -or
        -not [LLRemote.VirtualDisplayTopology]::MatchesCurrent($Applied)) { Fail 'topology-conflict' }
    SaveDeferredLayout $Original $Applied
}
function WaitOwnedMonitor([bool]$RebootRequired = $false) {
    Phase 'identify-monitor'
    $deadline=[DateTime]::UtcNow.AddSeconds(15)
    $previous=$null
    $lastError=$null
    do {
        $device=OwnedDevice
        if($null -eq $device){ Fail 'device-missing' }
        if($null -ne $device.PSObject.Properties['configurationResult'] -and $device.configurationResult -ne 0){ Fail 'device-status-query-failed' }
        if($null -ne $device.PSObject.Properties['problemCode'] -and $device.problemCode -notin @(0,22)){ Fail 'driver-start-failed' }
        try {
            $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
            if(-not [string]::IsNullOrEmpty($monitor)) {
                # Windows may enumerate a new screen as inactive. Activation
                # follows this step, so require stable identity, not active output.
                if($monitor -eq $previous){ return $monitor }
                $previous=$monitor
            } else { $previous=$null }
        } catch {
            $lastError=$_.Exception
            $inner=$lastError.GetBaseException()
            if($inner.Message -in @('monitor-identity-ambiguous','monitor-identity-unavailable')) { throw }
            $previous=$null
        }
        Start-Sleep -Milliseconds 200
    } while([DateTime]::UtcNow -lt $deadline)
    if($RebootRequired){ Fail 'driver-reboot-required' }
    if($null -ne $lastError){ throw $lastError }
    Fail 'monitor-not-ready'
}
function OwnedDevice {
    $all = @([LLRemote.VirtualDisplayDevice]::Enumerate())
    $foreign = @($all | Where-Object { $_.instanceId -ne $script:expectedInstance })
    if ($foreign.Count -gt 0) { Fail 'foreign-driver-present' }
    $owned = @($all | Where-Object { $_.instanceId -eq $script:expectedInstance })
    if ($owned.Count -gt 1) { Fail 'device-identity-ambiguous' }
    if ($owned.Count -eq 0) { return $null }
    if ($null -eq $script:state) { Fail 'unmanaged-device' }
    if ($script:state.phase -eq 'installed' -and ([string]::IsNullOrEmpty($owned[0].driverInf) -or
        [string]::IsNullOrEmpty($script:state.publishedInf))) { Fail 'device-driver-mismatch' }
    if (-not [string]::IsNullOrEmpty($owned[0].driverInf) -and -not [string]::IsNullOrEmpty($script:state.publishedInf) -and $owned[0].driverInf -ne $script:state.publishedInf -and
        ([string]::IsNullOrEmpty($script:state.bindingFromInf) -or $owned[0].driverInf -ne $script:state.bindingFromInf)) { Fail 'device-driver-mismatch' }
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
    if([string]::IsNullOrEmpty($script:state.originalInstallLayout)){ return $true }
    $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
    if(-not [string]::IsNullOrEmpty($monitor)){ $script:state.monitorInstance=$monitor }
    else { $monitor=$script:state.monitorInstance }
    Phase 'restore-install-layout'
    $result = [LLRemote.VirtualDisplayTopology]::Restore($script:state.originalInstallLayout, $script:state.appliedInstallLayout, $monitor, $Explicit, $true) | ConvertFrom-Json
    if($result.deferred) {
        SaveDeferredLayout $script:state.originalInstallLayout $script:state.appliedInstallLayout
        return $false
    }
    if($result.error -in @('original-monitor-unavailable','original-path-unavailable') -and -not [string]::IsNullOrEmpty($monitor)) {
        $other=[LLRemote.VirtualDisplayTopology]::CaptureWithout($monitor)
        if(([LLRemote.VirtualDisplayTopology]::ValidateSnapshot($other))) {
            # The old output vanished, but a different desktop is working and
            # our exact monitor is enumerated. Preserve it; streaming activates ours.
            SaveDeferredLayout $script:state.originalInstallLayout $script:state.appliedInstallLayout
            return $false
        }
    }
    if (-not $result.restored) { FailNativeResult $result 'display-restore-pending' }
    ClearDeferredLayout
    return $true
}
function RequireSafeDisable([string]$ExpectedMonitor = $script:state.monitorInstance, [switch]$IncompleteInstall) {
    # An interrupted install may not have produced any display path at all.
    if ($IncompleteInstall -and ([LLRemote.VirtualDisplayTopology]::Capture() | ConvertFrom-Json).pathCount -eq 0) { return }
    $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
    if (-not $monitor -or ($ExpectedMonitor -and $monitor -ne $ExpectedMonitor)) { Fail 'monitor-identity-invalid' }
    $other=[LLRemote.VirtualDisplayTopology]::CaptureWithout($monitor)
    if (-not [LLRemote.VirtualDisplayTopology]::ValidateSnapshot($other)) { Fail 'display-restore-pending' }
}

# Retain the driver mutex while the parent checks DXGI. EOF or unconfirmed
# capture takes the same rollback path as a monitor which failed to wake.
function ConfirmPhysicalCapture([string]$OutputName) {
    if(-not $CheckCapture -or $OutputName -notmatch '^\\\\\.\\DISPLAY[0-9]{1,10}$'){return $false}
    [Console]::WriteLine((@{checkCapture=$OutputName} | ConvertTo-Json -Compress))
    [Console]::Out.Flush()
    return [Console]::In.ReadLine() -ceq 'ready'
}
function TestPhysicalCapture([string]$Monitor,[string]$Preferred,[bool]$Wake) {
    $outputName=''
    if($Preferred) {
        $outputName=[LLRemote.VirtualDisplayTopology]::GetOutput($Preferred)
        if(-not $outputName){return $false}
    }
    $probe=[LLRemote.VirtualDisplayTopology]::ProbePhysical($Monitor,$outputName,$false) | ConvertFrom-Json
    if($Wake -and -not $probe.physicalAvailable -and $probe.preferredIdentity) {
        [void][LLRemote.VirtualDisplayTopology]::WakePhysical([string]$probe.outputName)
        $timer=[Diagnostics.Stopwatch]::StartNew()
        do {
            Start-Sleep -Milliseconds 250
            $probe=[LLRemote.VirtualDisplayTopology]::ProbePhysical($Monitor,$outputName,$false) | ConvertFrom-Json
        } while(-not $probe.physicalAvailable -and $timer.ElapsedMilliseconds -lt 3000)
    }
    if(-not $probe.physicalAvailable -or ($Preferred -and $probe.preferredIdentity -ne $Preferred)){return $false}
    return ConfirmPhysicalCapture ([string]$probe.outputName)
}
# Settings and logon can adopt an existing Windows desktop without replaying
# any saved layout. Only an explicit local action may stop a live LL adapter.
function UseCurrentDesktop([bool]$Explicit) {
    Phase 'return-physical'
    $data=@{confirmed=$false}
    $device=OwnedDevice
    if($null -eq $device -and $null -ne $script:state){return $data}
    if($device -and ($script:state.phase -ne 'installed' -or $device.configurationResult -ne 0)){return $data}
    if($device.enabled -and -not $Explicit){return $data}
    $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
    if($device.enabled -and -not $monitor){return $data}
    if(-not $monitor){$monitor=$script:state.monitorInstance}
    $other=[LLRemote.VirtualDisplayTopology]::CaptureWithout($monitor)
    if(-not [LLRemote.VirtualDisplayTopology]::ValidateSnapshot($other)){return $data}
    if($device.enabled) {
        # Let Windows remove just this adapter, including clone paths. Never
        # set modes or move a different adapter to match a saved snapshot.
        RequireSafeDisable $monitor
        Phase 'disable-device'
        [LLRemote.VirtualDisplayDevice]::Disable()
    }
    if($device) {
        $after=RequireInstalled
        if($after.configurationResult -ne 0 -or $after.enabled){Fail 'display-restore-pending'}
        $data.bootDisabled=$after.bootDisabled
    }
    # Windows can renumber/reposition outputs when their primary disappears.
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while($true) {
        $layout=[LLRemote.VirtualDisplayTopology]::CaptureWithout($monitor)
        if([LLRemote.VirtualDisplayTopology]::ValidateSnapshot($layout) -and
            [LLRemote.VirtualDisplayTopology]::MatchesCurrent($layout)){break}
        if(-not $device.enabled){return $data}
        if($timer.ElapsedMilliseconds -ge 2500){Fail 'display-restore-pending'}
        Start-Sleep -Milliseconds 150
    }
    if($device) {
        $script:state.lastPhysicalLayout=$layout
        # Start with today's primary even if the old primary is still attached.
        # A subsequent Sunshine probe may select a specific active output.
        $primary=[LLRemote.VirtualDisplayTopology]::ModeFromSnapshot($layout,'') | ConvertFrom-Json
        $script:state | Add-Member -NotePropertyName preferredPhysicalIdentity -NotePropertyValue $primary.sourceIdentity -Force
        $scale=$null
        try {$scale=[LLRemote.VirtualDisplayTopology]::ScaleFromSnapshot($layout,$primary.sourceIdentity) | ConvertFrom-Json} catch { }
        $script:state | Add-Member -NotePropertyName physicalScale -NotePropertyValue $scale -Force
        if($monitor){$script:state.monitorInstance=$monitor}
        ClearDeferredLayout
    }
    $data.confirmed=$true
    return $data
}
function ReturnPhysicalDisplay($Request) {
    Phase 'return-physical'
    $data=@{restored=$false;layoutKind='unverified'}
    # Inventory and return run in separate processes. Recheck the machine
    # record under the driver mutex before acting without a local journal.
    if($Request.checkRetained -and ($null -eq $script:state -or $script:state.phase -ne 'installed' -or
        (PackagePending) -or $Request.originalLayout -or $Request.appliedLayout)){return $data}
    $original=[string]$Request.originalLayout
    $applied=[string]$Request.appliedLayout
    if(-not $original -and $null -ne $script:state -and $script:state.originalRestoreDeferred) {
        $original=[string]$script:state.originalInstallLayout
        $applied=[string]$script:state.appliedInstallLayout
    }
    $device=RequireInstalled
    $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
    if(-not $monitor -and -not $device.enabled){$monitor=$script:state.monitorInstance}
    if(-not $monitor -or ($Request.monitorInstance -and $Request.monitorInstance -ne $monitor) -or
        ($script:state.monitorInstance -and $script:state.monitorInstance -ne $monitor)){
        $data.layoutKind='monitor-mismatch'
        return $data
    }
    if($Request.checkRetained -and $script:state.monitorInstance -ne $monitor){return $data}
    if(-not $original -and -not $applied -and $Request.checkRetained -and $device.enabled -and
        -not $script:state.originalRestoreDeferred -and $script:state.monitorInstance -eq $monitor -and
        [LLRemote.VirtualDisplayTopology]::SoleOwnedOutput($monitor)) {
        # Windows can start an already enabled adapter before the logon task.
        # Only reconcile a sole, positively identified LL output with its own
        # last physical snapshot. Never synthesize an applied mixed desktop.
        $original=[string]$script:state.lastPhysicalLayout
        $applied=[LLRemote.VirtualDisplayTopology]::Capture()
        if(($applied | ConvertFrom-Json).pathCount -ne 1){return $data}
    }
    if(-not $original -or -not $applied){return $data}
    if(-not [LLRemote.VirtualDisplayTopology]::ValidateAppliedForRestore($original,$applied,$monitor)){Fail 'applied-layout-invalid'}
    if($script:state.originalRestoreDeferred -and ($script:state.originalInstallLayout -cne $original -or
        $script:state.appliedInstallLayout -cne $applied)) {
        # A different portable directory may have started a newer session.
        $data.layoutKind='record-mismatch'
        return $data
    }
    # Only the protected machine record can authorize recovery from zero
    # outputs. Never trust a portable journal alone or a failed PnP query.
    $verifiedSession=-not (PackagePending) -and $script:state.originalRestoreDeferred -and
        $script:state.monitorInstance -eq $monitor -and ($Request.checkRetained -or $Request.monitorInstance -eq $monitor) -and
        $script:state.originalInstallLayout -ceq $original -and $script:state.appliedInstallLayout -ceq $applied -and
        ($applied | ConvertFrom-Json).pathCount -eq 1
    $disabled=$device.enabled -eq $false -and $device.configurationResult -eq 0 -and
        $device.problemCode -eq 22 -and $device.bootDisabled -eq $true
    $bootDisabled=$verifiedSession -and $disabled
    if($disabled -and -not $script:state.originalRestoreDeferred -and $Request.monitorInstance -eq $monitor -and
        $script:state.monitorInstance -eq $monitor -and $script:state.lastPhysicalLayout -and -not (PackagePending)) {
        # The machine transaction may have finished before LL could remove
        # its local journal. Never apply the old mode in this case.
        $current=[LLRemote.VirtualDisplayTopology]::InspectSession($original,$monitor) | ConvertFrom-Json
        if($current.kind -in @('physical','current') -and [LLRemote.VirtualDisplayTopology]::MatchesCurrent($current.layout)) {
            # The last completed layout may itself have been replaced after
            # shutdown. Only retire the local journal, never change that desktop.
            $data.layoutKind=$current.kind
            if($Request.deferOnly){$data.deferred=$true;$data.bootDisabled=$true;$data.completed=$true}
            return $data
        }
    }
    $live=$null
    if($verifiedSession -and ($bootDisabled -or ($device.enabled -and $device.configurationResult -eq 0))) {
        $live=[LLRemote.VirtualDisplayTopology]::InspectSession($original,$monitor) | ConvertFrom-Json
        $data.layoutKind=$live.kind
        if($bootDisabled -and $live.kind -in @('virtual','beside','mixed')){$data.layoutKind='conflict';return $data}
    }
    if($Request.deferOnly) {
        if(($bootDisabled -and $live.kind -eq 'empty') -or $live.kind -in @('virtual','physical','beside','current','mixed')) {
            # This exact session is already durable. A changed mode or a
            # temporarily unavailable capture need not pin the local journal.
            $data.deferred=$true
            $data.bootDisabled=$bootDisabled
        } elseif(-not $script:state.originalRestoreDeferred -and $device.enabled -and
            [LLRemote.VirtualDisplayTopology]::MatchesCurrent($applied)) {
            SaveDeferredLayout $original $applied
            $data.deferred=$true
        }
        return $data
    }
    if($Request.displayOff -or -not $CheckCapture){return $data}
    $useLive=$live.kind -in @('current','mixed')
    if($live.kind -eq 'mixed' -and -not $Request.closeOwned) {
        # A new monitor beside LL is not permission to rearrange a live stream.
        $data.conflict=$true
        return $data
    }
    if($Request.closeOwned -and $bootDisabled -and $live.kind -eq 'empty') {
        # Closing an already stopped device must not light up a stale target.
        $data.empty=$true
        return $data
    }
    if($live.kind -eq 'virtual') {
        # Stage and roll back using the live LL mode, never the stale one.
        $applied=$live.layout
    } elseif($live.kind -in @('beside','mixed')) {
        $original=$live.physical
    } elseif($live.kind -eq 'current' -or ($live.kind -eq 'physical' -and -not $bootDisabled)) {
        $original=$live.layout
    }
    $preferred=if($useLive){[string]$live.primary}else{[string]$script:state.preferredPhysicalIdentity}
    $targets=@(($original | ConvertFrom-Json).targetIdentities)
    if($targets -notcontains $preferred){$preferred=''}
    if($useLive) {
        # Pin the exact desktop we inspected. Never rebind the old snapshot
        # or activate an inactive target if a cable changes during the checks.
        $stage=@{ready=$true;layout=$live.layout;beside=($live.kind -eq 'mixed');keepCurrent=($live.kind -eq 'current')}
    } else {
        $stage=[LLRemote.VirtualDisplayTopology]::StagePhysicalReturn($original,$applied,$monitor,[bool]$Request.allowInactive,$bootDisabled) | ConvertFrom-Json
    }
    if($bootDisabled -and $stage.empty -and [LLRemote.VirtualDisplayTopology]::NoActivePaths()) {
        $data.empty=$true
        $data.applyFailed=[bool]$stage.applyFailed
    }
    if($stage.rebound){$data.rebound=$true}
    if(-not $stage.ready) {
        if($null -ne $stage.connected){$data.connected=[bool]$stage.connected}
        if($stage.conflict){$data.conflict=$true}
        return $data
    }
    $committed=$false
    $rollback=if($stage.staged){$applied}else{$null}
    try {
        if(-not (TestPhysicalCapture $monitor $preferred ($Request.wake -and -not $useLive))){return $data}
        if(-not [LLRemote.VirtualDisplayTopology]::MatchesCurrent($stage.layout)){return $data}
        if($stage.keepCurrent -and $bootDisabled) {
            # Windows already has a desktop. Only update LL's records.
            if(-not (TestPhysicalCapture $monitor $preferred $false)){return $data}
            $after=RequireInstalled
            if($after.configurationResult -ne 0 -or $after.enabled -ne $false -or $after.problemCode -ne 22 -or
                $after.bootDisabled -ne $true -or -not [LLRemote.VirtualDisplayTopology]::MatchesCurrent($stage.layout)){return $data}
            $script:state.lastPhysicalLayout=$stage.layout
            if($useLive){$script:state | Add-Member -NotePropertyName preferredPhysicalIdentity -NotePropertyValue $preferred -Force}
            ClearDeferredLayout
            $data.restored=$true
            $data.bootDisabled=$true
            return $data
        }
        if($stage.beside){$rollback=$stage.layout}
        if(-not $stage.keepCurrent) {
            $restored=[LLRemote.VirtualDisplayTopology]::Restore($original,$applied,$monitor,$false,$true,$true,$stage.layout) | ConvertFrom-Json
            if($restored.deferred){return $data}
            if(-not $restored.restored){FailNativeResult $restored 'display-restore-pending'}
        }
        # Removing a secondary output may renumber DISPLAYn or restart DXGI.
        if(-not (TestPhysicalCapture $monitor $preferred $false)){return $data}
        $expected=if($targets.Count -gt 0){$original}else{$stage.layout}
        if(-not [LLRemote.VirtualDisplayTopology]::MatchesCurrent($expected)){return $data}
        $device=RequireInstalled
        if($device.enabled) {
            RequireSafeDisable $monitor
            if(-not [LLRemote.VirtualDisplayTopology]::MatchesCurrent($expected)){return $data}
            [LLRemote.VirtualDisplayDevice]::Disable()
            $timer=[Diagnostics.Stopwatch]::StartNew()
            do {
                $after=RequireInstalled
                if(-not $after.enabled -and ($null -eq $after.problemCode -or $after.problemCode -eq 22)){break}
                if($timer.ElapsedMilliseconds -ge 2000){Fail 'display-restore-pending'}
                Start-Sleep -Milliseconds 150
            } while($true)
        }
        $committed=$true
        $data.bootDisabled=(RequireInstalled).bootDisabled
        $script:state.lastPhysicalLayout=if($targets.Count -gt 0){$original}else{[LLRemote.VirtualDisplayTopology]::CaptureWithout($monitor)}
        if($useLive){$script:state | Add-Member -NotePropertyName preferredPhysicalIdentity -NotePropertyValue $preferred -Force}
        ClearDeferredLayout
        $data.restored=$true
        return $data
    } finally {
        if(-not $committed -and $rollback) {
            if(-not [LLRemote.VirtualDisplayTopology]::RollbackPhysicalReturn($rollback,$stage.layout,$original,$monitor)){
                Fail 'display-restore-pending'
            }
        }
    }
}
function RemoveManaged([bool]$RecoverInstall, [bool]$Explicit = $false) {
    Phase 'cleanup-driver'
    if ($null -eq $script:state) { return }
    $device = OwnedDevice
    # Before binding, LL had no display output that could have changed the layout.
    if([string]::IsNullOrEmpty($script:state.appliedInstallLayout) -and ($null -eq $device -or [string]::IsNullOrEmpty($device.driverInf))) {
        $script:state.originalInstallLayout=$null
        $script:state.originalRestoreDeferred=$false
        WriteState
    }
    if ($null -ne $device -and $device.enabled) {
        if (-not $RecoverInstall) { Fail 'device-in-use' }
        # Recover a failed installation only after the original physical layout can be restored.
        if(-not (RestoreInstallLayout $Explicit)){ Fail 'display-restore-pending' }
        RequireSafeDisable
        [LLRemote.VirtualDisplayDevice]::Disable()
    }
    if ($null -ne $device) { [LLRemote.VirtualDisplayDevice]::Remove() }
    $script:state.deviceRegistered = $false
    WriteState
    if(-not (RestoreInstallLayout $Explicit)){ Fail 'display-restore-pending' }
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
    foreach($retired in @($script:state.retiredInf)) {
        if($null -eq $retired){continue}
        if($retired.name -notmatch '^oem[0-9]+\.inf$' -or $retired.hash -notmatch '^[a-fA-F0-9]{64}$'){Fail 'invalid-recovery-record'}
        $retiredPath=[IO.Path]::Combine($env:windir,'INF',$retired.name)
        if([IO.File]::Exists($retiredPath)) {
            if((Get-FileHash -LiteralPath $retiredPath -Algorithm SHA256).Hash -ne $retired.hash){Fail 'published-inf-changed'}
            [LLRemote.VirtualDisplayDevice]::Unstage($retired.name)
        }
        $script:state.retiredInf=@($script:state.retiredInf | Where-Object { $_.name -ne $retired.name })
        WriteState
    }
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
function ProtectBoot([switch]$StartDevice) {
    Phase 'protect-boot'
    $device=OwnedDevice
    if($null -eq $device -or -not $script:state.publishedInf -or $device.driverInf -ne $script:state.publishedInf) {
        Fail 'device-driver-mismatch'
    }
    [LLRemote.VirtualDisplayDevice]::PrepareBootPolicy($script:state.publishedInf,($StartDevice.IsPresent -and -not $device.enabled))
    $verified=OwnedDevice
    if($null -eq $verified -or $verified.driverInf -ne $script:state.publishedInf -or
        $verified.bootDisabled -ne $true){Fail 'boot-policy-unconfirmed'}
}
function CompleteInstallation([bool]$RebootRequired = $false) {
    $device=OwnedDevice
    if($null -eq $device -or [string]::IsNullOrEmpty($script:state.publishedInf) -or $device.driverInf -ne $script:state.publishedInf){ Fail 'driver-bind-mismatch' }
    ProtectBoot -StartDevice
    $monitor=WaitOwnedMonitor $RebootRequired
    $ready=OwnedDevice
    if($null -eq $ready -or -not $ready.enabled) {
        if($RebootRequired){ Fail 'driver-reboot-required' }
        Fail 'driver-not-ready'
    }
    if($ready.bootDisabled -ne $true){Fail 'boot-policy-unconfirmed'}
    $script:state.monitorInstance=$monitor
    $current=[LLRemote.VirtualDisplayTopology]::Capture()
    if(($current | ConvertFrom-Json).pathCount -eq 0) {
        Phase 'activate-display'
        $activated=[LLRemote.VirtualDisplayTopology]::Activate($monitor,1920,1080,60) | ConvertFrom-Json
        if(-not $activated.ok){ FailNativeResult $activated 'display-activation-failed' }
        $current=$activated.layout
    }
    $script:state.appliedInstallLayout=$current
    WriteState
    $restored=RestoreInstallLayout
    if($restored) {
        RequireSafeDisable
        Phase 'disable-device'
        [LLRemote.VirtualDisplayDevice]::Disable()
    }
    # An unavailable physical display does not invalidate a usable owned output.
    $script:state.phase='installed'
    $script:state.originalRestoreDeferred=-not $restored
    if($null -ne $script:state.PSObject.Properties['bindingFromInf']){ $script:state.bindingFromInf=$null }
    WriteState
}
function SwitchManagedPackage {
    # The caller has rejected live streams. Rebind only LL's exact device,
    # without removing it or requiring an unavailable original physical screen.
    $existing=OwnedDevice
    VerifyPackage $script:sourcePackage
    $configured=RegistryValue
    if(-not $script:state.registryApplied -or -not $configured.present -or $configured.kind -ne 'String' -or $configured.value -ne $script:state.configRoot){Fail 'foreign-driver-config'}
    $configFile=[IO.Path]::Combine($script:state.configRoot,'vdd_settings.xml')
    NoReparse $configFile
    if(-not [IO.File]::Exists($configFile) -or (Get-FileHash -LiteralPath $configFile -Algorithm SHA256).Hash -ne $script:state.configHash){Fail 'foreign-driver-config'}
    $script:preserveFailedInstall=$true
    if([string]::IsNullOrEmpty($script:state.originalInstallLayout)) {
        $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
        $script:state.originalInstallLayout=[LLRemote.VirtualDisplayTopology]::CaptureWithout($monitor)
        if(-not [LLRemote.VirtualDisplayTopology]::ValidateOriginalSnapshot($script:state.originalInstallLayout)){ Fail 'layout-invalid' }
        $script:state.lastPhysicalLayout=$script:state.originalInstallLayout
    }
    if($null -eq $script:state.PSObject.Properties['bindingFromInf']){ Add-Member -InputObject $script:state -MemberType NoteProperty -Name bindingFromInf -Value $existing.driverInf }
    elseif([string]::IsNullOrEmpty($script:state.bindingFromInf)){ $script:state.bindingFromInf=$existing.driverInf }
    if($null -eq $script:state.PSObject.Properties['retiredInf']){ Add-Member -InputObject $script:state -MemberType NoteProperty -Name retiredInf -Value @() }
    $script:state.phase='switching-package'
    WriteState
    $packageRoot=[IO.Path]::Combine($script:installRoot,'package')
    NoReparse $packageRoot
    [IO.Directory]::CreateDirectory($packageRoot) | Out-Null
    foreach($name in @('MttVDD.inf','MttVDD.cat','MttVDD.dll')){
        $destination=[IO.Path]::Combine($packageRoot,$name)
        NoReparse $destination
        [IO.File]::Copy([IO.Path]::Combine($script:sourcePackage,$name),$destination,$true)
    }
    VerifyPackage $packageRoot
    Phase 'stage-driver'
    $staged=[LLRemote.VirtualDisplayDevice]::Stage([IO.Path]::Combine($packageRoot,'MttVDD.inf'))
    $previousInf=$script:state.publishedInf
    $previousCreated=$script:state.createdInf
    if($staged.publishedInf -ne $script:state.publishedInf -and $script:state.createdInf -and -not [string]::IsNullOrEmpty($script:state.publishedInf)) {
        $oldInf=[IO.Path]::Combine($env:windir,'INF',$script:state.publishedInf)
        if($script:state.publishedInf -notmatch '^oem[0-9]+\.inf$'){ Fail 'invalid-published-inf' }
        if([IO.File]::Exists($oldInf) -and -not @($script:state.retiredInf | Where-Object { $_.name -eq $script:state.publishedInf }).Count){
            $script:state.retiredInf=@($script:state.retiredInf)+@(@{name=$script:state.publishedInf;hash=(Get-FileHash -LiteralPath $oldInf -Algorithm SHA256).Hash})
        }
    }
    $script:state.publishedInf=$staged.publishedInf
    $script:state.createdInf=($previousCreated -and $staged.publishedInf -eq $previousInf) -or $staged.created
    $script:state.version=$script:manifest.version
    WriteState
    if($null -eq $existing){
        Phase 'register-device'
        [LLRemote.VirtualDisplayDevice]::Register()
        $script:state.deviceRegistered=$true
        WriteState
    }
    Phase 'bind-driver'
    $reboot=[LLRemote.VirtualDisplayDevice]::Install($script:state.publishedInf)
    CompleteInstallation $reboot
}
function InstallManaged {
    Phase 'inspect-environment'
    if ($null -ne $script:state) {
        if(PackagePending){ SwitchManagedPackage; return }
        if ($script:state.phase -eq 'installed') { RequireInstalled | Out-Null; return }
        $existing=OwnedDevice
        if($null -ne $existing -and -not [string]::IsNullOrEmpty($script:state.publishedInf)) {
            VerifyPackage ([IO.Path]::Combine($script:installRoot,'package'))
            $reboot=$false
            if([string]::IsNullOrEmpty($existing.driverInf)){ Phase 'bind-driver'; $reboot=[LLRemote.VirtualDisplayDevice]::Install($script:state.publishedInf) }
            CompleteInstallation $reboot
            return
        }
        RemoveManaged $true ([bool]$request.explicitRestore)
    }
    if (@([LLRemote.VirtualDisplayDevice]::Enumerate()).Count -ne 0) { Fail 'foreign-driver-present' }
    $originalRegistry = RegistryValue
    if ($originalRegistry.keyPresent) { Fail 'foreign-driver-config' }
    VerifyPackage $script:sourcePackage
    Phase 'capture-layout'
    $originalLayout=[LLRemote.VirtualDisplayTopology]::Capture()
    if(-not [LLRemote.VirtualDisplayTopology]::ValidateOriginalSnapshot($originalLayout)){ Fail 'layout-invalid' }
    $initialMode=[LLRemote.VirtualDisplayTopology]::ModeFromSnapshot($originalLayout,'') | ConvertFrom-Json
    $physicalScale=$null
    try {$physicalScale=[LLRemote.VirtualDisplayTopology]::ScaleFromSnapshot($originalLayout,'') | ConvertFrom-Json} catch { }
    $xml=ModeConfigXml $initialMode
    ProtectDirectory
    $configRoot = [IO.Path]::Combine($script:installRoot,'config')
    $packageRoot = [IO.Path]::Combine($script:installRoot,'package')
    NoReparse $configRoot
    NoReparse $packageRoot
    $script:state = [pscustomobject]@{
        schema=1; version=$script:manifest.version; installRoot=$script:installRoot; configRoot=$configRoot;
        deviceInstance=$script:expectedInstance; monitorInstance=$null; phase='preparing'; deviceRegistered=$false;
        publishedInf=$null; createdInf=$false; registryApplied=$false; originalRegistry=$originalRegistry;
        originalInstallLayout=$originalLayout; appliedInstallLayout=$null; configHash=(ConfigHash $xml); lastPhysicalLayout=$originalLayout; originalRestoreDeferred=$false;
        physicalScale=$physicalScale; automaticMode=$initialMode
    }
    WriteState
    [IO.Directory]::CreateDirectory($packageRoot) | Out-Null
    [IO.Directory]::CreateDirectory($configRoot) | Out-Null
    foreach ($name in @('MttVDD.inf','MttVDD.cat','MttVDD.dll')) { [IO.File]::Copy([IO.Path]::Combine($script:sourcePackage,$name),[IO.Path]::Combine($packageRoot,$name),$true) }
    VerifyPackage $packageRoot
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
    $reboot = [LLRemote.VirtualDisplayDevice]::Install($script:state.publishedInf)
    CompleteInstallation $reboot
}
function CurrentStatus {
    $all = @([LLRemote.VirtualDisplayDevice]::Enumerate())
    $owned = @($all | Where-Object { $_.instanceId -eq $script:expectedInstance })
    $managed = $null -ne $script:state -and $owned.Count -eq 1 -and
        ($script:state.phase -ne 'installed' -or ($owned[0].driverInf -and $script:state.publishedInf)) -and
        ($owned[0].driverInf -eq $script:state.publishedInf -or [string]::IsNullOrEmpty($owned[0].driverInf) -or
        (-not [string]::IsNullOrEmpty($script:state.bindingFromInf) -and $owned[0].driverInf -eq $script:state.bindingFromInf))
    $monitor = $null
    if ($managed -and $owned[0].enabled) { $monitor = [LLRemote.VirtualDisplayDevice]::FindMonitor() }
    # Count compatible adapters, including disabled instances. Neither monitor
    # history nor the number of staged INF files is a count of LL devices.
    return @{
        driverInstalled=($all.Count -gt 0); driverManaged=$managed; compatibleDeviceCount=$all.Count
        llDevicePresent=($owned.Count -gt 0)
        deviceInstance=$(if($managed){$script:expectedInstance}else{$null}); monitorInstance=$monitor
        recoveryPending=($null -ne $script:state -and ($script:state.phase -ne 'installed' -or (PackagePending)))
        deviceEnabled=($managed -and $owned[0].enabled)
        bootDisabled=$(if($managed -and $all.Count -eq 1){$owned[0].bootDisabled}else{$null})
        originalRestoreDeferred=($null -ne $script:state -and [bool]$script:state.originalRestoreDeferred)
        driverRelease=$script:manifest.version; windowsBuild=$script:windowsBuild
    }
}
function CapturePhysicalLayout {
    Phase 'capture-layout'
    $monitor=$null
    $device=$null
    if($null -ne $script:state -and $script:state.phase -eq 'installed') {
        $device=OwnedDevice
        if($null -ne $device -and $device.enabled) {
            $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
            if([string]::IsNullOrEmpty($monitor)){ Fail 'monitor-identity-unavailable' }
        }
    }
    $layout=[LLRemote.VirtualDisplayTopology]::CaptureWithout($monitor)
    $parsed=$layout | ConvertFrom-Json
    $preserved=$null
    $livePrimary=$null
    if($null -ne $script:state){$preserved=$script:state.lastPhysicalLayout}
    if($null -ne $script:state -and $script:state.originalRestoreDeferred -and -not [string]::IsNullOrEmpty($script:state.originalInstallLayout)) {
        if(-not [LLRemote.VirtualDisplayTopology]::ValidateOriginalSnapshot($script:state.originalInstallLayout)){Fail 'layout-invalid'}
        if(($script:state.originalInstallLayout | ConvertFrom-Json).pathCount -gt 0){$preserved=$script:state.originalInstallLayout}
        # A temporary DXGI failure at logon may have left the previous session
        # pending. A stopped LL device cannot have created this new desktop.
        # Capture it for the next switch without discarding the pending backup.
        if($parsed.pathCount -gt 0 -and $device.enabled -eq $false -and $device.configurationResult -eq 0 -and
            $device.problemCode -eq 22 -and $device.bootDisabled -eq $true -and $script:state.monitorInstance -and
            -not (PackagePending)) {
            $live=[LLRemote.VirtualDisplayTopology]::InspectSession($script:state.originalInstallLayout,$script:state.monitorInstance) | ConvertFrom-Json
            if($live.kind -notin @('current','physical') -or -not [LLRemote.VirtualDisplayTopology]::MatchesCurrent($layout)) {Fail 'topology-conflict'}
            $livePrimary=$live.primary
            $preserved=$null
        }
    }
    if(-not [string]::IsNullOrEmpty($preserved) -and ($parsed.pathCount -eq 0 -or ($script:state.originalRestoreDeferred -and ($preserved | ConvertFrom-Json).pathCount -gt 0))) {
        if(-not [LLRemote.VirtualDisplayTopology]::ValidateOriginalSnapshot($preserved)){ Fail 'layout-invalid' }
        return @{layout=$preserved;fallback=$true;empty=($parsed.pathCount -eq 0)}
    }
    if(-not [LLRemote.VirtualDisplayTopology]::ValidateOriginalSnapshot($layout)){ Fail 'layout-invalid' }
    $outputName=$null
    $sourceIdentity=$null
    if($null -ne $script:state -and $script:state.phase -eq 'installed') {
        $script:state.lastPhysicalLayout=$layout
        if($livePrimary){$script:state | Add-Member -NotePropertyName preferredPhysicalIdentity -NotePropertyValue $livePrimary -Force}
        $preferred=$script:state.PSObject.Properties['preferredPhysicalIdentity']
        try {
            $scale=[LLRemote.VirtualDisplayTopology]::ScaleFromSnapshot($layout,[string]$preferred.Value) | ConvertFrom-Json
            if($null -ne $scale.scalePercent){$script:state | Add-Member -MemberType NoteProperty -Name physicalScale -Value $scale -Force}
            if($scale.sourceIdentity) {
                $sourceIdentity=$scale.sourceIdentity
                $outputName=[LLRemote.VirtualDisplayTopology]::GetOutput($sourceIdentity)
            }
        } catch { }
        WriteState
    }
    return @{layout=$layout;fallback=$false;outputName=$outputName;sourceIdentity=$sourceIdentity;empty=($parsed.pathCount -eq 0)}
}
function ReadOwnedModeConfig {
    $configured=RegistryValue
    if(-not $script:state.registryApplied -or -not $configured.present -or $configured.kind -ne 'String' -or $configured.value -ne $script:state.configRoot){Fail 'foreign-driver-config'}
    $file=[IO.Path]::Combine($script:state.configRoot,'vdd_settings.xml')
    NoReparse $file
    if(-not [IO.File]::Exists($file)){Fail 'foreign-driver-config'}
    $hash=(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
    $previous=$script:state.PSObject.Properties['previousConfigHash']
    if($hash -ne $script:state.configHash -and ($null -eq $previous -or $hash -ne $previous.Value)){Fail 'foreign-driver-config'}
    return @{file=$file;hash=$hash;xml=[IO.File]::ReadAllText($file)}
}
function ModeConfigXml($Mode,[string]$RenderAdapter='') {
    $xml=[xml]$script:configXml
    if($RenderAdapter) {
        # VDD uses the DXGI description verbatim. A default GPU on a hybrid
        # laptop can belong to a different vendor than the running encoder.
        if($RenderAdapter.Length -gt 127 -or $RenderAdapter -match '[\x00-\x1f]' -or
            [string]::IsNullOrWhiteSpace($RenderAdapter)){ Fail 'invalid-render-adapter' }
        $xml.SelectSingleNode('/vdd_settings/gpu/friendlyname').InnerText=$RenderAdapter
    }
    $rates=@([double]$Mode.refreshRate)
    foreach($compatible in @(60.0,30.0)){if($compatible -le [double]$Mode.refreshRate -and $rates -notcontains $compatible){$rates+=$compatible}}
    foreach($rate in $rates | Sort-Object -Descending) {
        $existing=@($xml.vdd_settings.resolutions.resolution | Where-Object {[int]$_.width -eq [int]$Mode.width -and [int]$_.height -eq [int]$Mode.height -and [Math]::Abs([double]::Parse($_.refresh_rate,[Globalization.CultureInfo]::InvariantCulture)-$rate) -lt 0.0001})
        foreach($node in $existing){$xml.vdd_settings.resolutions.RemoveChild($node) | Out-Null}
        $entry=$xml.CreateElement('resolution')
        foreach($item in @(@('width',[string]$Mode.width),@('height',[string]$Mode.height),@('refresh_rate',$rate.ToString('0.####',[Globalization.CultureInfo]::InvariantCulture)))) {
            $node=$xml.CreateElement($item[0]);$node.InnerText=$item[1];$entry.AppendChild($node) | Out-Null
        }
        $xml.vdd_settings.resolutions.AppendChild($entry) | Out-Null
    }
    $preferred=@($xml.vdd_settings.resolutions.resolution | Where-Object {[int]$_.width -eq [int]$Mode.width -and [int]$_.height -eq [int]$Mode.height -and $rates -contains [double]::Parse($_.refresh_rate,[Globalization.CultureInfo]::InvariantCulture)} | Sort-Object {[double]::Parse($_.refresh_rate,[Globalization.CultureInfo]::InvariantCulture)})
    foreach($entry in $preferred){$xml.vdd_settings.resolutions.PrependChild($entry) | Out-Null}
    # Start the driver on a compatible mode at the original resolution; the
    # activation step separately tries the original higher refresh rate.
    $startup=[Math]::Min(60.0,[double]$Mode.refreshRate)
    foreach($entry in $preferred){if([Math]::Abs([double]::Parse($entry.refresh_rate,[Globalization.CultureInfo]::InvariantCulture)-$startup) -lt 0.0001){$xml.vdd_settings.resolutions.PrependChild($entry) | Out-Null;break}}
    return $xml.OuterXml
}
function ConfigureAutomaticMode([string]$Layout) {
    Phase 'configure-display-mode'
    $device=RequireInstalled
    $owned=ReadOwnedModeConfig
    $preferred=$script:state.PSObject.Properties['preferredPhysicalIdentity']
    $mode=[LLRemote.VirtualDisplayTopology]::ModeFromSnapshot($Layout,[string]$preferred.Value) | ConvertFrom-Json
    $scale=$script:state.PSObject.Properties['physicalScale']
    $wantedScale=$null
    if($null -ne $scale -and $scale.Value.sourceIdentity -eq $mode.sourceIdentity){$wantedScale=$scale.Value.scalePercent}
    if($null -eq $wantedScale) {
        try {
            $readScale=[LLRemote.VirtualDisplayTopology]::ScaleFromSnapshot($Layout,$mode.sourceIdentity) | ConvertFrom-Json
            if($null -ne $readScale.scalePercent) {
                $wantedScale=$readScale.scalePercent
                $script:state | Add-Member -MemberType NoteProperty -Name physicalScale -Value $readScale -Force
                WriteState
            }
        } catch { }
    }
    $renderAdapter=''
    if($request.renderAdapter) {
        if(-not $mode.sourceIdentity -or $request.sourceIdentity -ne $mode.sourceIdentity -or
            -not $request.physicalOutput -or
            [LLRemote.VirtualDisplayTopology]::GetOutput($mode.sourceIdentity) -ne $request.physicalOutput) {
            Fail 'topology-conflict'
        }
        $renderAdapter=[string]$request.renderAdapter
    } elseif($mode.sourceIdentity -and $script:state.automaticMode.sourceIdentity -eq $mode.sourceIdentity) {
        # No live DXGI mapping when the original screen is already asleep.
        # Only keep a previous binding from the verified, owned configuration.
        $previousAdapter=([xml]$owned.xml).SelectSingleNode('/vdd_settings/gpu/friendlyname')
        if($previousAdapter -and $previousAdapter.InnerText -ne 'default'){$renderAdapter=$previousAdapter.InnerText}
    }
    $desired=ModeConfigXml $mode $renderAdapter
    if($device.enabled -and $owned.xml -ne $desired) {
        # Idle setup may reload our output while a physical desktop remains usable.
        # A streaming/sole virtual output keeps its loaded modes.
        $canReload=$false
        if($null -ne $request -and $request.allowReload) {
            $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
            $probe=[LLRemote.VirtualDisplayTopology]::ProbePhysical($monitor,[string]$request.preferredOutput,[bool]$request.displayOff) | ConvertFrom-Json
            $canReload=[bool]$probe.physicalAvailable
        }
        if($canReload){RequireSafeDisable;[LLRemote.VirtualDisplayDevice]::Disable();$device.enabled=$false}
    }
    if($device.enabled -and $owned.xml -ne $desired) {
        $loadedXml=[xml]$owned.xml
        $compatible=@($loadedXml.vdd_settings.resolutions.resolution | Where-Object {
            [int]$_.width -eq $mode.width -and [int]$_.height -eq $mode.height -and
            [double]::Parse($_.refresh_rate,[Globalization.CultureInfo]::InvariantCulture) -le [double]$mode.refreshRate
        } | Sort-Object { [double]::Parse($_.refresh_rate,[Globalization.CultureInfo]::InvariantCulture) } -Descending)
        $loaded=$script:state.PSObject.Properties['automaticMode']
        $pending=$script:state.PSObject.Properties['previousConfigHash']
        if($compatible.Count -gt 0 -and ($null -eq $pending -or [string]::IsNullOrEmpty($pending.Value))) {
            $mode.refreshRate=[double]::Parse($compatible[0].refresh_rate,[Globalization.CultureInfo]::InvariantCulture)
            $mode.reason='loaded-refresh-fallback'
        } elseif($null -ne $loaded -and $owned.hash -eq $script:state.configHash -and ($null -eq $pending -or [string]::IsNullOrEmpty($pending.Value))) {
            $mode=$loaded.Value;$mode.reason='resolution-reload-deferred'
        } else {$mode=[pscustomobject]@{width=1920;height=1080;refreshRate=60.0;reason='resolution-reload-deferred'}}
        $mode | Add-Member -MemberType NoteProperty -Name scalePercent -Value $wantedScale -Force
        return $mode
    }
    if($owned.xml -ne $desired) {
        $temporary=$owned.file+'.tmp';NoReparse $temporary
        [IO.File]::WriteAllText($temporary,$desired,(New-Object Text.UTF8Encoding($false)))
        $hash=(Get-FileHash -LiteralPath $temporary -Algorithm SHA256).Hash
        $script:state | Add-Member -MemberType NoteProperty -Name previousConfigHash -Value $owned.hash -Force
        $script:state.configHash=$hash
        WriteState
        Phase 'configure-display-mode'
        [IO.File]::Replace($temporary,$owned.file,[System.Management.Automation.Language.NullString]::Value)
    }
    $script:state | Add-Member -MemberType NoteProperty -Name previousConfigHash -Value $null -Force
    $mode | Add-Member -MemberType NoteProperty -Name scalePercent -Value $wantedScale -Force
    $script:state | Add-Member -MemberType NoteProperty -Name automaticMode -Value $mode -Force
    WriteState
    return $mode
}
function ActivateConfiguredMode([string]$Monitor,$Mode) {
    $owned=ReadOwnedModeConfig
    $xml=[xml]$owned.xml
    $width=[int]$Mode.width;$height=[int]$Mode.height;$refresh=[double]$Mode.refreshRate
    $rates=@($xml.vdd_settings.resolutions.resolution | Where-Object {[int]$_.width -eq $width -and [int]$_.height -eq $height} | ForEach-Object {[double]::Parse($_.refresh_rate,[Globalization.CultureInfo]::InvariantCulture)})
    if(@($rates | Where-Object {[Math]::Abs($_-$refresh) -lt 0.0001}).Count -eq 0){Fail 'unsupported-display-mode'}
    $result=[LLRemote.VirtualDisplayTopology]::Activate($Monitor,$width,$height,$refresh,[bool]$Mode.onlyIfEmpty) | ConvertFrom-Json
    $reason=[string]$Mode.modeReason
    if(-not $result.ok -and $result.error -in @('virtual-mode-not-applied','virtual-mode-invalid','display-validation-failed','display-apply-failed')) {
        foreach($compatible in @(60.0,30.0) | Where-Object {$_ -lt $refresh -and $rates -contains $_}) {
            $result=[LLRemote.VirtualDisplayTopology]::Activate($Monitor,$width,$height,$compatible,[bool]$Mode.onlyIfEmpty) | ConvertFrom-Json
            $refresh=$compatible;$reason='driver-refresh-fallback'
            if($result.ok){break}
            if($result.error -notin @('virtual-mode-not-applied','virtual-mode-invalid','display-validation-failed','display-apply-failed')){break}
        }
    }
    if($Mode.onlyIfEmpty -and $result.error -eq 'physical-returned'){return @{physicalReturned=$true}}
    if(-not $result.ok){FailNativeResult $result 'display-activation-failed'}
    $scale=@{scalePercent=$null;scaleMatched=$false;scaleReason='physical-scale-unavailable'}
    try {$scale=[LLRemote.VirtualDisplayTopology]::ApplyScale($Monitor,$Mode.scalePercent) | ConvertFrom-Json} catch {$scale.scaleReason='scale-not-applied'}
    return @{outputName=$result.outputName;layout=$result.layout;width=$width;height=$height;refreshRate=$refresh;reason=$reason;
        scalePercent=$scale.scalePercent;scaleMatched=$scale.scaleMatched;scaleReason=$scale.scaleReason;requestedScalePercent=$Mode.scalePercent}
}
function RecoverDisplay([bool]$Explicit, [bool]$DisableDevice) {
    if($null -eq $script:state){ return }
    if($script:state.phase -ne 'installed') {
        $device=OwnedDevice
        if($DisableDevice -and $null -ne $device -and -not [string]::IsNullOrEmpty($script:state.publishedInf) -and ($device.driverInf -eq $script:state.publishedInf -or $device.driverInf -eq $script:state.bindingFromInf)) {
            # Only Root's explicit feature-OFF path sets DisableDevice.
            if($device.enabled){ RequireSafeDisable -IncompleteInstall; Phase 'disable-device'; [LLRemote.VirtualDisplayDevice]::Disable() }
            $script:state.phase='installed'
            $script:state.originalRestoreDeferred=-not [string]::IsNullOrEmpty($script:state.originalInstallLayout)
            WriteState
            return
        }
        RemoveManaged $true $Explicit
        return
    }
    $device=RequireInstalled
    if($DisableDevice) {
        if(-not $device.enabled){ return }
        $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
        if(-not $monitor -or ($script:state.monitorInstance -and $monitor -ne $script:state.monitorInstance)){Fail 'monitor-identity-invalid'}
        $nonOwned=[LLRemote.VirtualDisplayTopology]::CaptureWithout($monitor)
        $hasOther=[LLRemote.VirtualDisplayTopology]::ValidateSnapshot($nonOwned)
        if(-not $hasOther -and [bool]$script:state.originalRestoreDeferred) {
            if(-not (RestoreInstallLayout $Explicit)){Fail 'display-restore-pending'}
        }
        RequireSafeDisable $monitor
        Phase 'disable-device'
        # Root rejects live streams before requesting explicit feature OFF.
        [LLRemote.VirtualDisplayDevice]::Disable()
        if($hasOther) {
            # Retain the recovery record through the final identity check and disable.
            $script:state.lastPhysicalLayout=$nonOwned
            ClearDeferredLayout
        }
        return
    }
    if([bool]$script:state.originalRestoreDeferred -and $device.enabled) {
        $restored=RestoreInstallLayout $Explicit
        if($restored){ RequireSafeDisable; Phase 'disable-device'; [LLRemote.VirtualDisplayDevice]::Disable() }
    }
}

try {
    $inputJson=if($CheckCapture){[Console]::In.ReadLine()}else{[Console]::In.ReadToEnd()}
    $request = $inputJson | ConvertFrom-Json
    if ($request.operation -notin @('status','plan','probe','wake','configure-mode','install','remove','recover','protect-boot','enable','disable','capture','activate','restore','return-physical','use-current-desktop','virtual-output','refresh-virtual','refresh-physical')) { Fail 'invalid-operation' }
    Phase 'load-native'
    $scriptDirectory = NormalPath $PSScriptRoot
    Add-Type -TypeDefinition ([IO.File]::ReadAllText([IO.Path]::Combine($scriptDirectory,'VirtualDisplayDevice.cs')))
    Add-Type -TypeDefinition ([IO.File]::ReadAllText([IO.Path]::Combine($scriptDirectory,'VirtualDisplayTopology.cs'))) -ReferencedAssemblies 'System.Web.Extensions','System.Core'
    $buildKey=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SOFTWARE\Microsoft\Windows NT\CurrentVersion')
    try { $script:windowsBuild=[int]$buildKey.GetValue('CurrentBuildNumber') } finally { if($null -ne $buildKey){$buildKey.Close()} }
    $script:packageSelection=SelectDisplayPackage $script:windowsBuild
    $script:manifest = [IO.File]::ReadAllText([IO.Path]::Combine($scriptDirectory,$script:packageSelection.manifest)) | ConvertFrom-Json
    if ($script:manifest.schema -ne 1 -or $script:manifest.version -ne $script:packageSelection.version) { Fail 'invalid-package-manifest' }
    $script:installRoot = [IO.Path]::Combine((NormalPath $env:ProgramData),'LLRemote','VirtualDisplayDriver')
    $script:stateFile = [IO.Path]::Combine($script:installRoot,'state.json')
    NoReparse $script:installRoot
    $script:mutex = New-Object Threading.Mutex($false,'Global\LLRemote-VirtualDisplayDriver-v1')
    try { $script:lease = $script:mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $script:lease=$true }
    if (-not $script:lease) { Fail 'busy' }
    Phase 'read-state'
    $script:state=ReadState
    if($request.operation -in @('install','remove','protect-boot','enable','disable','configure-mode','activate','restore','return-physical','use-current-desktop','refresh-virtual','refresh-physical') -or ($request.operation -eq 'recover' -and $null -ne $script:state -and ($script:state.phase -ne 'installed' -or [bool]$script:state.originalRestoreDeferred -or [bool]$request.disableDevice))) {
        Phase 'admin-check'
        if(-not (IsAdministrator)) { Fail 'administrator-required' }
    }
    $data=$null
    switch ($request.operation) {
        'status' { Phase 'inspect-environment'; $data=CurrentStatus }
        'plan' {
            $resourceRoot=NormalPath $request.resourceRoot
            $script:sourcePackage=[IO.Path]::Combine($resourceRoot,'component-tools','VirtualDisplayDriver')
            if($script:packageSelection.directory){ $script:sourcePackage=[IO.Path]::Combine($script:sourcePackage,$script:packageSelection.directory) }
            if([IO.File]::Exists([IO.Path]::Combine($resourceRoot,'MttVDD.inf'))) { $script:sourcePackage=$resourceRoot }
            VerifyPackage $script:sourcePackage
            $all=@([LLRemote.VirtualDisplayDevice]::Enumerate())
            $conflicting=@($all | Where-Object { $_.instanceId -ne $script:expectedInstance -or $null -eq $script:state }).Count -gt 0
            $registry=RegistryValue
            $layout=[LLRemote.VirtualDisplayTopology]::Capture() | ConvertFrom-Json
            $data=@{ packageVerified=$true; signatureVerified=$true; conflictingVdd=$conflicting; registryConflict=($registry.keyPresent -and $null -eq $script:state); physicalLayoutAvailable=($layout.pathCount -gt 0); requiresAdministrator=$true; administrator=(IsAdministrator); version=$script:manifest.version }
        }
        'capture' { $data=CapturePhysicalLayout }
        'configure-mode' { $data=ConfigureAutomaticMode ([string]$request.originalLayout) }
        'probe' {
            Phase 'probe-display'
            $monitor=$null
            if($null -ne $script:state) {
                $device=OwnedDevice
                if($null -ne $device -and $device.enabled){$monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()}
                if([string]::IsNullOrEmpty($monitor)){$monitor=$script:state.monitorInstance}
            }
            $data=[LLRemote.VirtualDisplayTopology]::ProbePhysical($monitor,[string]$request.preferredOutput,[bool]$request.displayOff) | ConvertFrom-Json
            if($null -ne $script:state -and $script:state.phase -eq 'installed' -and $data.physicalAvailable -and -not $script:state.originalRestoreDeferred -and $data.physicalCount -gt 0) {
                if($script:state.lastPhysicalLayout -ne $data.physicalLayout -or $script:state.preferredPhysicalIdentity -ne $data.preferredIdentity) {
                    $script:state.lastPhysicalLayout=$data.physicalLayout
                    $script:state | Add-Member -MemberType NoteProperty -Name preferredPhysicalIdentity -Value $data.preferredIdentity -Force
                    WriteState
                }
                $previousScale=$script:state.PSObject.Properties['physicalScale']
                if($null -ne $data.scalePercent -and ($null -eq $previousScale -or $previousScale.Value.sourceIdentity -ne $data.preferredIdentity -or $previousScale.Value.scalePercent -ne $data.scalePercent)) {
                    $script:state | Add-Member -MemberType NoteProperty -Name physicalScale -Value ([pscustomobject]@{sourceIdentity=$data.preferredIdentity;scalePercent=$data.scalePercent}) -Force
                    WriteState
                }
                $mode=[LLRemote.VirtualDisplayTopology]::ModeFromSnapshot($data.physicalLayout,$data.preferredIdentity) | ConvertFrom-Json
                $data | Add-Member -MemberType NoteProperty -Name mode -Value $mode
            }
        }
        'wake' {
            Phase 'wake-physical'
            $monitor=if($null -ne $script:state){[string]$script:state.monitorInstance}else{''}
            $selection=[LLRemote.VirtualDisplayTopology]::ProbePhysical($monitor,[string]$request.preferredOutput,$true) | ConvertFrom-Json
            $data=@{requested=((-not [string]::IsNullOrEmpty($selection.preferredIdentity)) -and [LLRemote.VirtualDisplayTopology]::WakePhysical([string]$selection.outputName))}
        }
        'install' {
            $resourceRoot=NormalPath $request.resourceRoot
            $script:sourcePackage=[IO.Path]::Combine($resourceRoot,'component-tools','VirtualDisplayDriver')
            if($script:packageSelection.directory){ $script:sourcePackage=[IO.Path]::Combine($script:sourcePackage,$script:packageSelection.directory) }
            if ([IO.File]::Exists([IO.Path]::Combine($resourceRoot,'MttVDD.inf'))) { $script:sourcePackage=$resourceRoot }
            InstallManaged
            $data=CurrentStatus
        }
        'remove' { $recover=$null -ne $script:state -and $script:state.phase -ne 'installed'; RemoveManaged $recover ([bool]$request.explicitRestore); $data=CurrentStatus }
        'recover' { RecoverDisplay ([bool]$request.explicitRestore) ([bool]$request.disableDevice); $data=CurrentStatus; $data.deferred=[bool]$data.originalRestoreDeferred }
        'protect-boot' {
            RequireInstalled | Out-Null
            if(PackagePending){Fail 'driver-not-ready'}
            ProtectBoot
            $data=@{bootDisabled=$true}
        }
        'enable' {
            Phase 'enable-device'
            RequireInstalled | Out-Null
            if(PackagePending){Fail 'driver-not-ready'}
            if($request.onlyIfEmpty -and -not [LLRemote.VirtualDisplayTopology]::NoActivePaths()) {
                $data=@{physicalReturned=$true}
                break
            }
            ProtectBoot -StartDevice
            $monitor=WaitOwnedMonitor
            $ready=OwnedDevice
            if($null -eq $ready -or -not $ready.enabled){ Fail 'driver-not-ready' }
            if($ready.bootDisabled -ne $true){ Fail 'boot-policy-unconfirmed' }
            $script:state.monitorInstance=$monitor
            WriteState
            $data=@{deviceInstance=$script:expectedInstance;monitorInstance=$monitor;bootDisabled=$true}
        }
        'disable' {
            Phase 'disable-device'
            $device=OwnedDevice
            if ($null -ne $device -and $device.enabled) { RequireSafeDisable; [LLRemote.VirtualDisplayDevice]::Disable() }
            $data=@{ disabled=$true }
        }
        'activate' {
            Phase 'activate-display'
            $ready=RequireInstalled
            if((PackagePending) -or -not $ready.enabled -or $ready.bootDisabled -ne $true){Fail 'boot-policy-unconfirmed'}
            $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
            if ([string]::IsNullOrEmpty($monitor)) { Fail 'monitor-not-ready' }
            if($request.monitorInstance -and $monitor -ne $request.monitorInstance){Fail 'monitor-identity-invalid'}
            $data=ActivateConfiguredMode $monitor $request
            if($request.originalLayout -and -not $data.physicalReturned) {
                RememberActiveLayout ([string]$request.originalLayout) ([string]$data.layout) $monitor
            }
        }
        { $_ -in @('virtual-output','refresh-virtual') } {
            Phase 'probe-display'
            $device=RequireInstalled
            $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
            $data=@{outputName=$null}
            if($device.enabled -and $monitor -and $monitor -eq $request.monitorInstance) {
                if ($request.operation -eq 'refresh-virtual') {
                    Phase 'refresh-virtual'
                    $data.outputName=[LLRemote.VirtualDisplayTopology]::RefreshOwnedOutput($monitor,[string]$request.appliedLayout)
                } else {
                    $data.outputName=[LLRemote.VirtualDisplayTopology]::SoleOwnedOutput($monitor)
                }
            }
        }
        'use-current-desktop' { $data=UseCurrentDesktop ([bool]$request.explicit) }
        'return-physical' { $data=ReturnPhysicalDisplay $request }
        'refresh-physical' {
            Phase 'refresh-physical'
            $device=RequireInstalled
            $data=@{outputName=$null}
            if($device.enabled -eq $false -and -not $script:state.originalRestoreDeferred -and
                $request.monitorInstance -and $script:state.monitorInstance -eq $request.monitorInstance -and
                [LLRemote.VirtualDisplayTopology]::MatchesCurrent([string]$script:state.lastPhysicalLayout)) {
                $data.outputName=[LLRemote.VirtualDisplayTopology]::RefreshReturnedOutput(
                    [string]$request.monitorInstance,[string]$request.originalLayout)
            }
        }
        'restore' {
            Phase 'restore-display'
            RequireInstalled | Out-Null
            $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
            if([string]::IsNullOrEmpty($monitor)){ $monitor=$script:state.monitorInstance }
            if($request.monitorInstance -and $request.monitorInstance -ne $monitor){Fail 'monitor-identity-invalid'}
            $result=[LLRemote.VirtualDisplayTopology]::Restore([string]$request.originalLayout,[string]$request.appliedLayout,$monitor,[bool]$request.explicitRestore,$true) | ConvertFrom-Json
            if($result.deferred) { SaveDeferredLayout ([string]$request.originalLayout) ([string]$request.appliedLayout) }
            elseif($result.restored) { $script:state.lastPhysicalLayout=[string]$request.originalLayout; ClearDeferredLayout }
            $disabled=$false
            if([bool]$request.disableDevice -and ($result.restored -or $result.deferred)) {
                $device=OwnedDevice
                if($null -ne $device -and $device.enabled){ RequireSafeDisable; Phase 'disable-device'; [LLRemote.VirtualDisplayDevice]::Disable() }
                $disabled=$true
            }
            $data=@{restored=[bool]$result.restored;deferred=[bool]$result.deferred;conflict=[bool]$result.conflict;error=$result.error;disabled=$disabled}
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
    if ($errorObject.GetType().FullName -eq 'LLRemote.VirtualDisplayTopology+DisplayFailure' -and $errorObject.Native -ne 0) {
        $win32=([long]$errorObject.Native -band 4294967295)
    }
    elseif ($errorObject -is [ComponentModel.Win32Exception]) { $win32=([long]$errorObject.NativeErrorCode -band 4294967295) }
    elseif (($hresult -band 4294901760) -eq 2147942400) { $win32=$hresult -band 65535 }
    if($exceptionType -eq 'PrivilegeNotHeldException'){ $code='privilege-not-held' }
    elseif($exceptionType -eq 'UnauthorizedAccessException'){ $code='access-denied' }
    $driverDiagnostic=$null
    try {
        $ownedDiagnostic=@([LLRemote.VirtualDisplayDevice]::Enumerate() | Where-Object { $_.instanceId -eq $script:expectedInstance })
        if($ownedDiagnostic.Count -eq 1){ $driverDiagnostic=@{problemCode=$ownedDiagnostic[0].problemCode;problemStatus=$ownedDiagnostic[0].problemStatus;statusCode=$ownedDiagnostic[0].statusCode;configurationResult=$ownedDiagnostic[0].configurationResult} }
    } catch { }
    if ($null -ne $request -and $request.operation -eq 'install' -and $null -ne $script:state -and -not $script:preserveFailedInstall) {
        try { RemoveManaged $true } catch { }
    }
    $response=@{ ok=$false;code=$code;phase=$failedPhase;exceptionType=$exceptionType;hresult=$hresult;recoveryPending=($null -ne $script:state) }
    if($null -ne $driverDiagnostic){$response.device=$driverDiagnostic}
    if($null -ne $script:windowsBuild){$response.windowsBuild=$script:windowsBuild}
    if($null -ne $script:manifest){$response.driverRelease=$script:manifest.version}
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
