param()
$ErrorActionPreference='Stop'
$testWorkspace=[IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot,'..'))
$testRoot=[IO.Path]::Combine($testWorkspace,'.work','virtual-display-evaluation','win10-compat-fixture')
[IO.Directory]::CreateDirectory($testRoot) | Out-Null
Add-Type -TypeDefinition @'
using System;
namespace LLRemote {
 public sealed class MockDevice { public string instanceId="ROOT\\LLREMOTE_VIRTUALDISPLAY\\0000"; public string driverInf; public bool enabled,bootDisabled; public uint problemCode=0,configurationResult=0; }
 public sealed class MockStage { public string publishedInf="oem8.inf"; public bool created; }
 public static class VirtualDisplayDevice {
  public static string Bound="oem7.inf", Selected;
  public static bool Enabled, StageCreated=true, FailInstall, Missing;
  public static int Installs,Disables,Registers;
  public static bool Protected;
  public static MockDevice[] Enumerate(){return Missing?new MockDevice[0]:new[]{new MockDevice{driverInf=Bound,enabled=Enabled,bootDisabled=Protected}};}
  public static void Register(){Missing=false;Bound=null;Enabled=false;Registers++;}
  public static MockStage Stage(string path){return new MockStage{created=StageCreated};}
  public static bool Install(string inf){Installs++;Selected=inf;if(FailInstall)throw new InvalidOperationException("fixture-bind-failed");Bound=inf;return false;}
  public static string FindMonitor(){return Enabled?"DISPLAY\\OWN\\1":null;}
  public static void PrepareBootPolicy(string inf,bool enable){if(inf!=Bound)throw new Exception("wrong binding");if(enable)Enabled=true;Protected=true;}
  public static void Disable(){Enabled=false;Disables++;}
 }
 public static class VirtualDisplayTopology {
  public static int Count;
  public const string Empty="{\"schema\":1,\"pathCount\":0,\"targetIdentities\":[],\"semantic\":[]}";
  public const string Own="{\"schema\":1,\"pathCount\":1,\"targetIdentities\":[\"DISPLAY\\\\OWN\\\\1\"],\"semantic\":[\"own\"]}";
  public static string CaptureWithout(string monitor){return Empty;}
  public static string Capture(){return Count==0?Empty:Own;}
  public static string Activate(string own,int w,int h,int hz){Count=1;return "{\"ok\":true,\"layout\":"+Quote(Own)+"}";}
  static string Quote(string s){return "\""+s.Replace("\\","\\\\").Replace("\"","\\\"")+"\"";}
  public static bool ValidateOriginalSnapshot(string s){return s==Empty;}
  public static bool ValidateSnapshot(string s){return s==Own;}
  public static string Restore(string a,string b,string own,bool explicitRestore,bool allowDeferred){return "{\"restored\":false,\"deferred\":true,\"error\":\"original-monitor-unavailable\"}";}
 }
}
'@
$tokens=$null;$errors=$null
$ast=[Management.Automation.Language.Parser]::ParseFile([IO.Path]::Combine($testWorkspace,'component-tools','ConfigureVirtualDisplay.ps1'),[ref]$tokens,[ref]$errors)
if($errors.Count){throw 'production-script-parse-failed'}
foreach($name in @('Phase','Fail','FailNativeResult','NoReparse','WriteState','SelectDisplayPackage','PackagePending','SaveDeferredLayout','ClearDeferredLayout','OwnedDevice','RequireInstalled','WaitOwnedMonitor','RestoreInstallLayout','RequireSafeDisable','ProtectBoot','CompleteInstallation','SwitchManagedPackage','InstallManaged','RecoverDisplay','CurrentStatus')) {
 $node=$ast.Find({param($item) $item -is [Management.Automation.Language.FunctionDefinitionAst] -and $item.Name -eq $name},$true)
 if($null -eq $node){throw "production-function-missing-$name"}
 . ([scriptblock]::Create($node.Extent.Text))
}
function VerifyPackage([string]$Directory){foreach($name in @('MttVDD.inf','MttVDD.cat','MttVDD.dll')){if(-not [IO.File]::Exists([IO.Path]::Combine($Directory,$name))){throw 'fixture-package-missing'}}}
function RemoveManaged {throw 'fixture-must-not-remove-an-existing-device'}
function RegistryValue {return @{present=$true;kind='String';value=$script:state.configRoot}}
$script:passed=0
function Assert-Win10([bool]$Value,[string]$Name){if(-not $Value){throw "win10-fixture-$Name"};$script:passed++}
Assert-Win10 ((SelectDisplayPackage 19045).version -eq '24.12.24') 'windows10-selects-compatible-signed-input'
Assert-Win10 ((SelectDisplayPackage 17134).directory -eq 'Windows10') 'oldest-supported-windows10-selects-compatible-input'
Assert-Win10 ((SelectDisplayPackage 21999).version -eq '24.12.24') 'windows10-build-boundary'
Assert-Win10 ((SelectDisplayPackage 22000).version -eq '26.12.3') 'windows11-build-boundary'
Assert-Win10 ((SelectDisplayPackage 26100).directory -eq '') 'windows11-retains-current-driver'
$unsupported=$false;try{SelectDisplayPackage 17133 | Out-Null}catch{$unsupported=$_.Exception.Message -eq 'windows-version-unsupported'}
Assert-Win10 $unsupported 'unsupported-os-is-not-silently-classified-as-compatible'
$oldWindowsDirectory=$env:windir
try {
 $env:windir=[IO.Path]::Combine($testRoot,'mock-windows')
 [IO.Directory]::CreateDirectory([IO.Path]::Combine($env:windir,'INF')) | Out-Null
 [IO.File]::WriteAllText([IO.Path]::Combine($env:windir,'INF','oem7.inf'),'old-owned-inf')
 $script:installRoot=[IO.Path]::Combine($testRoot,'managed')
 $script:stateFile=[IO.Path]::Combine($script:installRoot,'state.json')
 $script:sourcePackage=[IO.Path]::Combine($testRoot,'input')
 foreach($directory in @($script:installRoot,$script:sourcePackage)){[IO.Directory]::CreateDirectory($directory) | Out-Null}
 foreach($name in @('MttVDD.inf','MttVDD.cat','MttVDD.dll')){[IO.File]::WriteAllText([IO.Path]::Combine($script:sourcePackage,$name),'verified-fixture-input')}
 $script:manifest=[pscustomobject]@{version='24.12.24'}
 $script:expectedInstance='ROOT\LLREMOTE_VIRTUALDISPLAY\0000'
 $configRoot=[IO.Path]::Combine($script:installRoot,'config')
 [IO.Directory]::CreateDirectory($configRoot) | Out-Null
 $configFile=[IO.Path]::Combine($configRoot,'vdd_settings.xml');[IO.File]::WriteAllText($configFile,'owned-config')
 $script:state=[pscustomobject]@{schema=1;version='26.12.3';phase='installed';deviceInstance=$script:expectedInstance;publishedInf='oem7.inf';createdInf=$true;monitorInstance=$null;originalInstallLayout=$null;appliedInstallLayout=$null;lastPhysicalLayout=$null;originalRestoreDeferred=$false;registryApplied=$true;configRoot=$configRoot;configHash=(Get-FileHash -LiteralPath $configFile -Algorithm SHA256).Hash;deviceRegistered=$true}
 Assert-Win10 (PackagePending) 'existing-newer-installation-needs-compatibility-rebind'
 $status=CurrentStatus
 Assert-Win10 ($status.driverManaged -and $status.recoveryPending) 'previous-owned-device-remains-recognized-during-migration'
 [LLRemote.VirtualDisplayDevice]::FailInstall=$true
 $failed=$false;try{InstallManaged}catch{$failed=$_.Exception.GetBaseException().Message -eq 'fixture-bind-failed'}
 Assert-Win10 ($failed -and $script:preserveFailedInstall -and [IO.File]::Exists($script:stateFile)) 'failed-rebind-preserves-transaction-instead-of-removing-device'
 Assert-Win10 ([LLRemote.VirtualDisplayDevice]::Bound -eq 'oem7.inf' -and $script:state.bindingFromInf -eq 'oem7.inf') 'failure-retains-exact-old-bound-identity'
 Assert-Win10 ($script:state.originalInstallLayout -eq [LLRemote.VirtualDisplayTopology]::Empty) 'headless-original-saved-before-rebind'
 [LLRemote.VirtualDisplayDevice]::Enabled=$true
 [LLRemote.VirtualDisplayTopology]::Count=1
 $refused=$false
 try {RecoverDisplay $true $true} catch {$refused=$_.Exception.GetBaseException().Message -eq 'display-restore-pending'}
 Assert-Win10 ($refused -and [LLRemote.VirtualDisplayDevice]::Enabled -and $script:state.phase -eq 'switching-package') 'failed-binding-keeps-sole-output-and-retry'
 [LLRemote.VirtualDisplayTopology]::Count=0
 RecoverDisplay $true $true
 Assert-Win10 (-not [LLRemote.VirtualDisplayDevice]::Enabled -and (PackagePending)) 'explicit-off-finishes-failed-transaction-without-losing-retry'
 [LLRemote.VirtualDisplayDevice]::FailInstall=$false
 [LLRemote.VirtualDisplayDevice]::StageCreated=$false
 InstallManaged
 Assert-Win10 ($script:state.phase -eq 'installed' -and -not (PackagePending)) 'failed-transaction-resumes-and-completes'
 Assert-Win10 ([LLRemote.VirtualDisplayDevice]::Selected -eq 'oem8.inf' -and [LLRemote.VirtualDisplayDevice]::Bound -eq 'oem8.inf') 'compatibility-inf-explicitly-bound-instead-of-best-newer-rank'
 Assert-Win10 ($script:state.createdInf -and $script:state.retiredInf.Count -eq 1 -and $script:state.retiredInf[0].name -eq 'oem7.inf') 'retry-preserves-owned-package-cleanup-information'
 Assert-Win10 ($script:state.originalRestoreDeferred -and [LLRemote.VirtualDisplayDevice]::Enabled) 'unavailable-original-does-not-block-compatibility-driver'
 SwitchManagedPackage
 Assert-Win10 ($script:state.createdInf -and $script:state.retiredInf.Count -eq 1) 'repeated-stage-does-not-lose-original-ownership-or-duplicate-retired-input'
 $status=CurrentStatus
 Assert-Win10 ($status.driverManaged -and -not $status.recoveryPending -and $status.driverRelease -eq '24.12.24') 'completed-migration-is-ready-for-acceptance'
 Assert-Win10 ($status.deviceEnabled -and $status.bootDisabled) 'active-with-persistent-boot-disable'
 $installs=[LLRemote.VirtualDisplayDevice]::Installs
 InstallManaged
 InstallManaged
 $status=CurrentStatus
 Assert-Win10 ($status.compatibleDeviceCount -eq 1 -and $status.llDevicePresent -and $status.driverManaged) 'only-one-managed-instance-after-reopening'
 Assert-Win10 ([LLRemote.VirtualDisplayDevice]::Registers -eq 0 -and [LLRemote.VirtualDisplayDevice]::Installs -eq $installs) 'reopens-do-not-stage-or-register-again'
 [LLRemote.VirtualDisplayDevice]::Bound=$null
 $status=CurrentStatus
 $refused=$false
 try {RequireInstalled | Out-Null} catch {$refused=$_.Exception.GetBaseException().Message -eq 'device-driver-mismatch'}
 Assert-Win10 ($refused -and $status.llDevicePresent -and -not $status.driverManaged) 'installed-instance-with-unreadable-binding-is-not-managed'
 [LLRemote.VirtualDisplayDevice]::Bound='oem8.inf'
 [LLRemote.VirtualDisplayDevice]::Missing=$true
 $script:state.version='26.12.3'
 InstallManaged
 Assert-Win10 ([LLRemote.VirtualDisplayDevice]::Registers -eq 1 -and $script:state.phase -eq 'installed') 'old-record-with-missing-adapter-can-recreate-exact-owned-device'
 [IO.File]::WriteAllText($configFile,'later-user-change')
 $rejected=$false;try{SwitchManagedPackage}catch{$rejected=$_.Exception.Message -eq 'foreign-driver-config'}
 Assert-Win10 $rejected 'later-config-edits-are-not-overwritten-during-compatibility-migration'
} finally {$env:windir=$oldWindowsDirectory}
@{passed=$script:passed;productionFunctions=$true;driverOperations='mocked';systemChanged=$false} | ConvertTo-Json -Compress
