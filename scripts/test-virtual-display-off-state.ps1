param()
$ErrorActionPreference='Stop'
$testWorkspace=[IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot,'..'))
$testRoot=[IO.Path]::Combine($testWorkspace,'.work','virtual-display-evaluation','off-state-fixture')
[IO.Directory]::CreateDirectory($testRoot) | Out-Null
$mockTypes=@'
using System;
namespace LLRemote {
 public sealed class MockDevice { public string instanceId="ROOT\\LLREMOTE_VIRTUALDISPLAY\\0000"; public string driverInf="oem7.inf"; public bool enabled,bootDisabled; }
 public static class VirtualDisplayDevice {
  public static bool Enabled; public static int Disables; public static int Enables;
  public static bool Protected, Refuse;
  public static MockDevice[] Enumerate(){ return new[]{new MockDevice{enabled=Enabled,bootDisabled=Protected}}; }
  public static void PrepareBootPolicy(string inf,bool enable){
   if(inf!="oem7.inf") throw new Exception("wrong binding");
   if(enable){Enabled=true;Enables++;}
   Protected=!Refuse;
  }
  public static void Disable(){Enabled=false;Disables++;}
  public static string Monitor = "DISPLAY\\OWN\\1";
  public static bool LoseMonitor;
  public static string FindMonitor(){
   string current=Monitor;
   if(LoseMonitor)Monitor=null;
   return current;
  }
 }
 public static class VirtualDisplayTopology {
  public static bool Deferred; public static int Count; public static int Activations;
  public const string Empty="{\"schema\":1,\"pathCount\":0,\"targetIdentities\":[],\"semantic\":[]}";
  public const string Physical="{\"schema\":1,\"pathCount\":1,\"targetIdentities\":[\"DISPLAY\\\\PHYSICAL\\\\1\"],\"semantic\":[\"physical\"]}";
  public const string Own="{\"schema\":1,\"pathCount\":1,\"targetIdentities\":[\"DISPLAY\\\\OWN\\\\1\"],\"semantic\":[\"own\"]}";
  public static string Capture(){return Count==0?Empty:Count==1?Own:Physical;}
  public static string CaptureWithout(string own){return Count<2?Empty:Physical;}
  public static string GetOutput(string own){return null;}
  public static bool ValidateSnapshot(string s){return s==Physical||s==Own;}
  public static bool ValidateOriginalSnapshot(string s){return s==Physical||s==Own||s==Empty;}
  public static string Activate(string own,int w,int h,int hz){Count=1;Activations++;return "{\"ok\":true,\"layout\":"+Quote(Own)+"}";}
  private static string Quote(string s){return "\""+s.Replace("\\","\\\\").Replace("\"","\\\"")+"\"";}
  public static string Restore(string a,string b,string own,bool explicitRestore,bool allowDeferred){
   return Deferred?"{\"restored\":false,\"deferred\":true,\"error\":\"original-monitor-unavailable\"}":"{\"restored\":true,\"deferred\":false}";
  }
 }
}
'@
Add-Type -TypeDefinition $mockTypes
$tokens=$null;$errors=$null
$ast=[Management.Automation.Language.Parser]::ParseFile([IO.Path]::Combine($testWorkspace,'component-tools','ConfigureVirtualDisplay.ps1'),[ref]$tokens,[ref]$errors)
if($errors.Count){throw 'production-script-parse-failed'}
foreach($name in @('Phase','Fail','FailNativeResult','NoReparse','WriteState','SaveDeferredLayout','ClearDeferredLayout','WaitOwnedMonitor','OwnedDevice','RequireInstalled','RestoreInstallLayout','RequireSafeDisable','ProtectBoot','CompleteInstallation','CapturePhysicalLayout','RecoverDisplay')) {
    $node=$ast.Find({param($item) $item -is [Management.Automation.Language.FunctionDefinitionAst] -and $item.Name -eq $name},$true)
    if($null -eq $node){throw "production-function-missing-$name"}
    . ([scriptblock]::Create($node.Extent.Text))
}
$script:passed=0
function Assert-State([bool]$Condition,[string]$Name){if(-not $Condition){throw "off-state-fixture-$Name"};$script:passed++}
function Reset-State([bool]$Empty) {
    [LLRemote.VirtualDisplayDevice]::Monitor='DISPLAY\OWN\1'
    [LLRemote.VirtualDisplayDevice]::LoseMonitor=$false
    [LLRemote.VirtualDisplayDevice]::Enabled=$false
    [LLRemote.VirtualDisplayDevice]::Protected=$false
    [LLRemote.VirtualDisplayDevice]::Refuse=$false
    [LLRemote.VirtualDisplayDevice]::Disables=0
    [LLRemote.VirtualDisplayDevice]::Enables=0
    [LLRemote.VirtualDisplayTopology]::Activations=0
    [LLRemote.VirtualDisplayTopology]::Deferred=$true
    [LLRemote.VirtualDisplayTopology]::Count=$(if($Empty){0}else{1})
    $script:expectedInstance='ROOT\LLREMOTE_VIRTUALDISPLAY\0000'
    $script:stateFile=[IO.Path]::Combine($testRoot,'state.json')
    $original=$(if($Empty){[LLRemote.VirtualDisplayTopology]::Empty}else{[LLRemote.VirtualDisplayTopology]::Physical})
    $script:state=[pscustomobject]@{phase='installing';deviceInstance=$script:expectedInstance;publishedInf='oem7.inf';monitorInstance=$null;originalInstallLayout=$original;appliedInstallLayout=$null;lastPhysicalLayout=$original;originalRestoreDeferred=$false}
}
Reset-State $true
[LLRemote.VirtualDisplayDevice]::Refuse=$true
$failed=$false
try {CompleteInstallation} catch {$failed=$_.Exception.GetBaseException().Message -eq 'boot-policy-unconfirmed'}
Assert-State ($failed -and [LLRemote.VirtualDisplayTopology]::Activations -eq 0) 'no-activation-without-boot-policy'
Reset-State $true
[LLRemote.VirtualDisplayDevice]::Enabled=$true
ProtectBoot
Assert-State ([LLRemote.VirtualDisplayDevice]::Protected -and [LLRemote.VirtualDisplayDevice]::Enabled -and [LLRemote.VirtualDisplayDevice]::Enables -eq 0 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'legacy-output-protected-without-restarting'
Reset-State $true
ProtectBoot
Assert-State ([LLRemote.VirtualDisplayDevice]::Protected -and -not [LLRemote.VirtualDisplayDevice]::Enabled) 'migration-never-enables'
Reset-State $true
CompleteInstallation
Assert-State ([LLRemote.VirtualDisplayDevice]::Protected) 'boot-disabled-before-headless-activation'
Assert-State ($script:state.phase -eq 'installed') 'empty-original-install-completes'
Assert-State ([LLRemote.VirtualDisplayTopology]::Activations -eq 1) 'empty-desktop-gets-first-owned-output'
Assert-State ($script:state.originalRestoreDeferred -and [LLRemote.VirtualDisplayDevice]::Enabled -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'empty-original-retains-working-screen'
Reset-State $false
CompleteInstallation
Assert-State ($script:state.phase -eq 'installed' -and $script:state.originalRestoreDeferred) 'monitor-off-install-is-ready'
Assert-State ([LLRemote.VirtualDisplayDevice]::Enabled -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'monitor-off-never-drops-only-output'
$captured=CapturePhysicalLayout
Assert-State ($captured.fallback -and $captured.layout -eq [LLRemote.VirtualDisplayTopology]::Physical) 'owned-output-is-not-saved-as-original'
RecoverDisplay $false $false
Assert-State ([LLRemote.VirtualDisplayDevice]::Enabled -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'normal-session-cleanup-does-not-require-physical'
$refused=$false
try {RecoverDisplay $true $true} catch {$refused=$_.Exception.GetBaseException().Message -eq 'display-restore-pending'}
Assert-State ($refused -and $script:state.originalRestoreDeferred -and [LLRemote.VirtualDisplayDevice]::Enabled -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'explicit-off-retains-only-output'
foreach($monitor in @($null,'DISPLAY\OTHER\1')) {
    [LLRemote.VirtualDisplayDevice]::Monitor=$monitor
    $refused=$false
    try {RecoverDisplay $true $true} catch {$refused=$_.Exception.GetBaseException().Message -eq 'monitor-identity-invalid'}
    Assert-State ($refused -and $script:state.originalRestoreDeferred -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'unverified-monitor-preserves-only-output'
}
[LLRemote.VirtualDisplayDevice]::Monitor='DISPLAY\OWN\1'
[LLRemote.VirtualDisplayDevice]::LoseMonitor=$true
[LLRemote.VirtualDisplayTopology]::Count=2
$refused=$false
try {RecoverDisplay $true $true} catch {$refused=$_.Exception.GetBaseException().Message -eq 'monitor-identity-invalid'}
Assert-State ($refused -and $script:state.originalRestoreDeferred -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'lost-monitor-during-disable-keeps-journal'
[LLRemote.VirtualDisplayDevice]::Monitor='DISPLAY\OWN\1'
[LLRemote.VirtualDisplayDevice]::LoseMonitor=$false
[LLRemote.VirtualDisplayTopology]::Count=1
$script:state.originalRestoreDeferred=$false
$refused=$false
try {RecoverDisplay $true $true} catch {$refused=$_.Exception.GetBaseException().Message -eq 'display-restore-pending'}
Assert-State ($refused -and [LLRemote.VirtualDisplayDevice]::Enabled) 'fresh-data-does-not-drop-retained-output'
[LLRemote.VirtualDisplayTopology]::Count=2
RecoverDisplay $true $true
Assert-State (-not [LLRemote.VirtualDisplayDevice]::Enabled -and [LLRemote.VirtualDisplayDevice]::Disables -eq 1) 'explicit-off-after-physical-return'
Reset-State $false
[LLRemote.VirtualDisplayTopology]::Count=2
[LLRemote.VirtualDisplayTopology]::Deferred=$false
CompleteInstallation
Assert-State ($script:state.phase -eq 'installed' -and -not $script:state.originalRestoreDeferred) 'available-original-restores-normally'
Assert-State ([LLRemote.VirtualDisplayDevice]::Disables -eq 1 -and -not [LLRemote.VirtualDisplayDevice]::Enabled) 'normal-install-releases-owned-device'
@{passed=$script:passed;productionFunctions=$true;nativeQueries='mocked';systemChanged=$false} | ConvertTo-Json -Compress
