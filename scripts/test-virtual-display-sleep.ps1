param()
$ErrorActionPreference = 'Stop'
$file = Join-Path $PSScriptRoot '..\component-tools\VirtualDisplayTopology.cs'
$source = [IO.File]::ReadAllText($file)
# Substitute only the three CCD queries. Run the production snapshot, probe,
# identity and error paths without invoking a live display or driver.
$first = $source.IndexOf('private static extern int GetDisplayConfigBufferSizes(')
$last = $source.IndexOf('private static extern int GetSourceName(')
if ($first -lt 0 -or $last -le $first) { throw 'CCD query declarations changed' }
$first = $source.LastIndexOf('[DllImport(', $first)
$last = $source.LastIndexOf('[DllImport(', $last)
$queries = @'
public static string Scenario;
private static int GetDisplayConfigBufferSizes(uint flags, out uint paths, out uint modes)
{
    paths = modes = Scenario == "empty" ? 0u : (Scenario == "mixed" ? 2u : 1u);
    return 0;
}
private static int QueryDisplayConfig(uint flags, ref uint pathCount, DisplayPath[] paths,
    ref uint modeCount, Mode[] modes, IntPtr topology)
{
    if (paths.Length == 0 || modes.Length == 0) return 87;
    if (Scenario == "denied") return 5;
    if (Scenario == "empty") { pathCount = modeCount = 0; return 0; }
    for (uint i = 0; i < pathCount; i++) {
        paths[i].Flags = 1;
        paths[i].Source.Id = paths[i].Source.ModeIndex = i;
        paths[i].Target.Id = i;
        paths[i].Target.Available = i == 1 || Scenario == "anonymous" || Scenario == "unknown" || Scenario == "partial";
        paths[i].Target.Rotation = paths[i].Target.Scaling = paths[i].Target.Refresh.Denominator = 1;
        paths[i].Target.Refresh.Numerator = 144;
        modes[i].Id = i;
        modes[i].Type = 1;
        modes[i].Info.Source = new SourceMode { Width = 2560, Height = 1440, PixelFormat = 4 };
    }
    return 0;
}
private static int GetTargetName(ref TargetName request)
{
    if (Scenario == "missing" || Scenario == "unknown") return 1168;
    if (Scenario == "badquery") return 87;
    if (Scenario == "invalid") request.DevicePath = @"ROOT\OTHER\1";
    if (Scenario == "partial") request.FriendlyName = "Monitor";
    if (Scenario == "named" || request.Header.Id == 1) request.DevicePath = @"DISPLAY\TEST\1";
    return 0;
}
'@
Add-Type -TypeDefinition ($source.Substring(0,$first) + $queries + $source.Substring($last)) -ReferencedAssemblies 'System.Web.Extensions','System.Core'
$passed = 0
foreach ($scenario in @('empty','anonymous','missing','detached')) {
    [LLRemote.VirtualDisplayTopology]::Scenario = $scenario
    $probe = [LLRemote.VirtualDisplayTopology]::ProbePhysical('','',$false) | ConvertFrom-Json
    $layout = [LLRemote.VirtualDisplayTopology]::CaptureWithout('')
    if ($probe.physicalAvailable -or $probe.physicalCount -ne 0 -or
        ($layout | ConvertFrom-Json).pathCount -ne 0 -or
        -not [LLRemote.VirtualDisplayTopology]::ValidateOriginalSnapshot($layout)) { throw $scenario }
    $passed++
}
foreach ($scenario in @('mixed','named')) {
    [LLRemote.VirtualDisplayTopology]::Scenario = $scenario
    $layout = [LLRemote.VirtualDisplayTopology]::CaptureWithout('')
    $parsed = $layout | ConvertFrom-Json
    if ($parsed.pathCount -ne 1 -or $parsed.targetIdentities[0] -ne 'DISPLAY\TEST\1' -or
        -not [LLRemote.VirtualDisplayTopology]::ValidateSnapshot($layout)) { throw $scenario }
    $passed++
}
foreach ($case in @(
    @{scenario='invalid';code='monitor-identity-invalid';native=0},
    @{scenario='partial';code='monitor-identity-invalid';native=0},
    @{scenario='badquery';code='monitor-query-failed';native=87},
    @{scenario='unknown';code='monitor-query-failed';native=1168},
    @{scenario='denied';code='display-query-failed';native=5}
)) {
    [LLRemote.VirtualDisplayTopology]::Scenario = $case.scenario
    try { [void][LLRemote.VirtualDisplayTopology]::CaptureWithout(''); throw 'expected-display-failure' }
    catch {
        $failure = $_.Exception.GetBaseException()
        if ($failure.GetType().FullName -ne 'LLRemote.VirtualDisplayTopology+DisplayFailure' -or
            $failure.Message -ne $case.code -or $failure.Native -ne $case.native) { throw }
    }
    $passed++
}
@{passed=$passed;liveDisplayCalls=$false} | ConvertTo-Json -Compress
