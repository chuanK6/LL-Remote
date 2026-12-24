param()
$ErrorActionPreference='Stop'
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Web.Script.Serialization;
namespace LLRemote {
 public static class VirtualDisplayTopology {
  public static List<string> Attempts=new List<string>();
  public static List<double?> Scales=new List<double?>();
  public static bool FailAll;
  public static string HighError="display-validation-failed";
  public static string Activate(string monitor,int width,int height,double refresh,bool onlyIfEmpty) {
   Attempts.Add(width+"x"+height+"@"+refresh);
   if(onlyIfEmpty && refresh==60)return new JavaScriptSerializer().Serialize(new {ok=false,error="physical-returned"});
   if(FailAll || refresh>60)return new JavaScriptSerializer().Serialize(new {ok=false,error=HighError,nativeErrorCode=0,rollbackComplete=true});
   return new JavaScriptSerializer().Serialize(new {ok=true,outputName=@"\\.\DISPLAY2",layout="applied-fixture"});
  }
  public static string ApplyScale(string monitor,double? requested) {
   Scales.Add(requested);
   return new JavaScriptSerializer().Serialize(new {scalePercent=requested??100,scaleMatched=requested.HasValue,scaleReason=requested.HasValue?"inherited":"physical-scale-unavailable"});
  }
  public static string CaptureWithout(string monitor) {return "{\"schema\":1,\"pathCount\":1,\"width\":1920,\"height\":1080}";}
  public static bool ValidateOriginalSnapshot(string layout) {return layout.Contains("\"schema\":1");}
 }
}
'@ -ReferencedAssemblies 'System.Web.Extensions'
$taskWorkspace=[IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot,'..'))
$tokens=$null;$errors=$null
$ast=[Management.Automation.Language.Parser]::ParseFile([IO.Path]::Combine($taskWorkspace,'component-tools','ConfigureVirtualDisplay.ps1'),[ref]$tokens,[ref]$errors)
if($errors.Count){throw $errors[0]}
$names=@('Fail','FailNativeResult','ActivateConfiguredMode','CapturePhysicalLayout')
foreach($function in $ast.FindAll({param($node) $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -in $names},$true)){Invoke-Expression $function.Extent.Text}
function ReadOwnedModeConfig {return @{xml=$script:modeXml}}
function Phase([string]$Name){}
function OwnedDevice {return [pscustomobject]@{enabled=$false}}
function WriteState {$script:stateWrites++}
function Assert-Profile([bool]$Condition,[string]$Name){if(-not $Condition){throw "Profile fixture failed: $Name"};$script:passed++}
function Reset-Profile {
 [LLRemote.VirtualDisplayTopology]::Attempts.Clear();[LLRemote.VirtualDisplayTopology]::Scales.Clear()
 [LLRemote.VirtualDisplayTopology]::FailAll=$false;[LLRemote.VirtualDisplayTopology]::HighError='display-validation-failed'
}
$script:passed=0
$script:modeXml='<vdd_settings><resolutions><resolution><width>2560</width><height>1440</height><refresh_rate>240</refresh_rate></resolution><resolution><width>2560</width><height>1440</height><refresh_rate>60</refresh_rate></resolution><resolution><width>2560</width><height>1440</height><refresh_rate>30</refresh_rate></resolution><resolution><width>1920</width><height>1080</height><refresh_rate>60</refresh_rate></resolution></resolutions></vdd_settings>'
$mode=[pscustomobject]@{width=2560;height=1440;refreshRate=240;modeReason='inherited';scalePercent=150}
$result=ActivateConfiguredMode 'DISPLAY\OWN\1' $mode
Assert-Profile ($result.width -eq 2560 -and $result.height -eq 1440 -and $result.refreshRate -eq 60) '240Hz rejection keeps 2K at60Hz'
Assert-Profile (([LLRemote.VirtualDisplayTopology]::Attempts -join ',') -eq '2560x1440@240,2560x1440@60') 'native attempts never change resolution'
Assert-Profile ($result.reason -eq 'driver-refresh-fallback') 'fallback is explicitly reported'
Assert-Profile ($result.scalePercent -eq 150 -and $result.scaleMatched) '150 percent physical scaling follows fallback'
Assert-Profile ([LLRemote.VirtualDisplayTopology]::Scales[0] -eq 150) 'absolute source scaling reaches native setter'
Reset-Profile
[LLRemote.VirtualDisplayTopology]::FailAll=$true
$failed=$false;try{ActivateConfiguredMode 'DISPLAY\OWN\1' $mode | Out-Null}catch{$failed=$true}
Assert-Profile ($failed) 'all same-resolution modes failing remains an error'
Assert-Profile (([LLRemote.VirtualDisplayTopology]::Attempts -join ',') -eq '2560x1440@240,2560x1440@60,2560x1440@30') 'last compatibility attempt remains 2K30'
Assert-Profile ([LLRemote.VirtualDisplayTopology]::Scales.Count -eq 0) 'scaling is not written after geometry failure'
Reset-Profile
[LLRemote.VirtualDisplayTopology]::HighError='virtual-monitor-unavailable'
try{ActivateConfiguredMode 'DISPLAY\OWN\1' $mode | Out-Null}catch{}
Assert-Profile ([LLRemote.VirtualDisplayTopology]::Attempts.Count -eq 1) 'identity failures never force alternate modes'
Reset-Profile
$mode | Add-Member -NotePropertyName onlyIfEmpty -NotePropertyValue $true
$result=ActivateConfiguredMode 'DISPLAY\OWN\1' $mode
Assert-Profile ($result.physicalReturned -and [LLRemote.VirtualDisplayTopology]::Attempts.Count -eq 2) 'headless guard survives refresh fallback'
Assert-Profile ([LLRemote.VirtualDisplayTopology]::Scales.Count -eq 0) 'hotplug cancels without scaling'
$mode.onlyIfEmpty=$false
Reset-Profile
$mode.refreshRate=60;$mode.scalePercent=$null
$result=ActivateConfiguredMode 'DISPLAY\OWN\1' $mode
Assert-Profile (-not $result.scaleMatched -and $result.scaleReason -eq 'physical-scale-unavailable') 'missing physical DPI is not invented as a match'
$script:stateWrites=0
$original='{ "schema":1,"pathCount":1,"width":2560,"height":1440 }'.Replace('{ ','{')
$script:state=[pscustomobject]@{phase='installed';originalRestoreDeferred=$true;originalInstallLayout=$original;lastPhysicalLayout='{"schema":1,"pathCount":1,"width":1920,"height":1080}'}
$captured=CapturePhysicalLayout
Assert-Profile ($captured.layout -eq $original -and $captured.fallback) 'deferred installation retains pre-install2K rather than temporary1080 cache'
Assert-Profile ($script:stateWrites -eq 0) 'deferred capture never overwrites original profile with temporary geometry'
[Console]::WriteLine((@{passed=$script:passed;productionFunctions=$true;nativeDisplayAndDpi='mocked';systemChanged=$false} | ConvertTo-Json -Compress))
