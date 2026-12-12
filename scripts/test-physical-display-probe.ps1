$ErrorActionPreference='Stop'
$workspace=[IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot,'..'))
Add-Type -TypeDefinition ([IO.File]::ReadAllText([IO.Path]::Combine($workspace,'component-tools','VirtualDisplayDevice.cs')))
Add-Type -TypeDefinition ([IO.File]::ReadAllText([IO.Path]::Combine($workspace,'component-tools','VirtualDisplayTopology.cs'))) -ReferencedAssemblies 'System.Web.Extensions','System.Core'
$owned=[LLRemote.VirtualDisplayDevice]::FindMonitor()
$current=[LLRemote.VirtualDisplayTopology]::ProbePhysical($owned,'',$false)|ConvertFrom-Json
if($current.physicalCount -lt 1 -or -not $current.physicalAvailable){throw 'read-only-probe-requires-current-physical-output'}
$off=[LLRemote.VirtualDisplayTopology]::ProbePhysical($owned,'',$true)|ConvertFrom-Json
if($off.physicalAvailable -or $off.physicalCount -ne $current.physicalCount){throw 'known-display-off-must-select-fallback-without-changing-topology'}
$missing=[LLRemote.VirtualDisplayTopology]::ProbePhysical($owned,'\\.\DISPLAY99999',$false)|ConvertFrom-Json
if($missing.physicalAvailable){throw 'unavailable-selected-output-must-not-choose-another-screen'}
@{passed=3;nativeQueries=$true;physicalCount=$current.physicalCount;powerKnownCount=$current.powerKnownCount;systemChanged=$false}|ConvertTo-Json -Compress
