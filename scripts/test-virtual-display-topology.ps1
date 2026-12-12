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
function New-FixtureMode([uint32]$SourceId=7, [uint32]$AdapterLow=1, [uint32]$Width=1920) {
    $taskBytes = [IO.MemoryStream]::new()
    $taskWriter = [IO.BinaryWriter]::new($taskBytes)
    foreach ($taskValue in @(1,$SourceId,$AdapterLow,0,$Width,1080,4,0,0)) { $taskWriter.Write([uint32]$taskValue) }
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

$taskPassed = 0
$taskSizes = [LLRemote.VirtualDisplayTopology]::NativeSizes() | ConvertFrom-Json
Assert-Topology ($taskSizes.path -eq 72 -and $taskSizes.mode -eq 64 -and $taskSizes.targetName -eq 420 -and $taskSizes.sourceName -eq 84) 'Windows display ABI sizes'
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
@{passed=$taskPassed;liveDisplayCalls=$false} | ConvertTo-Json -Compress
