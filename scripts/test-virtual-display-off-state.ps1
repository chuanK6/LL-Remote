param()
$ErrorActionPreference='Stop'
$testWorkspace=[IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot,'..'))
$testRoot=[IO.Path]::Combine($testWorkspace,'.work','virtual-display-evaluation','off-state-fixture')
[IO.Directory]::CreateDirectory($testRoot) | Out-Null
$mockTypes=@'
using System;
namespace LLRemote {
 public sealed class MockDevice { public string instanceId="ROOT\\LLREMOTE_VIRTUALDISPLAY\\0000"; public string driverInf="oem7.inf"; public bool enabled; }
 public static class VirtualDisplayDevice {
  public static bool Enabled; public static int Disables; public static int Enables;
  public static MockDevice[] Enumerate(){ return new[]{new MockDevice{enabled=Enabled}}; }
  public static void Enable(){Enabled=true;Enables++;}
  public static void Disable(){Enabled=false;Disables++;}
  public static string FindMonitor(){return "DISPLAY\\OWN\\1";}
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
foreach($name in @('Phase','Fail','FailNativeResult','NoReparse','WriteState','SaveDeferredLayout','ClearDeferredLayout','WaitOwnedMonitor','OwnedDevice','RequireInstalled','RestoreInstallLayout','RequireSafeDisable','CompleteInstallation','CapturePhysicalLayout','RecoverDisplay')) {
    $node=$ast.Find({param($item) $item -is [Management.Automation.Language.FunctionDefinitionAst] -and $item.Name -eq $name},$true)
    if($null -eq $node){throw "production-function-missing-$name"}
    . ([scriptblock]::Create($node.Extent.Text))
}
$script:passed=0
function Assert-State([bool]$Condition,[string]$Name){if(-not $Condition){throw "off-state-fixture-$Name"};$script:passed++}
function Reset-State([bool]$Empty) {
    [LLRemote.VirtualDisplayDevice]::Enabled=$false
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
CompleteInstallation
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
RecoverDisplay $true $true
Assert-State (-not [LLRemote.VirtualDisplayDevice]::Enabled -and [LLRemote.VirtualDisplayDevice]::Disables -eq 1) 'explicit-feature-off-disables-owned-output'
Reset-State $false
[LLRemote.VirtualDisplayTopology]::Count=2
[LLRemote.VirtualDisplayTopology]::Deferred=$false
CompleteInstallation
Assert-State ($script:state.phase -eq 'installed' -and -not $script:state.originalRestoreDeferred) 'available-original-restores-normally'
Assert-State ([LLRemote.VirtualDisplayDevice]::Disables -eq 1 -and -not [LLRemote.VirtualDisplayDevice]::Enabled) 'normal-install-releases-owned-device'
@{passed=$script:passed;productionFunctions=$true;nativeQueries='mocked';systemChanged=$false} | ConvertTo-Json -Compress
