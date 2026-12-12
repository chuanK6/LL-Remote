param()
$ErrorActionPreference='Stop'
. ([IO.Path]::Combine($PSScriptRoot,'test-virtual-display-topology.ps1'))
$taskPassed=0
function AutoFixture([uint32]$Width,[uint32]$Height,[uint32]$Numerator,[uint32]$Denominator) {
    $path=New-FixturePath
    [BitConverter]::GetBytes($Numerator).CopyTo($path,48)
    [BitConverter]::GetBytes($Denominator).CopyTo($path,52)
    $mode=New-FixtureMode -Width $Width
    [BitConverter]::GetBytes($Height).CopyTo($mode,20)
    $gcd=[System.Numerics.BigInteger]::GreatestCommonDivisor($Numerator,$Denominator)
    $semantic="DISPLAY\FIXTURE\1|$Width|$Height|0|0|4|1|1|$($Numerator/$gcd)|$($Denominator/$gcd)|1|DISPLAY\FIXTURE\1"
    return (New-FixtureLayout $path $mode @('DISPLAY\FIXTURE\1') @($semantic) | ConvertTo-Json -Depth 6 -Compress)
}
function AutoMode([uint32]$Width,[uint32]$Height,[uint32]$Numerator,[uint32]$Denominator=1) {
    return [LLRemote.VirtualDisplayTopology]::ModeFromSnapshot((AutoFixture $Width $Height $Numerator $Denominator),'') | ConvertFrom-Json
}
$mode=AutoMode 2560 1440 144
Assert-Topology ($mode.width -eq 2560 -and $mode.height -eq 1440 -and $mode.refreshRate -eq 144 -and $mode.reason -eq 'inherited') '1440p144 inherited'
$mode=AutoMode 1920 1080 60000 1001
Assert-Topology ([Math]::Abs($mode.refreshRate-59.9401) -lt 0.00001) 'fractional refresh survives snapshot and mode selection'
$mode=AutoMode 1080 1920 60
Assert-Topology ($mode.width -eq 1080 -and $mode.height -eq 1920) 'portrait desktop geometry inherited'
$mode=AutoMode 3440 1440 100
Assert-Topology ($mode.width -eq 3440 -and $mode.refreshRate -eq 100) 'ultrawide mode inherited'
$mode=AutoMode 3840 2160 144
Assert-Topology ($mode.refreshRate -eq 120 -and $mode.reason -eq 'refresh-limited') '4K144 uses explicit workload fallback'
$mode=AutoMode 1920 1080 360
Assert-Topology ($mode.refreshRate -eq 240 -and $mode.reason -eq 'refresh-limited') '360Hz capped to bounded compatibility rate'
$mode=AutoMode 7680 4320 60
Assert-Topology ($mode.width -eq 1920 -and $mode.height -eq 1080 -and $mode.reason -eq 'mode-out-of-range') '8K falls back before driver configuration'
$mode=AutoMode 1920 1080 0
Assert-Topology ($mode.reason -eq 'mode-out-of-range') 'invalid zero refresh falls back'
$empty=New-FixtureLayout ([byte[]]@()) ([byte[]]@()) ([string[]]@()) ([string[]]@()) | ConvertTo-Json -Compress
$mode=[LLRemote.VirtualDisplayTopology]::ModeFromSnapshot($empty,'') | ConvertFrom-Json
Assert-Topology ($mode.reason -eq 'no-physical-mode' -and $mode.refreshRate -eq 60) 'first headless start uses default mode'
$taskWorkspace=[IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot,'..'))
$taskRoot=[IO.Path]::Combine($taskWorkspace,'.work','virtual-display-auto-mode-fixture')
[IO.Directory]::CreateDirectory($taskRoot) | Out-Null
$tokens=$null;$errors=$null
$ast=[Management.Automation.Language.Parser]::ParseFile([IO.Path]::Combine($taskWorkspace,'component-tools','ConfigureVirtualDisplay.ps1'),[ref]$tokens,[ref]$errors)
if($errors.Count){throw $errors[0]}
$names=@('NoReparse','NormalPath','Phase','Fail','WriteState','ReadOwnedModeConfig','ConfigureAutomaticMode')
foreach($function in $ast.FindAll({param($node) $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -in $names},$true)) {Invoke-Expression $function.Extent.Text}
function RequireInstalled {return [pscustomobject]@{enabled=$script:testEnabled}}
function RegistryValue {return @{present=$true;kind='String';value=$taskRoot}}
$script:configXml="<?xml version='1.0' encoding='utf-8'?><vdd_settings><resolutions><resolution><width>1920</width><height>1080</height><refresh_rate>60</refresh_rate></resolution></resolutions></vdd_settings>"
$script:stateFile=[IO.Path]::Combine($taskRoot,'state.json')
$file=[IO.Path]::Combine($taskRoot,'vdd_settings.xml')
[IO.File]::WriteAllText($file,$script:configXml,(New-Object Text.UTF8Encoding($false)))
$script:state=[pscustomobject]@{registryApplied=$true;configRoot=$taskRoot;configHash=(Get-FileHash -LiteralPath $file).Hash;preferredPhysicalIdentity=''}
$script:testEnabled=$false
$mode=ConfigureAutomaticMode (AutoFixture 2560 1440 60000 1001)
$xml=[xml][IO.File]::ReadAllText($file)
Assert-Topology ($xml.vdd_settings.resolutions.resolution[0].refresh_rate -eq '59.9401') 'owned XML declares automatic fractional mode first'
Assert-Topology ($script:state.configHash -eq (Get-FileHash -LiteralPath $file).Hash) 'owned config hash matches committed file'
$hash=$script:state.configHash
$script:testEnabled=$true
$mode=ConfigureAutomaticMode (AutoFixture 3840 2160 60 1)
Assert-Topology ($mode.width -eq 2560 -and $mode.reason -eq 'reload-deferred' -and (Get-FileHash -LiteralPath $file).Hash -eq $hash) 'working virtual output retains loaded mode without device restart'
$script:testEnabled=$false
$previous=$script:state.configHash
$script:state | Add-Member -MemberType NoteProperty -Name previousConfigHash -Value $previous -Force
$script:state.configHash='interrupted-new-hash'
$mode=ConfigureAutomaticMode (AutoFixture 1920 1080 120 1)
Assert-Topology ($script:state.configHash -eq (Get-FileHash -LiteralPath $file).Hash -and $null -eq $script:state.previousConfigHash) 'interrupted replace resumes from exact recorded old hash'
[IO.File]::AppendAllText($file,'<!-- user edit -->')
$before=[IO.File]::ReadAllText($file)
$rejected=$false
try {ConfigureAutomaticMode (AutoFixture 1920 1080 60 1) | Out-Null} catch {$rejected=$_.Exception.Message -eq 'foreign-driver-config'}
Assert-Topology ($rejected -and [IO.File]::ReadAllText($file) -eq $before) 'later user config edits are rejected and preserved'
[Console]::WriteLine((@{passed=$taskPassed;liveDisplayCalls=$false;fixtureRoot=$taskRoot} | ConvertTo-Json -Compress))
