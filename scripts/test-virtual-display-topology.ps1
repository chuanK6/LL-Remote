param()
$ErrorActionPreference = 'Stop'
Add-Type -Path ([IO.Path]::Combine($PSScriptRoot, '..', 'component-tools', 'VirtualDisplayTopology.cs')) -ReferencedAssemblies 'System.Web.Extensions'

function Assert-Topology([bool]$Condition, [string]$Name) {
    if (-not $Condition) { throw "Topology fixture failed: $Name" }
    $script:taskPassed++
}
function New-FixturePath([uint32]$SourceId=7, [uint32]$ModeIndex=0, [uint32]$TargetId=11, [uint32]$AdapterLow=1) {
    $taskBytes = [IO.MemoryStream]::new()
    $taskWriter = [IO.BinaryWriter]::new($taskBytes)
    foreach ($taskValue in @($AdapterLow,0,$SourceId,$ModeIndex,1,$AdapterLow,0,$TargetId,[uint32]::MaxValue,5,1,1,60,1,1,1,1,1)) { $taskWriter.Write([uint32]$taskValue) }
    $taskWriter.Flush()
    $taskResult = $taskBytes.ToArray()
    $taskWriter.Dispose()
    return ,$taskResult
}
function New-FixtureMode([uint32]$SourceId=7, [uint32]$AdapterLow=1, [uint32]$Width=1920, [int32]$X=0) {
    $taskBytes = [IO.MemoryStream]::new()
    $taskWriter = [IO.BinaryWriter]::new($taskBytes)
    foreach ($taskValue in @(1,$SourceId,$AdapterLow,0,$Width,1080,4)) { $taskWriter.Write([uint32]$taskValue) }
    $taskWriter.Write([int32]$X)
    $taskWriter.Write([int32]0)
    $taskWriter.Write([byte[]]::new(28))
    $taskWriter.Flush()
    $taskResult = $taskBytes.ToArray()
    $taskWriter.Dispose()
    return ,$taskResult
}
function New-FixtureLayout([byte[]]$Paths, [byte[]]$Modes, [string[]]$Identities, [string[]]$Semantic) {
    return [ordered]@{
        schema=1;pathCount=$Identities.Count;modeCount=$Modes.Length / 64
        pathBytes=[Convert]::ToBase64String($Paths);modeBytes=[Convert]::ToBase64String($Modes)
        targetIdentities=$Identities;semantic=$Semantic
    }
}
function Test-Fixture([object]$Fixture) {
    return [LLRemote.VirtualDisplayTopology]::ValidateSnapshot(($Fixture | ConvertTo-Json -Compress -Depth 5))
}
function Test-AppliedRestore([object]$Original, [object]$Applied, [string]$Monitor) {
    return [LLRemote.VirtualDisplayTopology]::ValidateAppliedForRestore(
        ($Original | ConvertTo-Json -Compress -Depth 5),
        ($Applied | ConvertTo-Json -Compress -Depth 5), $Monitor)
}

$taskPassed = 0
$taskSizes = [LLRemote.VirtualDisplayTopology]::NativeSizes() | ConvertFrom-Json
Assert-Topology ($taskSizes.path -eq 72 -and $taskSizes.mode -eq 64 -and $taskSizes.targetName -eq 420 -and $taskSizes.sourceName -eq 84) 'Windows display ABI sizes'
Assert-Topology ([LLRemote.VirtualDisplayTopology]::ValidateQueryCounts(1,169,338)) 'measured hybrid GPU candidate counts fit transient query bounds'
Assert-Topology ([LLRemote.VirtualDisplayTopology]::ValidateQueryCounts(2,2,4)) 'measured active physical and virtual mirror counts fit snapshot bounds'
Assert-Topology ([LLRemote.VirtualDisplayTopology]::ValidateQueryCounts(2,64,256)) 'active query permits its exact bounded snapshot limits'
Assert-Topology (-not [LLRemote.VirtualDisplayTopology]::ValidateQueryCounts(2,65,256)) 'active query still rejects oversized path snapshots'
Assert-Topology (-not [LLRemote.VirtualDisplayTopology]::ValidateQueryCounts(2,64,257)) 'active query still rejects oversized mode snapshots'
Assert-Topology ([LLRemote.VirtualDisplayTopology]::ValidateQueryCounts(1,4096,8192)) 'all-path candidate query permits exact bounded transient limits'
Assert-Topology (-not [LLRemote.VirtualDisplayTopology]::ValidateQueryCounts(1,4097,8192)) 'all-path candidate query rejects excess paths before allocation'
Assert-Topology (-not [LLRemote.VirtualDisplayTopology]::ValidateQueryCounts(1,4096,8193)) 'all-path candidate query rejects excess modes before allocation'
Assert-Topology (-not [LLRemote.VirtualDisplayTopology]::ValidateQueryCounts(3,2,4)) 'unknown query flags are rejected'
$taskIdentity = 'DISPLAY\FIXTURE\1'
$taskSemantic = "$taskIdentity|1920|1080|0|0|4|1|1|60|1|1|$taskIdentity"
$taskFixture = New-FixtureLayout (New-FixturePath) (New-FixtureMode) @($taskIdentity) @($taskSemantic)
Assert-Topology (Test-Fixture $taskFixture) 'valid bounded snapshot'
$taskFixture.schema = 2
Assert-Topology (-not (Test-Fixture $taskFixture)) 'unknown schema rejected'
$taskFixture.schema = 1
$taskFixture.pathCount = 65
Assert-Topology (-not (Test-Fixture $taskFixture)) 'oversized array rejected before marshal'
$taskFixture.pathCount = 1
$taskFixture.pathBytes = 'invalid base64'
Assert-Topology (-not (Test-Fixture $taskFixture)) 'malformed base64 rejected'
$taskFixture.pathBytes = [Convert]::ToBase64String((New-FixturePath))
$taskFixture.modeBytes = [Convert]::ToBase64String((New-FixtureMode -Width 0))
Assert-Topology (-not (Test-Fixture $taskFixture)) 'invalid source geometry rejected'
$taskFixture.modeBytes = [Convert]::ToBase64String((New-FixtureMode))
$taskFixture.semantic = @('changed fingerprint')
Assert-Topology (-not (Test-Fixture $taskFixture)) 'forged semantic fingerprint rejected'
$taskFixture.semantic = @($taskSemantic)
$taskFixture.targetIdentities = @('ROOT\FOREIGNVDD\0000')
Assert-Topology (-not (Test-Fixture $taskFixture)) 'adapter identity cannot impersonate monitor'
$taskFixture.targetIdentities = @('\\?\DISPLAY#FIXTURE#1#{01234567-0123-0123-0123-012345678901}')
Assert-Topology (Test-Fixture $taskFixture) 'exact monitor device-interface canonicalization'
$taskFixture.targetIdentities = @($taskIdentity)
$taskFixture.pathBytes = [Convert]::ToBase64String((New-FixturePath -SourceId 999 -AdapterLow 123))
$taskFixture.modeBytes = [Convert]::ToBase64String((New-FixtureMode -SourceId 999 -AdapterLow 123))
Assert-Topology (Test-Fixture $taskFixture) 'equivalent topology survives transient source and adapter IDs'

$taskSecond = 'DISPLAY\FIXTURE\2'
$taskGroup = "$taskIdentity>$taskSecond"
$taskCloneSemantic = @("$taskIdentity|1920|1080|0|0|4|1|1|60|1|1|$taskGroup", "$taskSecond|1920|1080|0|0|4|1|1|60|1|1|$taskGroup")
$taskClonedPaths = [byte[]]((New-FixturePath) + (New-FixturePath -TargetId 12))
$taskCloned = New-FixtureLayout $taskClonedPaths (New-FixtureMode) @($taskIdentity,$taskSecond) $taskCloneSemantic
Assert-Topology (Test-Fixture $taskCloned) 'mirrored displays share a semantic group'
$taskCloned.pathBytes = [Convert]::ToBase64String([byte[]]((New-FixturePath) + (New-FixturePath -SourceId 8 -ModeIndex 1 -TargetId 12)))
$taskCloned.modeBytes = [Convert]::ToBase64String([byte[]]((New-FixtureMode) + (New-FixtureMode -SourceId 8)))
$taskCloned.modeCount = 2
Assert-Topology (-not (Test-Fixture $taskCloned)) 'user mirror-to-extend edit changes fingerprint'

$taskOriginal = New-FixtureLayout (New-FixturePath) (New-FixtureMode) @($taskIdentity) @($taskSemantic)
$taskVirtual = 'DISPLAY\LL_VDD\1'
$taskVirtualSemantic = "$taskVirtual|1920|1080|1920|0|4|1|1|60|1|1|$taskVirtual"
$taskVirtualPath = New-FixturePath -SourceId 8 -ModeIndex 1 -TargetId 12 -AdapterLow 2
$taskVirtualMode = New-FixtureMode -SourceId 8 -AdapterLow 2 -X 1920
$taskExtended = New-FixtureLayout ([byte[]]((New-FixturePath) + $taskVirtualPath)) `
    ([byte[]]((New-FixtureMode) + $taskVirtualMode)) @($taskIdentity,$taskVirtual) @($taskSemantic,$taskVirtualSemantic)
Assert-Topology (Test-AppliedRestore $taskOriginal $taskExtended $taskVirtual) 'installer may add one owned virtual target to unchanged physical layout'

$taskOnlyVirtualSemantic = "$taskVirtual|1920|1080|0|0|4|1|1|60|1|1|$taskVirtual"
$taskOnlyVirtual = New-FixtureLayout (New-FixturePath -SourceId 8 -TargetId 12 -AdapterLow 2) `
    (New-FixtureMode -SourceId 8 -AdapterLow 2) @($taskVirtual) @($taskOnlyVirtualSemantic)
Assert-Topology (Test-AppliedRestore $taskOriginal $taskOnlyVirtual $taskVirtual) 'normal virtual-only stream snapshot remains permitted'
Assert-Topology (-not (Test-AppliedRestore $taskOriginal $taskOnlyVirtual 'DISPLAY\FOREIGN\1')) 'another monitor cannot impersonate the owned virtual target'
Assert-Topology (-not (Test-AppliedRestore $taskOriginal $taskOriginal $taskVirtual)) 'an applied snapshot must contain the owned target'
Assert-Topology (-not (Test-AppliedRestore $taskOnlyVirtual $taskOnlyVirtual $taskVirtual)) 'original snapshot cannot already contain the owned virtual screen'

$taskEditedSemantic = "$taskIdentity|2560|1080|0|0|4|1|1|60|1|1|$taskIdentity"
$taskEdited = New-FixtureLayout ([byte[]]((New-FixturePath) + $taskVirtualPath)) `
    ([byte[]]((New-FixtureMode -Width 2560) + $taskVirtualMode)) @($taskIdentity,$taskVirtual) @($taskEditedSemantic,$taskVirtualSemantic)
Assert-Topology (-not (Test-AppliedRestore $taskOriginal $taskEdited $taskVirtual)) 'installer restore rejects changes to original geometry'
$taskCloneGroup = "$taskIdentity>$taskVirtual"
$taskVirtualClone = New-FixtureLayout ([byte[]]((New-FixturePath) + (New-FixturePath -TargetId 12))) `
    (New-FixtureMode) @($taskIdentity,$taskVirtual) @(
        "$taskIdentity|1920|1080|0|0|4|1|1|60|1|1|$taskCloneGroup",
        "$taskVirtual|1920|1080|0|0|4|1|1|60|1|1|$taskCloneGroup")
Assert-Topology (Test-AppliedRestore $taskOriginal $taskVirtualClone $taskVirtual) 'installer may mirror the newly owned virtual target onto an unchanged physical source'
$taskForeignSemantic = "$taskSecond|1920|1080|0|0|4|1|1|60|1|1|$taskSecond"
$taskReplaced = New-FixtureLayout ([byte[]]((New-FixturePath) + $taskVirtualPath)) `
    ([byte[]]((New-FixtureMode) + $taskVirtualMode)) @($taskSecond,$taskVirtual) @($taskForeignSemantic,$taskVirtualSemantic)
Assert-Topology (-not (Test-AppliedRestore $taskOriginal $taskReplaced $taskVirtual)) 'installer restore rejects a replaced original target'
$taskOriginalJson = $taskOriginal | ConvertTo-Json -Compress
$taskVirtualJson = $taskOnlyVirtual | ConvertTo-Json -Compress
Assert-Topology ([LLRemote.VirtualDisplayTopology]::IsKnownPhysicalReturn($taskOriginalJson,$taskVirtualJson,($taskExtended | ConvertTo-Json -Compress),$taskVirtual)) 'returning original extended beside the owned output permits restoration'
Assert-Topology ([LLRemote.VirtualDisplayTopology]::IsKnownPhysicalReturn($taskOriginalJson,$taskVirtualJson,($taskVirtualClone | ConvertTo-Json -Compress),$taskVirtual)) 'returning original mirrored beside the owned output permits restoration'
Assert-Topology (-not [LLRemote.VirtualDisplayTopology]::IsKnownPhysicalReturn($taskOriginalJson,$taskVirtualJson,($taskReplaced | ConvertTo-Json -Compress),$taskVirtual)) 'foreign physical output cannot replace a saved original'
Assert-Topology (-not [LLRemote.VirtualDisplayTopology]::IsKnownPhysicalReturn($taskOriginalJson,$taskVirtualJson,$taskVirtualJson,$taskVirtual)) 'only-owned screen cannot trigger physical return'
$taskDuplicateOwn = New-FixtureLayout ([byte[]]((New-FixturePath) + $taskVirtualPath)) `
    ([byte[]]((New-FixtureMode) + $taskVirtualMode)) @($taskVirtual,$taskVirtual) @($taskOnlyVirtualSemantic,$taskVirtualSemantic)
Assert-Topology (-not (Test-AppliedRestore $taskOriginal $taskDuplicateOwn $taskVirtual)) 'installer restore rejects duplicate owned identities'
$taskTransient = New-FixtureLayout ([byte[]]((New-FixturePath -SourceId 999 -AdapterLow 123) + $taskVirtualPath)) `
    ([byte[]]((New-FixtureMode -SourceId 999 -AdapterLow 123) + $taskVirtualMode)) @($taskIdentity,$taskVirtual) @($taskSemantic,$taskVirtualSemantic)
Assert-Topology (Test-AppliedRestore $taskOriginal $taskTransient $taskVirtual) 'installer restore compares semantics across transient adapter and source IDs'
$taskOriginalCloned = New-FixtureLayout $taskClonedPaths (New-FixtureMode) @($taskIdentity,$taskSecond) $taskCloneSemantic
$taskCloneExtended = New-FixtureLayout ([byte[]]($taskClonedPaths + $taskVirtualPath)) `
    ([byte[]]((New-FixtureMode) + $taskVirtualMode)) @($taskIdentity,$taskSecond,$taskVirtual) @($taskCloneSemantic[0],$taskCloneSemantic[1],$taskVirtualSemantic)
Assert-Topology (Test-AppliedRestore $taskOriginalCloned $taskCloneExtended $taskVirtual) 'installer restore preserves a mirrored original desktop while adding virtual output'

$taskAllCloneGroup = "$taskIdentity>$taskSecond>$taskVirtual"
$taskAllCloned = New-FixtureLayout ([byte[]]($taskClonedPaths + (New-FixturePath -TargetId 13))) `
    (New-FixtureMode) @($taskIdentity,$taskSecond,$taskVirtual) @(
        "$taskIdentity|1920|1080|0|0|4|1|1|60|1|1|$taskAllCloneGroup",
        "$taskSecond|1920|1080|0|0|4|1|1|60|1|1|$taskAllCloneGroup",
        "$taskVirtual|1920|1080|0|0|4|1|1|60|1|1|$taskAllCloneGroup")
Assert-Topology (Test-AppliedRestore $taskOriginalCloned $taskAllCloned $taskVirtual) 'installer may add the owned target to an existing original mirror group'
$taskChangedPhysicalGroups = New-FixtureLayout ([byte[]]((New-FixturePath) + (New-FixturePath -SourceId 9 -ModeIndex 1 -TargetId 12) + (New-FixturePath -TargetId 13))) `
    ([byte[]]((New-FixtureMode) + (New-FixtureMode -SourceId 9))) @($taskIdentity,$taskSecond,$taskVirtual) @(
        "$taskIdentity|1920|1080|0|0|4|1|1|60|1|1|$taskCloneGroup",
        "$taskSecond|1920|1080|0|0|4|1|1|60|1|1|$taskSecond",
        "$taskVirtual|1920|1080|0|0|4|1|1|60|1|1|$taskCloneGroup")
Assert-Topology (-not (Test-AppliedRestore $taskOriginalCloned $taskChangedPhysicalGroups $taskVirtual)) 'installer still rejects changes to clone relationships among original physical targets'

function Test-DeferredRestore([object]$Original,[object]$Current,[string]$Monitor,[string]$Code) {
    return [LLRemote.VirtualDisplayTopology]::CanDeferRestore(
        ($Original | ConvertTo-Json -Compress -Depth 5),($Current | ConvertTo-Json -Compress -Depth 5),$Monitor,$Code)
}
function Test-RestoreCandidates([object]$Original,[object]$Available,[object]$Current,[string]$Monitor) {
    return [LLRemote.VirtualDisplayTopology]::CanRestoreFromCandidates(
        ($Original | ConvertTo-Json -Compress -Depth 5),($Available | ConvertTo-Json -Compress -Depth 5),
        ($Current | ConvertTo-Json -Compress -Depth 5),$Monitor)
}
$taskEmpty = New-FixtureLayout ([byte[]]@()) ([byte[]]@()) ([string[]]@()) ([string[]]@())
Assert-Topology (-not (Test-Fixture $taskEmpty)) 'ordinary persisted snapshots remain nonempty'
Assert-Topology ([LLRemote.VirtualDisplayTopology]::ValidateOriginalSnapshot(($taskEmpty | ConvertTo-Json -Compress))) 'production original validator accepts explicit zero display history'
Assert-Topology ([LLRemote.VirtualDisplayTopology]::ValidateOriginalSnapshot(($taskOriginal | ConvertTo-Json -Compress))) 'production original validator retains ordinary physical snapshot validation'
Assert-Topology (Test-DeferredRestore $taskOriginal $taskOnlyVirtual $taskVirtual 'original-monitor-unavailable') 'missing original with valid owned live screen can be deferred'
Assert-Topology (Test-DeferredRestore $taskOriginal $taskOnlyVirtual $taskVirtual 'original-path-unavailable') 'missing original path can be deferred'
Assert-Topology (-not (Test-DeferredRestore $taskOriginal $taskOnlyVirtual $taskVirtual 'display-query-failed')) 'display-query errors cannot become deferred success'
Assert-Topology (-not (Test-DeferredRestore $taskOriginal $taskOnlyVirtual $taskVirtual 'display-validation-failed')) 'native validation failure cannot become deferred success'
Assert-Topology (-not (Test-DeferredRestore $taskOriginal $taskOnlyVirtual '' 'original-monitor-unavailable')) 'missing owned monitor identity never proves a live owned output'
Assert-Topology (-not (Test-DeferredRestore $taskOriginal $taskOnlyVirtual 'DISPLAY\FOREIGN\1' 'original-monitor-unavailable')) 'foreign monitor cannot impersonate the owned live output'
Assert-Topology (-not (Test-DeferredRestore $taskOriginal $taskOriginal $taskVirtual 'original-monitor-unavailable')) 'current screen without owned target cannot be deferred'
Assert-Topology (-not (Test-DeferredRestore $taskOnlyVirtual $taskOnlyVirtual $taskVirtual 'original-monitor-unavailable')) 'original already containing owned monitor is not a missing physical original'
$taskBadCurrent = New-FixtureLayout (New-FixturePath -SourceId 8 -TargetId 12 -AdapterLow 2) (New-FixtureMode -SourceId 8 -AdapterLow 2 -Width 0) @($taskVirtual) @($taskOnlyVirtualSemantic)
Assert-Topology (-not (Test-DeferredRestore $taskOriginal $taskBadCurrent $taskVirtual 'original-monitor-unavailable')) 'invalid owned geometry cannot support deferral'
Assert-Topology (Test-DeferredRestore $taskEmpty $taskOnlyVirtual $taskVirtual 'original-monitor-unavailable') 'genuinely empty original with owned live screen can be deferred'
$taskEmptyOriginalResult = [LLRemote.VirtualDisplayTopology]::ClassifyEmptyRestore(($taskEmpty | ConvertTo-Json -Compress),($taskOnlyVirtual | ConvertTo-Json -Compress),$taskVirtual) | ConvertFrom-Json
Assert-Topology ($taskEmptyOriginalResult.deferred -and -not $taskEmptyOriginalResult.restored -and $taskEmptyOriginalResult.originalUnavailable) 'empty original retains the working virtual screen without apply'
$taskEmptyCurrentResult = [LLRemote.VirtualDisplayTopology]::ClassifyEmptyRestore(($taskEmpty | ConvertTo-Json -Compress),($taskEmpty | ConvertTo-Json -Compress),'') | ConvertFrom-Json
Assert-Topology ($taskEmptyCurrentResult.restored -and -not $taskEmptyCurrentResult.deferred) 'empty original and current need no topology change'
$taskNewPhysicalResult = [LLRemote.VirtualDisplayTopology]::ClassifyEmptyRestore(($taskEmpty | ConvertTo-Json -Compress),($taskExtended | ConvertTo-Json -Compress),$taskVirtual) | ConvertFrom-Json
Assert-Topology ($taskNewPhysicalResult.restored -and $taskNewPhysicalResult.preserveCurrent -and -not $taskNewPhysicalResult.deferred) 'a newly available non-owned output is preserved for empty original'
$taskBadEmpty = New-FixtureLayout ([byte[]]@()) (New-FixtureMode) ([string[]]@()) ([string[]]@())
Assert-Topology (-not (Test-DeferredRestore $taskBadEmpty $taskOnlyVirtual $taskVirtual 'original-monitor-unavailable')) 'zero original paths with unused nonempty modes are malformed'
Assert-Topology (-not [LLRemote.VirtualDisplayTopology]::ValidateOriginalSnapshot(($taskBadEmpty | ConvertTo-Json -Compress))) 'production original validator rejects malformed zero display snapshot'
$taskFiltered = [LLRemote.VirtualDisplayTopology]::CaptureWithoutFixture(($taskExtended | ConvertTo-Json -Compress),$taskVirtual) | ConvertFrom-Json
Assert-Topology ($taskFiltered.pathCount -eq 1 -and $taskFiltered.modeCount -eq 1 -and $taskFiltered.targetIdentities[0] -eq $taskIdentity -and (Test-Fixture $taskFiltered)) 'capture without owned target repacks retained source modes'
$taskFilteredOnly = [LLRemote.VirtualDisplayTopology]::CaptureWithoutFixture(($taskOnlyVirtual | ConvertTo-Json -Compress),$taskVirtual) | ConvertFrom-Json
Assert-Topology ($taskFilteredOnly.pathCount -eq 0 -and $taskFilteredOnly.modeCount -eq 0 -and $taskFilteredOnly.pathBytes -eq '' -and $taskFilteredOnly.modeBytes -eq '' -and $taskFilteredOnly.targetIdentities.Count -eq 0) 'capture only owned target produces explicit bounded zero original'
$taskFilteredClones = [LLRemote.VirtualDisplayTopology]::CaptureWithoutFixture(($taskAllCloned | ConvertTo-Json -Compress),$taskVirtual) | ConvertFrom-Json
Assert-Topology ($taskFilteredClones.pathCount -eq 2 -and $taskFilteredClones.modeCount -eq 1 -and (Test-Fixture $taskFilteredClones)) 'capture without owned clone preserves original physical clone source'
$taskUnavailableBytes = New-FixturePath
[BitConverter]::GetBytes([uint32]0).CopyTo($taskUnavailableBytes,60)
$taskUnavailable = New-FixtureLayout $taskUnavailableBytes (New-FixtureMode) @($taskIdentity) @($taskSemantic)
Assert-Topology (Test-RestoreCandidates $taskOriginal $taskUnavailable $taskOriginal $taskVirtual) 'exact active original path supplements stale all-path availability'
$taskMissingMetadata = New-FixtureLayout (New-FixturePath) (New-FixtureMode) @($null) @()
Assert-Topology (Test-RestoreCandidates $taskOriginal $taskMissingMetadata $taskOriginal $taskVirtual) 'exact active original identity supplements failed all-path name lookup'
Assert-Topology (Test-RestoreCandidates $taskOriginal $taskEmpty $taskTransient $taskVirtual) 'active fallback rebinds exact identities after transient adapter and source IDs'
Assert-Topology (-not (Test-RestoreCandidates $taskOriginal $taskUnavailable $taskOnlyVirtual $taskVirtual)) 'unavailable original with no exact active original cannot be guessed'
Assert-Topology (-not (Test-RestoreCandidates $taskOriginal $taskEmpty $taskReplaced $taskVirtual)) 'active fallback never replaces an original with a foreign display'
Assert-Topology (Test-RestoreCandidates $taskOriginalCloned $taskEmpty $taskCloneExtended $taskVirtual) 'active fallback preserves the original physical clone group'

$taskHistoricalMismatch = [LLRemote.VirtualDisplayTopology]::CanDeferRestore(
    ($taskOriginal | ConvertTo-Json -Compress),($taskReplaced | ConvertTo-Json -Compress),
    ($taskOnlyVirtual | ConvertTo-Json -Compress),$taskVirtual,'original-monitor-unavailable')
Assert-Topology $taskHistoricalMismatch 'missing original may defer before historical applied identity guard without changing current layout'
$taskHistoricalCurrentChange = [LLRemote.VirtualDisplayTopology]::CanDeferRestore(
    ($taskOriginal | ConvertTo-Json -Compress),($taskVirtualClone | ConvertTo-Json -Compress),
    ($taskOnlyVirtual | ConvertTo-Json -Compress),$taskVirtual,'original-monitor-unavailable')
Assert-Topology $taskHistoricalCurrentChange 'original disappearing after applied capture may defer before historical unchanged-layout guard'
$taskMalformedApplied = [LLRemote.VirtualDisplayTopology]::CanDeferRestore(
    ($taskOriginal | ConvertTo-Json -Compress),($taskBadCurrent | ConvertTo-Json -Compress),
    ($taskOnlyVirtual | ConvertTo-Json -Compress),$taskVirtual,'original-monitor-unavailable')
Assert-Topology (-not $taskMalformedApplied) 'malformed historical applied snapshot cannot be deferred'
$taskEmptyApplied = [LLRemote.VirtualDisplayTopology]::CanDeferRestore(
    ($taskOriginal | ConvertTo-Json -Compress),($taskEmpty | ConvertTo-Json -Compress),
    ($taskOnlyVirtual | ConvertTo-Json -Compress),$taskVirtual,'original-monitor-unavailable')
Assert-Topology (-not $taskEmptyApplied) 'only original snapshot gains zero-display parsing exception'

$taskOwnMetadataLost = New-FixtureLayout (New-FixturePath -SourceId 8 -TargetId 12 -AdapterLow 2) (New-FixtureMode -SourceId 8 -AdapterLow 2) @($null) @()
Assert-Topology (Test-RestoreCandidates $taskOnlyVirtual $taskOwnMetadataLost $taskOnlyVirtual '') 'shared candidate merge retains the exact active owned output when all-path metadata is lost'
$taskOwnUnavailableBytes = New-FixturePath -SourceId 8 -TargetId 12 -AdapterLow 2
[BitConverter]::GetBytes([uint32]0).CopyTo($taskOwnUnavailableBytes,60)
$taskOwnUnavailable = New-FixtureLayout $taskOwnUnavailableBytes (New-FixtureMode -SourceId 8 -AdapterLow 2) @($taskVirtual) @($taskOnlyVirtualSemantic)
Assert-Topology (Test-RestoreCandidates $taskOnlyVirtual $taskOwnUnavailable $taskOnlyVirtual '') 'shared candidate merge retains the exact active owned output when all-path availability is stale'

@{passed=$taskPassed;liveDisplayCalls=$false} | ConvertTo-Json -Compress
