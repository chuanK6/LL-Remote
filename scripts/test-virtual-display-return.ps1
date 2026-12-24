param()
$ErrorActionPreference='Stop'
$component=[IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot,'..','component-tools'))
$source=[IO.File]::ReadAllText([IO.Path]::Combine($component,'VirtualDisplayTopology.cs'))
# Replace Windows I/O, keeping the production rebind, staged return,
# rollback and decision to disable the exact adapter.
$fixture=@'
private const string Own = @"DISPLAY\LL_TEST\1", Physical = @"DISPLAY\ORIGINAL\1";
private static NativeLayout active, available;
public static int Applies, Wakes;
public static int Refreshes;
public static bool EditDuringTest, RefuseReset, EditAfterReset;
private static int SetDisplayConfig(uint count, DisplayPath[] paths, uint modeCount, Mode[] modes, uint flags) {
    if (count != 1 || paths.Length != 1 || active.Paths.Length != 1 ||
        OutputName(paths[0]) != OutputName(active.Paths[0]) ||
        modeCount != 1 || modes[0].Info.Source.Width != 1920) throw new Exception("wrong refresh target");
    if (flags == 0x60) {
        if (EditDuringTest) UserEdit();
        return 0;
    }
    if (flags != 0x1a0) throw new Exception("unsafe refresh flags");
    ++Refreshes;
    if (EditAfterReset) UserEdit();
    return RefuseReset ? 87 : 0;
}
public static bool Power, RefuseCommit, WakeWorks;
public static bool Hotplug, FailQuery;
private static NativeLayout One(string identity, uint adapter)
{
    Luid id = new Luid { Low = adapter };
    Mode mode = new Mode { Type = 1, Adapter = id };
    mode.Info.Source = new SourceMode { Width = 1920, Height = 1080, PixelFormat = 4 };
    DisplayPath path = new DisplayPath { Flags = PathActive };
    path.Source = new PathSource { Adapter = id, Status = 1 };
    path.Target = new PathTarget { Adapter = id, Id = 1, ModeIndex = InvalidMode, Rotation = 1,
        Scaling = 1, Refresh = new Rational { Numerator = 60, Denominator = 1 }, Available = true, ScanLine = 1 };
    return new NativeLayout { Paths = new[] {path}, Modes = new[] { mode }, Identities = new[] {identity} };
}
public static string SavedPhysical() { return Serialize(One(Physical, 1)); }
public static string SavedVirtual() { return Serialize(One(Own, 2)); }
public static string SavedPreviousDesktop() {
    var old = One(@"DISPLAY\PREVIOUS\1", 6);
    old.Modes[0].Info.Source.Width = 2560;
    old.Modes[0].Info.Source.Height = 1440;
    return Serialize(old);
}
public static void Reset(string scenario) {
    Applies = Wakes = 0; Power = true; WakeWorks = true; RefuseCommit = false;
    Refreshes = 0; EditDuringTest = RefuseReset = EditAfterReset = false;
    active = One(Own, 2);
    Hotplug = FailQuery = false;
    var candidate = One(Physical, 3); // new LUID after reboot
    var both = ExtendWithOwned(candidate, active, Own);
    available = Parse(Serialize(both));
    available.Paths[0].Flags = 0; // attached but not in the active layout
    if (scenario == "missing") available.Paths[0].Target.Available = false;
    if (scenario == "stranger") available.Identities[0] = @"DISPLAY\OTHER\1";
    if (scenario == "both") active = both;
    if (scenario == "clone") {
        active = both;
        active.Paths[1].Source = active.Paths[0].Source;
    }
    if (scenario == "offset") {
        active = both;
        active.Modes[0].Info.Source.Position.X = 1920;
        active.Modes[1].Info.Source.Position.X = 0;
    }
    if (scenario == "physical") active = candidate;
    if (scenario == "other") active = One(@"DISPLAY\OTHER\1", 4);
    if (scenario == "with-extra" || scenario == "extra-only") {
        var extra = One(@"DISPLAY\OTHER\1", 4);
        var desktop = ExtendWithOwned(candidate, extra, extra.Identities[0]);
        var all = ExtendWithOwned(desktop, active, Own);
        available = Parse(Serialize(all));
        active = scenario == "with-extra" ? all : desktop;
    }
    if (scenario == "edited") active.Modes[0].Info.Source.Width = 1600;
    if (scenario == "timing") active.Paths[0].Target.Refresh = new Rational { Numerator = 60000, Denominator = 1001 };
    if (scenario == "partial") { active = both; active.Modes[0].Info.Source.Width = 1600; }
    if (scenario.StartsWith("empty")) {
        active = new NativeLayout { Paths = new DisplayPath[0], Modes = new Mode[0], Identities = new string[0] };
        if (scenario == "empty-missing") available.Paths[0].Target.Available = false;
        if (scenario == "empty-other") available.Identities[0] = @"DISPLAY\OTHER\1";
    }
}
public static void StopOwned() { active = Without(active, Own); }
public static void ChangePrimary(bool keepOld) {
    var next = One(@"DISPLAY\NEW\1", 4);
    next.Modes[0].Info.Source.Width = 2560;
    next.Modes[0].Info.Source.Height = 1440;
    next.Paths[0].Target.Refresh = new Rational { Numerator = 144, Denominator = 1 };
    active = keepOld ? ExtendWithOwned(next, One(Physical, 3), Physical) : next;
}
public static void UserEdit() { active.Modes[0].Info.Source.Width = 1440; }
public static bool Edited() { return active.Modes[0].Info.Source.Width == 1440; }
public static bool Both() {
    return active.Paths.Length == 2 && active.Identities[0] == Physical && active.Identities[1] == Own &&
        active.Modes[1].Info.Source.Position.X == 1920;
}
private static NativeLayout Query(uint flags) {
    if (FailQuery) throw new DisplayFailure("display-query-failed", 5);
    return flags == QdcActivePaths ? Parse(Serialize(active), true) : available;
}
private static void Apply(NativeLayout layout, Action beforeApply) {
    if (layout.Paths.Length == 0) throw new Exception("zero output");
    if (Hotplug) active = One(@"DISPLAY\OTHER\1", 4);
    if (beforeApply != null) beforeApply();
    if (RefuseCommit && layout.Paths.Length == 1 && layout.Identities[0] == Physical)
        throw new DisplayFailure("display-apply-failed", 87);
    active = Parse(Serialize(layout));
    ++Applies;
}
private static string OutputName(DisplayPath path) {
    return path.Target.Adapter.Low == 2 ? @"\\.\DISPLAY7" : path.Target.Adapter.Low == 4 ? @"\\.\DISPLAY4" : @"\\.\DISPLAY3";
}
private static bool? PhysicalPower(string output, bool wake = false) {
    if (wake) { ++Wakes; if (WakeWorks) Power = true; }
    return Power;
}
private static double? ReadScale(DisplayPath path) { return path.Target.Adapter.Low == 4 ? 150 : 125; }
'@
foreach($signature in @('private static NativeLayout Query(uint flags)',
        'private static extern int SetDisplayConfig(',
        'private static void Apply(NativeLayout layout, Action beforeApply)',
        'private static string OutputName(DisplayPath path)',
        'private static bool? PhysicalPower(string output,bool wake=false)',
        'private static double? ReadScale(DisplayPath path)')) {
    if(-not $source.Contains($signature)){throw "Native boundary changed: $signature"}
    $source=$source.Replace($signature,($signature -replace ' (\w+)\(', ' Unused$1('))
}
$source=$source.Replace('private static JavaScriptSerializer Serializer()',($fixture+[Environment]::NewLine+'private static JavaScriptSerializer Serializer()'))
$source+=@'
namespace LLRemote {
    public static class VirtualDisplayDevice {
        public static string Monitor;
        public static int Disables;
        public static bool Enabled;
        public static string FindMonitor() { return Monitor; }
        public static void Disable() { ++Disables; Enabled = false; VirtualDisplayTopology.StopOwned(); }
    }
}
'@
Add-Type -TypeDefinition $source -ReferencedAssemblies 'System.Web.Extensions','System.Core'
$tokens=$null
$errors=$null
$ast=[Management.Automation.Language.Parser]::ParseFile([IO.Path]::Combine($component,'ConfigureVirtualDisplay.ps1'),[ref]$tokens,[ref]$errors)
if($errors.Count){throw 'Production script parse failed'}
foreach($name in @('Fail','Phase','FailNativeResult','PackagePending','SaveDeferredLayout','ClearDeferredLayout','RememberActiveLayout','RequireSafeDisable','TestPhysicalCapture','UseCurrentDesktop','ReturnPhysicalDisplay',
        'CapturePhysicalLayout','ModeConfigXml','ConfigureAutomaticMode','NoReparse')) {
    $node=$ast.Find({param($n) $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $name},$true)
    if($null -eq $node){throw "Production function missing: $name"}
    . ([scriptblock]::Create($node.Extent.Text))
}
$script:passed=0
function Assert-Return([bool]$Condition,[string]$Label) {
    if(-not $Condition){throw "Display return failed: $Label"}
    $script:passed++
}
function WriteState { $script:writes++ }
function RequireInstalled { return @{enabled=[LLRemote.VirtualDisplayDevice]::Enabled;problemCode=$script:problem;
    configurationResult=$script:configuration;bootDisabled=$script:bootDisabledFlag} }
function ConfirmPhysicalCapture([string]$OutputName) {
    if($OutputName -ne $script:expectedOutput){throw 'Wrong physical output'}
    $script:checks++
    if($script:checkEdit){ [LLRemote.VirtualDisplayTopology]::UserEdit() }
    if($script:checks -eq 1 -and $script:mustStage -and -not [LLRemote.VirtualDisplayTopology]::Both()){throw 'Virtual dropped before capture'}
    return $script:checks -ne $script:failAt
}
function Reset-Return([string]$Scenario='inactive') {
    $script:expectedOutput=if($Scenario -eq 'other'){'\\.\DISPLAY4'}else{'\\.\DISPLAY3'}
    [LLRemote.VirtualDisplayTopology]::Reset($Scenario)
    [LLRemote.VirtualDisplayDevice]::Monitor='DISPLAY\LL_TEST\1'
    [LLRemote.VirtualDisplayDevice]::Disables=0
    [LLRemote.VirtualDisplayDevice]::Enabled=-not $Scenario.StartsWith('empty')
    $script:problem=22
    $script:configuration=0
    $script:bootDisabledFlag=$true
    $script:CheckCapture=$true
    $script:checks=$script:writes=$script:failAt=0
    $script:checkEdit=$false
    $script:mustStage=$Scenario -eq 'inactive'
    $script:manifest=@{version='fixture'}
    $script:state=[pscustomobject]@{
        phase='installed';version='fixture';bindingFromInf=$null
        originalRestoreDeferred=$true;preferredPhysicalIdentity='DISPLAY\ORIGINAL\1'
        originalInstallLayout=[LLRemote.VirtualDisplayTopology]::SavedPhysical()
        appliedInstallLayout=[LLRemote.VirtualDisplayTopology]::SavedVirtual()
        lastPhysicalLayout=[LLRemote.VirtualDisplayTopology]::SavedPhysical()
        monitorInstance='DISPLAY\LL_TEST\1'
    }
}
function Assert-Kept([string]$Label) {
    Assert-Return ([LLRemote.VirtualDisplayDevice]::Disables -eq 0 -and $script:state.originalRestoreDeferred) "$Label journal and device"
    Assert-Return ([LLRemote.VirtualDisplayTopology]::SoleOwnedOutput('DISPLAY\LL_TEST\1') -eq '\\.\DISPLAY7') "$Label virtual capture"
}
function New-DeferredRequest {
    return @{monitorInstance=$state.monitorInstance;originalLayout=$state.originalInstallLayout;
        appliedLayout=$state.appliedInstallLayout;deferOnly=$true}
}
foreach($failure in @(0,1,2)) {
    Reset-Return 'physical'
    [LLRemote.VirtualDisplayDevice]::Enabled=$false
    [LLRemote.VirtualDisplayTopology]::UserEdit()
    $failAt=$failure
    $result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true}
    Assert-Return ([LLRemote.VirtualDisplayTopology]::Edited() -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'a changed physical mode is never overwritten'
    Assert-Return (($result.restored -eq ($failure -eq 0)) -and ($state.originalRestoreDeferred -eq ($failure -ne 0))) 'adopt the current mode only after two confirmations'
}
Reset-Return 'other'
[LLRemote.VirtualDisplayDevice]::Enabled=$false
$result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true}
Assert-Return ($result.restored -and $writes -eq 1 -and $checks -eq 2 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'a live replacement desktop retires the old session without changing the display'
Reset-Return 'empty'
[LLRemote.VirtualDisplayDevice]::Monitor=$null
$result=ReturnPhysicalDisplay @{allowInactive=$false;checkRetained=$true}
Assert-Return ($result.empty -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'passive boot observation'
$result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true}
Assert-Return ($result.restored -and $result.rebound -and $checks -eq 2 -and $writes -eq 1) 'disabled on reboot restores original with new LUID'
Assert-Return ([LLRemote.VirtualDisplayTopology]::Applies -eq 1 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'no rollback to empty'
foreach($failure in @(1,2)) {
    Reset-Return 'empty'
    $failAt=$failure
    $result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true}
    Assert-Return (-not $result.restored -and $state.originalRestoreDeferred -and [LLRemote.VirtualDisplayTopology]::MatchesCurrent($state.lastPhysicalLayout)) "boot capture fail $failure retains live physical"
    Assert-Return ((ReturnPhysicalDisplay (New-DeferredRequest)).deferred -and $writes -eq 0) 'DXGI unavailable keeps machine record'
}
foreach($case in @('empty-missing','empty-other','empty-refused')) {
    Reset-Return $case
    [LLRemote.VirtualDisplayTopology]::RefuseCommit=$case -eq 'empty-refused'
    $result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true}
    Assert-Return ($result.empty -and -not $result.restored -and $checks -eq 0 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) "$case does not take over"
    $result=ReturnPhysicalDisplay (New-DeferredRequest)
    Assert-Return ($result.deferred -and $result.bootDisabled -and $writes -eq 0 -and $state.originalRestoreDeferred) "$case retained machine layout"
}
foreach($case in @('version','problem','query','enabled','flag','applied','original','monitor','deferred')) {
    Reset-Return 'empty'
    $local=New-DeferredRequest
    switch($case){
        'version' {$state.version='unknown'}
        'problem' {$script:problem=31}
        'query' {$script:configuration=5}
        'enabled' {[LLRemote.VirtualDisplayDevice]::Enabled=$true}
        'flag' {$script:bootDisabledFlag=$false}
        'applied' {$state.appliedInstallLayout+=' '}
        'original' {$state.originalInstallLayout+=' '}
        'monitor' {$state.monitorInstance='DISPLAY\OTHER\1'}
        'deferred' {$state.originalRestoreDeferred=$false}
    }
    Assert-Return (-not (ReturnPhysicalDisplay $local).deferred) "$case refuses journal handoff"
    $local.deferOnly=$false
    $local.allowInactive=$true
    $result=ReturnPhysicalDisplay $local
    Assert-Return (-not $result.restored -and $writes -eq 0 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) "$case cannot authorize empty recovery"
}
Reset-Return 'empty'
[LLRemote.VirtualDisplayTopology]::FailQuery=$true
try { $null=ReturnPhysicalDisplay (New-DeferredRequest); throw 'query failure was accepted' }
catch { if($_.Exception.GetBaseException().Message -ne 'display-query-failed'){throw} }
Assert-Return ($writes -eq 0) 'query error is not zero paths'
Reset-Return 'empty'
[LLRemote.VirtualDisplayTopology]::Hotplug=$true
try { $null=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true}; throw 'unexpected apply' }
catch { if($_.Exception.GetBaseException().Message -ne 'display-layout-changed'){throw} }
Assert-Return ($writes -eq 0 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'hotplug blocks restore'
Reset-Return 'empty'
[LLRemote.VirtualDisplayTopology]::Hotplug=$true
$result=[LLRemote.VirtualDisplayTopology]::Activate($state.monitorInstance,1920,1080,60,$true) | ConvertFrom-Json
Assert-Return ($result.error -eq 'physical-returned' -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'hotplug blocks early virtual activation'
foreach($scenario in @('inactive','both','offset','physical')) {
    Reset-Return $scenario
    $result=ReturnPhysicalDisplay @{allowInactive=$true}
    Assert-Return ($result.restored -and $checks -eq 2) "$scenario capture before and after"
    Assert-Return ([LLRemote.VirtualDisplayDevice]::Disables -eq 1 -and -not $state.originalRestoreDeferred -and $writes -eq 1) "$scenario disabled after confirmation"
    Assert-Return ([LLRemote.VirtualDisplayTopology]::MatchesCurrent($state.lastPhysicalLayout)) "$scenario original restored"
}
Reset-Return
$state.originalRestoreDeferred=$false
$result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true}
Assert-Return ($result.restored -and $checks -eq 2 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 1) 'retained adapter after boot without a journal'
Reset-Return
$state.originalRestoreDeferred=$false
$state.originalInstallLayout=$state.appliedInstallLayout=$null
RememberActiveLayout ([LLRemote.VirtualDisplayTopology]::SavedPhysical()) ([LLRemote.VirtualDisplayTopology]::SavedVirtual()) $state.monitorInstance
Assert-Return ($state.originalRestoreDeferred -and $writes -eq 1 -and $state.originalInstallLayout -eq $state.lastPhysicalLayout) 'machine record survives portable Data removal'
$result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true}
Assert-Return ($result.restored -and $checks -eq 2 -and -not $state.originalRestoreDeferred -and [LLRemote.VirtualDisplayDevice]::Disables -eq 1) 'fresh install reuses adapter and clears successful return'
foreach($case in @('phase','version','bindingFromInf','override')) {
    Reset-Return
    $request=@{allowInactive=$true;checkRetained=$true;wake=$true}
    if($case -eq 'override'){$request.originalLayout=$state.lastPhysicalLayout}
    else {$state.$case='changed'}
    $result=ReturnPhysicalDisplay $request
    Assert-Return (-not $result.restored -and $checks -eq 0 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) "$case changed after inventory"
    Assert-Kept $case
}
foreach($case in @('original','edited','foreign','missing')) {
    Reset-Return
    $original=$state.lastPhysicalLayout
    $applied=$state.appliedInstallLayout
    $monitor=$state.monitorInstance
    if($case -eq 'original'){$original=$applied}
    if($case -eq 'edited'){[LLRemote.VirtualDisplayTopology]::UserEdit()}
    if($case -eq 'foreign'){$monitor='DISPLAY\OTHER\1'}
    if($case -eq 'missing'){$applied=''}
    $rejected=$false
    try {RememberActiveLayout $original $applied $monitor}
    catch {$rejected=$_.Exception.GetBaseException().Message -eq 'topology-conflict'}
    Assert-Return ($rejected -and $writes -eq 0 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) "$case activation cannot replace machine record"
}
Reset-Return
$state.monitorInstance='DISPLAY\OLD\1'
$result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true}
Assert-Return (-not $result.restored -and $checks -eq 0 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'machine record cannot target a different monitor after reinstall'
Reset-Return
$state.originalRestoreDeferred=$false
$state.monitorInstance='DISPLAY\OLD\1'
$result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true}
Assert-Return (-not $result.restored -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'retained adapter identity changed'
Reset-Return 'both'
$failAt=2
$result=ReturnPhysicalDisplay @{allowInactive=$true}
Assert-Return (-not $result.restored -and [LLRemote.VirtualDisplayTopology]::Both() -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'a hot-plugged desktop keeps its virtual output on failed final capture'
foreach($scenario in @('missing','stranger','edited','other','partial')) {
    Reset-Return $scenario
    $result=ReturnPhysicalDisplay @{allowInactive=$true;wake=$true}
    Assert-Return (-not $result.restored -and $checks -eq 0 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) "$scenario no speculative apply"
    Assert-Return ([LLRemote.VirtualDisplayDevice]::Disables -eq 0 -and $writes -eq 0) "$scenario no disable or write"
}
Reset-Return
$result=ReturnPhysicalDisplay @{allowInactive=$false}
Assert-Return ($result.connected -and -not $result.restored -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'passive EDID observation'
Assert-Kept 'observation'
foreach($failure in @(1,2)) {
    Reset-Return
    $failAt=$failure
    $result=ReturnPhysicalDisplay @{allowInactive=$true}
    Assert-Return (-not $result.restored -and $checks -eq $failure) "capture refusal $failure"
    Assert-Kept "capture refusal $failure"
}
Reset-Return
[LLRemote.VirtualDisplayTopology]::Power=$false
$result=ReturnPhysicalDisplay @{allowInactive=$true}
Assert-Return (-not $result.restored -and [LLRemote.VirtualDisplayTopology]::Wakes -eq 0) 'no unsolicited DDC wake'
Assert-Kept 'standby'
$result=ReturnPhysicalDisplay @{allowInactive=$true;wake=$true}
Assert-Return ($result.restored -and [LLRemote.VirtualDisplayTopology]::Wakes -eq 1) 'explicit wake'
Reset-Return
[LLRemote.VirtualDisplayTopology]::Power=$false
[LLRemote.VirtualDisplayTopology]::WakeWorks=$false
$result=ReturnPhysicalDisplay @{allowInactive=$true;wake=$true}
Assert-Kept 'DDC wake failed'
Reset-Return
[LLRemote.VirtualDisplayTopology]::RefuseCommit=$true
try { $result=ReturnPhysicalDisplay @{allowInactive=$true}; throw 'unexpected commit' }
catch { if($_.Exception.GetBaseException().Message -ne 'display-apply-failed'){throw} }
Assert-Kept 'commit refused'
Reset-Return
$checkEdit=$true
try { $result=ReturnPhysicalDisplay @{allowInactive=$true}; throw 'unexpected overwrite' }
catch { if($_.Exception.GetBaseException().Message -ne 'display-restore-pending'){throw} }
Assert-Return ([LLRemote.VirtualDisplayTopology]::Edited() -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'concurrent user edits preserved'
Reset-Return
$result=ReturnPhysicalDisplay @{allowInactive=$true;monitorInstance='DISPLAY\OTHER\1'}
Assert-Return (-not $result.restored -and $checks -eq 0) 'mismatched owned monitor'
$CheckCapture=$false
$result=ReturnPhysicalDisplay @{allowInactive=$true}
Assert-Return (-not $result.restored -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'no parent acknowledgement'
$result=ReturnPhysicalDisplay (New-DeferredRequest)
Assert-Return ($result.deferred -and $writes -eq 0 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'defer does not reapply or rewrite the protected record'
Assert-Kept 'defer'
foreach($scenario in @('edited','timing','partial','physical','both')) {
    foreach($failure in @(0,1,2)) {
        Reset-Return $scenario
        if($scenario -eq 'physical'){[LLRemote.VirtualDisplayTopology]::UserEdit()}
        $before=[LLRemote.VirtualDisplayTopology]::Capture()
        $local=New-DeferredRequest
        $result=ReturnPhysicalDisplay $local
        Assert-Return ($result.deferred -and $writes -eq 0 -and $checks -eq 0 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) "$scenario read-only handoff"
        $failAt=$failure
        $local.deferOnly=$false
        $local.allowInactive=$true
        $result=ReturnPhysicalDisplay $local
        if($failure) {
            Assert-Return (-not $result.restored -and [LLRemote.VirtualDisplayTopology]::MatchesCurrent($before)) "$scenario rollback preserves live mode $failure"
            Assert-Return ($writes -eq 0 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) "$scenario retains working output $failure"
        } else {
            Assert-Return ($result.restored -and $checks -eq 2 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 1) "$scenario confirmed before disabling"
            if($scenario -eq 'physical'){Assert-Return ([LLRemote.VirtualDisplayTopology]::Edited() -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'live physical mode preserved'}
            if($scenario -eq 'partial'){Assert-Return (($state.lastPhysicalLayout | ConvertFrom-Json).semantic[0].Contains('|1600|')) 'returned monitor keeps new resolution'}
        }
    }
}
Reset-Return 'physical'
[LLRemote.VirtualDisplayDevice]::Enabled=$false
[LLRemote.VirtualDisplayTopology]::UserEdit()
$result=ReturnPhysicalDisplay (New-DeferredRequest)
Assert-Return ($result.deferred -and $result.bootDisabled -and $writes -eq 0) 'boot with changed physical mode can release stale journal before DXGI is ready'
foreach($scenario in @('edited','partial','other')) {
    Reset-Return $scenario
    $local=New-DeferredRequest
    $local.appliedLayout+=' '
    Assert-Return (-not (ReturnPhysicalDisplay $local).deferred -and $writes -eq 0) "$scenario refuses unsafe handoff"
}
Reset-Return 'edited'
$result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true}
Assert-Return ($result.restored -and $checks -eq 2) 'retained machine record alone can recover a changed LL mode'
function Set-PreviousDesktop {
    $state.originalInstallLayout=$state.lastPhysicalLayout=[LLRemote.VirtualDisplayTopology]::SavedPreviousDesktop()
    $state.preferredPhysicalIdentity='DISPLAY\PREVIOUS\1'
    $state | Add-Member -NotePropertyName physicalScale -NotePropertyValue @{sourceIdentity='DISPLAY\PREVIOUS\1';scalePercent=200} -Force
}
foreach($scenario in @('physical','other','extra-only')) {
    foreach($failure in @(0,1,2)) {
        Reset-Return $scenario
        Set-PreviousDesktop
        [LLRemote.VirtualDisplayDevice]::Enabled=$false
        [LLRemote.VirtualDisplayDevice]::Monitor=$null
        $before=[LLRemote.VirtualDisplayTopology]::Capture()
        $local=New-DeferredRequest
        $handoff=ReturnPhysicalDisplay $local
        Assert-Return ($handoff.deferred -and $handoff.bootDisabled -and $writes -eq 0) "$scenario release despite changed targets"
        $failAt=$failure
        $local.deferOnly=$false
        $local.wake=$true
        $local.allowInactive=$true
        $result=ReturnPhysicalDisplay $local
        Assert-Return ($result.layoutKind -eq 'current' -and $result.restored -eq ($failure -eq 0)) "$scenario different desktop capture $failure"
        Assert-Return ($state.originalRestoreDeferred -eq ($failure -ne 0) -and $writes -eq [int]($failure -eq 0)) "$scenario retains evidence until confirmed $failure"
        Assert-Return ([LLRemote.VirtualDisplayTopology]::MatchesCurrent($before) -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0 -and [LLRemote.VirtualDisplayTopology]::Wakes -eq 0 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) "$scenario no desktop or device changes"
        if(-not $failure) {
            Assert-Return ([LLRemote.VirtualDisplayTopology]::MatchesCurrent($state.lastPhysicalLayout) -and $state.preferredPhysicalIdentity -ne 'DISPLAY\PREVIOUS\1') "$scenario new baseline"
        }
    }
}
Reset-Return 'physical'
Set-PreviousDesktop
[LLRemote.VirtualDisplayDevice]::Enabled=$false
$checkEdit=$true
$result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true}
Assert-Return (-not $result.restored -and $writes -eq 0 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'desktop change during capture does not commit a stale baseline'
Reset-Return 'physical'
Set-PreviousDesktop
$result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true;closeOwned=$true}
Assert-Return ($result.restored -and $checks -eq 2 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 1) 'idle LL adapter with different live desktop needs no layout apply'
Reset-Return 'empty'
$result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true;closeOwned=$true}
Assert-Return ($result.empty -and $writes -eq 0 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'explicit off never reconnects an old target over an already stopped device'
Reset-Return 'inactive'
Set-PreviousDesktop
$result=ReturnPhysicalDisplay @{allowInactive=$true;checkRetained=$true;closeOwned=$true}
Assert-Return (-not $result.restored -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'a missing desktop cannot replace the only live LL output'
Assert-Kept 'old desktop missing'
foreach($scenario in @('both','offset','with-extra')) {
    foreach($failure in @(0,1,2)) {
        Reset-Return $scenario
        Set-PreviousDesktop
        $before=[LLRemote.VirtualDisplayTopology]::Capture()
        $result=ReturnPhysicalDisplay @{checkRetained=$true;allowInactive=$true;wake=$true}
        Assert-Return (-not $result.restored -and $checks -eq 0 -and $writes -eq 0 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) "$scenario automatic wake preserves changed desktop"
        $failAt=$failure
        $result=ReturnPhysicalDisplay @{checkRetained=$true;allowInactive=$true;wake=$true;closeOwned=$true}
        if($failure) {
            Assert-Return (-not $result.restored -and [LLRemote.VirtualDisplayTopology]::MatchesCurrent($before) -and $writes -eq 0 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) "$scenario mixed rollback $failure"
        } else {
            $after=[LLRemote.VirtualDisplayTopology]::Capture() | ConvertFrom-Json
            Assert-Return ($result.restored -and $checks -eq 2 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 1 -and $after.targetIdentities -contains 'DISPLAY\ORIGINAL\1' -and $after.targetIdentities -notcontains 'DISPLAY\LL_TEST\1') "$scenario only LL is removed"
            if($scenario -eq 'with-extra'){Assert-Return ($after.targetIdentities -contains 'DISPLAY\OTHER\1' -and $after.pathCount -eq 2) 'third-party target retained'}
        }
    }
}
Reset-Return 'physical'
$local=New-DeferredRequest
[LLRemote.VirtualDisplayDevice]::Enabled=$false
[LLRemote.VirtualDisplayTopology]::UserEdit()
$state.originalRestoreDeferred=$false
$state.originalInstallLayout=$state.appliedInstallLayout=$null
$script:configuration=5
Assert-Return (-not (ReturnPhysicalDisplay $local).deferred) 'missing machine session alone cannot clear a journal'
$script:configuration=0
$result=ReturnPhysicalDisplay $local
Assert-Return ($result.completed -and $result.deferred -and $writes -eq 0 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'a verified stopped device does not require the last completed desktop'
$state.lastPhysicalLayout=[LLRemote.VirtualDisplayTopology]::Capture()
$result=ReturnPhysicalDisplay $local
Assert-Return ($result.completed -and $result.deferred -and $result.bootDisabled -and $writes -eq 0) 'already finished machine transaction retires only stale local journal'
Reset-Return
$local=New-DeferredRequest
$local.deferOnly=$false
$local.allowInactive=$true
$state.originalInstallLayout+=' '
$result=ReturnPhysicalDisplay $local
Assert-Return ($result.layoutKind -eq 'record-mismatch' -and $writes -eq 0 -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'a newer machine record cannot be replaced by an old local journal'
function OwnedDevice {return RequireInstalled}
foreach($scenario in @('physical','other','extra-only','both','clone','offset','with-extra','partial')) {
    foreach($enabled in @($true,$false)) {
        Reset-Return $scenario
        if(-not $enabled -and $scenario -notin @('physical','other','extra-only')){continue}
        [LLRemote.VirtualDisplayDevice]::Enabled=$enabled
        if(-not $enabled){[LLRemote.VirtualDisplayDevice]::Monitor=$null}
        if($scenario -eq 'physical'){[LLRemote.VirtualDisplayTopology]::UserEdit()}
        $state.originalInstallLayout='invalid-old-record'
        $state.appliedInstallLayout=$null
        $state.monitorInstance='DISPLAY\OLD\1'
        $CheckCapture=$false
        [LLRemote.VirtualDisplayTopology]::Power=$false
        $result=UseCurrentDesktop $false
        Assert-Return ($result.confirmed -eq (-not $enabled) -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) "$scenario logon never stops a device"
        if($enabled){$result=UseCurrentDesktop $true}
        Assert-Return ($result.confirmed -and -not $state.originalRestoreDeferred -and $writes -eq 1) "$scenario keeps the live desktop, regardless of old records"
        Assert-Return ([LLRemote.VirtualDisplayTopology]::MatchesCurrent($state.lastPhysicalLayout) -and
            [LLRemote.VirtualDisplayDevice]::Disables -eq [int]$enabled -and $checks -eq 0 -and
            [LLRemote.VirtualDisplayTopology]::Applies -eq 0 -and [LLRemote.VirtualDisplayTopology]::Wakes -eq 0) "$scenario only stops LL without DXGI or mode changes"
        $count=($state.lastPhysicalLayout | ConvertFrom-Json).pathCount
        Assert-Return ($count -eq $(if($scenario -in @('extra-only','with-extra')){2}else{1})) "$scenario keeps every non-LL path"
    }
}
foreach($scenario in @('empty','inactive','edited','timing')) {
    Reset-Return $scenario
    Assert-Return (-not (UseCurrentDesktop $true).confirmed -and $writes -eq 0 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) "$scenario no alternative output"
}
Reset-Return 'both'
[LLRemote.VirtualDisplayDevice]::Monitor=$null
Assert-Return (-not (UseCurrentDesktop $true).confirmed -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'unidentified device cannot be disabled'
Reset-Return 'both'
$script:configuration=5
Assert-Return (-not (UseCurrentDesktop $true).confirmed -and $writes -eq 0 -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'PnP failure preserves both outputs'
Reset-Return 'physical'
[LLRemote.VirtualDisplayDevice]::Enabled=$false
$script:bootDisabledFlag=$false
Assert-Return ((UseCurrentDesktop $true).confirmed -and $writes -eq 1) 'boot flag does not gate a live desktop'
Reset-Return 'both'
$before=[LLRemote.VirtualDisplayTopology]::Capture()
[LLRemote.VirtualDisplayTopology]::UserEdit()
$result=[LLRemote.VirtualDisplayTopology]::Restore($state.lastPhysicalLayout,$state.appliedInstallLayout,$state.monitorInstance,$false,$true,$true,$before) | ConvertFrom-Json
Assert-Return ($result.conflict -and [LLRemote.VirtualDisplayTopology]::Applies -eq 0) 'a change after the capture check blocks commit'
$own='DISPLAY\LL_TEST\1'
$saved=[LLRemote.VirtualDisplayTopology]::SavedVirtual()
foreach($scenario in @('both','physical','other','edited')) {
    Reset-Return $scenario
    Assert-Return (-not [LLRemote.VirtualDisplayTopology]::RefreshOwnedOutput($own,$saved) -and [LLRemote.VirtualDisplayTopology]::Refreshes -eq 0) "$scenario refresh refused"
}
Reset-Return
Assert-Return (-not [LLRemote.VirtualDisplayTopology]::RefreshOwnedOutput('DISPLAY\OTHER\1',$saved)) 'foreign target rejected'
Assert-Return ([LLRemote.VirtualDisplayTopology]::RefreshOwnedOutput($own,$saved) -eq '\\.\DISPLAY7' -and [LLRemote.VirtualDisplayTopology]::Refreshes -eq 1) 'refresh only current output'
Assert-Kept 'refresh'
Reset-Return
[LLRemote.VirtualDisplayTopology]::EditDuringTest=$true
Assert-Return (-not [LLRemote.VirtualDisplayTopology]::RefreshOwnedOutput($own,$saved) -and [LLRemote.VirtualDisplayTopology]::Refreshes -eq 0) 'recheck before reset'
Reset-Return
[LLRemote.VirtualDisplayTopology]::EditAfterReset=$true
Assert-Return (-not [LLRemote.VirtualDisplayTopology]::RefreshOwnedOutput($own,$saved) -and [LLRemote.VirtualDisplayTopology]::Edited()) 'recheck after reset'
Reset-Return
[LLRemote.VirtualDisplayTopology]::RefuseReset=$true
Assert-Return (-not [LLRemote.VirtualDisplayTopology]::RefreshOwnedOutput($own,$saved)) 'reset failure reported'
Assert-Kept 'failed refresh'
$physical=[LLRemote.VirtualDisplayTopology]::SavedPhysical()
foreach($scenario in @('both','inactive','other','edited')) {
    Reset-Return $scenario
    Assert-Return (-not [LLRemote.VirtualDisplayTopology]::RefreshReturnedOutput($own,$physical) -and [LLRemote.VirtualDisplayTopology]::Refreshes -eq 0) "$scenario physical refresh refused"
}
Reset-Return
Assert-Return (-not [LLRemote.VirtualDisplayTopology]::RefreshReturnedOutput($own,$saved)) 'LL virtual path is never a physical refresh target'
Reset-Return 'physical'
Assert-Return ([LLRemote.VirtualDisplayTopology]::RefreshReturnedOutput($own,$physical) -eq '\\.\DISPLAY3' -and [LLRemote.VirtualDisplayTopology]::Refreshes -eq 1) 'sole returned monitor reuses the exact live mode'
Assert-Return ([LLRemote.VirtualDisplayDevice]::Disables -eq 0 -and [LLRemote.VirtualDisplayTopology]::Wakes -eq 0) 'no device or power change during refresh'
Reset-Return 'physical'
[LLRemote.VirtualDisplayTopology]::Power=$false
Assert-Return (-not [LLRemote.VirtualDisplayTopology]::RefreshReturnedOutput($own,$physical) -and [LLRemote.VirtualDisplayTopology]::Refreshes -eq 0) 'never wake for a stale refresh'
Reset-Return 'physical'
[LLRemote.VirtualDisplayTopology]::EditDuringTest=$true
Assert-Return (-not [LLRemote.VirtualDisplayTopology]::RefreshReturnedOutput($own,$physical) -and [LLRemote.VirtualDisplayTopology]::Refreshes -eq 0) 'concurrent physical mode change cancels refresh'

# Hybrid graphics regression. Use the real mode writer with only the CCD,
# device and file-ownership boundaries replaced. Never touch installed VDD.
Reset-Return 'physical'
$script:state.originalRestoreDeferred=$false
[LLRemote.VirtualDisplayDevice]::Enabled=$false
Set-PreviousDesktop
$state.originalRestoreDeferred=$true
$captured=CapturePhysicalLayout
Assert-Return (-not $captured.fallback -and $captured.sourceIdentity -eq 'DISPLAY\ORIGINAL\1' -and $state.physicalScale.scalePercent -eq 125) 're-enable uses live resolution and DPI even before deferred capture completes'
Assert-Return ($state.originalRestoreDeferred -and $state.originalInstallLayout -eq [LLRemote.VirtualDisplayTopology]::SavedPreviousDesktop()) 'capture leaves pending backup intact'
Reset-Return 'physical'
$state.originalRestoreDeferred=$false
[LLRemote.VirtualDisplayDevice]::Enabled=$false
$xmlNode=$ast.Find({param($n) $n -is [Management.Automation.Language.AssignmentStatementAst] -and $n.Left.Extent.Text -eq '$script:configXml'},$true)
. ([scriptblock]::Create($xmlNode.Extent.Text))
$taskRoot=[IO.Path]::GetFullPath([IO.Path]::Combine($component,'..','.work','virtual-display-auto-mode-fixture','gpu'))
NoReparse $taskRoot
[IO.Directory]::CreateDirectory($taskRoot) | Out-Null
$taskFile=[IO.Path]::Combine($taskRoot,'vdd_settings.xml')
NoReparse $taskFile
[IO.File]::WriteAllText($taskFile,$script:configXml,(New-Object Text.UTF8Encoding($false)))
$script:state | Add-Member -NotePropertyName configHash -NotePropertyValue (Get-FileHash -LiteralPath $taskFile).Hash
function ReadOwnedModeConfig {
    return @{file=$taskFile;hash=(Get-FileHash -LiteralPath $taskFile).Hash;xml=[IO.File]::ReadAllText($taskFile)}
}
$captured=CapturePhysicalLayout
Assert-Return ($captured.outputName -eq '\\.\DISPLAY3' -and $captured.sourceIdentity -eq 'DISPLAY\ORIGINAL\1') 'live selected output paired with monitor'
foreach($gpu in @('Intel(R) UHD Graphics 620','Intel(R) Iris(R) Xe Graphics','GPU & Render <2>')) {
    $request=@{sourceIdentity=$captured.sourceIdentity;physicalOutput=$captured.outputName;renderAdapter=$gpu}
    $mode=ConfigureAutomaticMode $captured.layout
    $xml=[xml][IO.File]::ReadAllText($taskFile)
    Assert-Return ($xml.vdd_settings.gpu.friendlyname -ceq $gpu) "exact XML adapter name $gpu"
    Assert-Return ($mode.width -eq 1920 -and $mode.refreshRate -eq 60 -and $mode.scalePercent -eq 125) 'adapter choice preserves mode and DPI'
    Assert-Return ((Get-FileHash -LiteralPath $taskFile).Hash -eq $script:state.configHash) 'adapter update participates in the owned file transaction'
}
$hash=$script:state.configHash
$request=@{}
$null=ConfigureAutomaticMode $captured.layout
Assert-Return ((Get-FileHash -LiteralPath $taskFile).Hash -eq $hash) 'missing live GPU keeps the same verified monitor binding'
foreach($bad in @(
    @{sourceIdentity='DISPLAY\UNRELATED\1';physicalOutput=$captured.outputName;renderAdapter='GPU'},
    @{sourceIdentity=$captured.sourceIdentity;physicalOutput='\\.\DISPLAY7';renderAdapter='GPU'},
    @{sourceIdentity=$captured.sourceIdentity;physicalOutput=$captured.outputName;renderAdapter="name`nother"},
    @{sourceIdentity=$captured.sourceIdentity;physicalOutput=$captured.outputName;renderAdapter=('x'*128)}
)) {
    $request=$bad
    $rejected=$false
    try {$null=ConfigureAutomaticMode $captured.layout}
    catch {$rejected=$_.Exception.Message -in @('topology-conflict','invalid-render-adapter')}
    Assert-Return ($rejected -and (Get-FileHash -LiteralPath $taskFile).Hash -eq $hash) 'reused output or invalid GPU name refused'
}
$request=@{sourceIdentity=$captured.sourceIdentity;physicalOutput=$captured.outputName;renderAdapter='NVIDIA GeForce MX150'}
[LLRemote.VirtualDisplayDevice]::Enabled=$true
$null=ConfigureAutomaticMode $captured.layout
Assert-Return ((Get-FileHash -LiteralPath $taskFile).Hash -eq $hash -and [LLRemote.VirtualDisplayDevice]::Disables -eq 0) 'active output is not restarted to change GPUs'
$script:state.automaticMode.sourceIdentity='DISPLAY\OTHER\1'
[LLRemote.VirtualDisplayDevice]::Enabled=$false
$request=@{}
$null=ConfigureAutomaticMode $captured.layout
$xml=[xml][IO.File]::ReadAllText($taskFile)
Assert-Return ($xml.vdd_settings.gpu.friendlyname -eq 'default') 'unknown monitor does not inherit another GPU'
foreach($keepOld in @($false,$true)) {
    [LLRemote.VirtualDisplayTopology]::Reset('physical')
    Assert-Return (UseCurrentDesktop $true).confirmed 'turn off on the old desktop'
    $captured=CapturePhysicalLayout
    $mode=ConfigureAutomaticMode $captured.layout
    Assert-Return ($mode.sourceIdentity -eq 'DISPLAY\ORIGINAL\1' -and $mode.width -eq 1920 -and
        $mode.refreshRate -eq 60 -and $mode.scalePercent -eq 125) 'old screen identified'
    [LLRemote.VirtualDisplayTopology]::ChangePrimary($keepOld)
    Assert-Return (UseCurrentDesktop $true).confirmed 'reopen after changing the primary display'
    $captured=CapturePhysicalLayout
    $mode=ConfigureAutomaticMode $captured.layout
    Assert-Return (-not $captured.fallback -and $captured.outputName -eq '\\.\DISPLAY4' -and
        $mode.sourceIdentity -eq 'DISPLAY\NEW\1' -and $mode.width -eq 2560 -and $mode.height -eq 1440 -and
        $mode.refreshRate -eq 144 -and $mode.scalePercent -eq 150) "reopen detects the new primary and DPI, old screen attached: $keepOld"
    $xml=[xml][IO.File]::ReadAllText($taskFile)
    Assert-Return ($null -ne $xml.SelectSingleNode('/vdd_settings/resolutions/resolution[width="2560" and height="1440" and refresh_rate="144"]')) 'new mode written to LL driver configuration'
}
@{passed=$passed;productionReturn=$true;mocked='CCD, DDC, DXGI and PnP';systemChanged=$false} | ConvertTo-Json -Compress
