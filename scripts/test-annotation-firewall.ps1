# NetSecurity is fully mocked: this test never changes the machine firewall.
$ErrorActionPreference = 'Stop'
$taskRoot = Split-Path $PSScriptRoot -Parent
$taskHelpersPath = Join-Path $taskRoot 'component-tools/AnnotationFirewallRules.ps1'
$taskSourcePath = Join-Path $taskRoot 'component-tools/ConfigureAnnotation.ps1'
foreach ($taskFile in @($taskHelpersPath, $taskSourcePath)) {
    $taskTokens = $null; $taskParseErrors = $null
    [Management.Automation.Language.Parser]::ParseFile($taskFile, [ref]$taskTokens, [ref]$taskParseErrors) | Out-Null
    if ($taskParseErrors.Count) { throw ($taskParseErrors | Out-String) }
}
. $taskHelpersPath
$taskSource = [IO.File]::ReadAllText($taskSourcePath)
$taskSource = $taskSource.Replace('$taskScriptRoot = [IO.Path]::GetFullPath($PSScriptRoot)', '$taskScriptRoot = [IO.Path]::GetDirectoryName($taskHelpersPath)')
# Run all actions in-process so mocks and assertions share state. Only the
# command-line exit is replaced; the production implementation is unchanged.
$taskSource = $taskSource.Replace('exit 0', 'return').Replace('exit 1', 'return')
$taskEntry = [scriptblock]::Create($taskSource)
$taskTestDirectory = Join-Path $taskRoot ('.work/test-annotation-firewall-' + [guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($taskTestDirectory) | Out-Null
$taskProgram = Join-Path $taskTestDirectory 'Moonlight.exe'
[IO.File]::WriteAllText($taskProgram, 'mock executable')
$taskStateFile = Join-Path $taskTestDirectory 'annotation-firewall.json'
$script:taskRules = @()
$script:taskNetworkCategory = 'Public'
$script:taskRejectNewRule = $false
$script:taskMutations = @()
$script:taskProcesses = @()
$oldRoot = Join-Path $taskTestDirectory 'LLRemote-Portable-x64-0.1.26-v10'
$oldProgram = Join-Path $oldRoot 'engines\Moonlight\Moonlight.exe'

function Get-CimInstance {
    param($ClassName,$Filter,$Property,$ErrorAction)
    if ($ClassName -ne 'Win32_Process' -or $script:queryDenied) { throw 'mock-query-denied' }
    $script:taskProcesses
}

function Get-NetIPAddress { param($AddressState) [pscustomobject]@{IPAddress='10.9.0.1';InterfaceIndex=10;InterfaceAlias='Mock VPN'} }
function Get-NetAdapter {
    param($InterfaceIndex,[switch]$IncludeHidden,$ErrorAction)
    if ($InterfaceIndex -ne 10 -or !$IncludeHidden) { throw 'unexpected adapter lookup' }
    [pscustomobject]@{Name='Mock VPN';InterfaceGuid='{BA8CF306-AE45-430A-9BBA-4BA4B91E754F}'}
}
function Get-NetConnectionProfile { param($InterfaceIndex,$ErrorAction) [pscustomobject]@{NetworkCategory=$script:taskNetworkCategory} }
function Get-NetFirewallProfile {
    param($PolicyStore)
    foreach ($taskProfile in @('Public','Private','Domain')) { [pscustomobject]@{Name=$taskProfile;Enabled='True';AllowInboundRules='True';AllowLocalFirewallRules='True'} }
}
function Get-NetFirewallRule {
    param($PolicyStore,$Name,$Direction,$Action,$Enabled,$ErrorAction)
    if (!$Name -and !($PolicyStore -eq 'ActiveStore' -and $Direction -eq 'Inbound' -and $Action -eq 'Block' -and $Enabled -eq 'True')) {
        throw 'unexpected full rules enumeration'
    }
    $script:taskRules | Where-Object {
        (!$Name -or $_.Name -eq $Name) -and (!$Action -or $_.Action -eq $Action) -and
        (!$Enabled -or $_.Enabled -eq $Enabled) -and (!$Direction -or $_.Direction -eq $Direction)
    }
}
function Get-NetFirewallApplicationFilter { param([Parameter(ValueFromPipeline=$true)]$InputObject) process { $InputObject.Application } }
function Get-NetFirewallPortFilter { param([Parameter(ValueFromPipeline=$true)]$InputObject) process { $InputObject.Ports } }
function Get-NetFirewallAddressFilter { param([Parameter(ValueFromPipeline=$true)]$InputObject) process { $InputObject.Addresses } }
function Get-NetFirewallInterfaceFilter { param([Parameter(ValueFromPipeline=$true)]$InputObject) process { $InputObject.Interfaces } }
function Get-NetFirewallServiceFilter { param([Parameter(ValueFromPipeline=$true)]$InputObject) process { $InputObject.Services } }
function Get-NetFirewallInterfaceTypeFilter { param([Parameter(ValueFromPipeline=$true)]$InputObject) process { [pscustomobject]@{InterfaceType='Any'} } }
function Get-NetFirewallSecurityFilter { param([Parameter(ValueFromPipeline=$true)]$InputObject) process {
    [pscustomobject]@{Authentication='NotRequired';Encryption='NotRequired';OverrideBlockRules=$false;LocalUser='Any';RemoteUser='Any';RemoteMachine='Any'}
} }
function Set-NetFirewallRule {
    param($InputObject,$LocalPort)
    $InputObject.Ports.LocalPort = @($LocalPort)
    $script:taskMutations += 'ports:' + $InputObject.Name
}
function Remove-NetFirewallRule {
    param($InputObject)
    $script:taskRules = @($script:taskRules | Where-Object Name -ne $InputObject.Name)
    $script:taskMutations += 'remove:' + $InputObject.Name
}
function New-NetFirewallRule {
    param($PolicyStore,$Name,$DisplayName,$Group,$Program,$Direction,$Action,$Protocol,$LocalPort,$LocalAddress,$InterfaceAlias,$RemoteAddress,$Profile,$Enabled,$EdgeTraversalPolicy)
    if ($script:taskRejectNewRule) { throw 'mock-create-failure' }
    $taskRule = New-MockBlock $Name
    $taskRule.DisplayName=$DisplayName; $taskRule.Group=$Group; $taskRule.Action=$Action
    $taskRule.Application.Program=$Program; $taskRule.Profile=$Profile
    $taskRule.Ports.LocalPort=@([string]$LocalPort); $taskRule.Ports.Protocol=$Protocol
    $taskRule.Addresses.LocalAddress=@($LocalAddress); $taskRule.Interfaces.InterfaceAlias=@($InterfaceAlias)
    $script:taskRules += $taskRule
    $script:taskMutations += 'create:' + $Name
    $taskRule
}
function New-MockBlock([string]$Name='TCP Query User{00000000-0000-0000-0000-000000000001}mock',[string]$Protocol='TCP',[string]$Profile='Public') {
    [pscustomobject]@{
        Name=$Name;DisplayName='Moonlight Game Streaming Client';Group='';PolicyStoreSourceType='Local'
        Direction='Inbound';Action='Block';Enabled='True';Profile=$Profile;EdgeTraversalPolicy='Block';Description=''
        Application=[pscustomobject]@{Program=$taskProgram;Package='Any'}
        Ports=[pscustomobject]@{Protocol=$Protocol;LocalPort=@('Any');RemotePort=@('Any')}
        Addresses=[pscustomobject]@{LocalAddress=@('Any');RemoteAddress=@('Any')}
        Interfaces=[pscustomobject]@{InterfaceAlias=@('Any')}
        Services=[pscustomobject]@{Service='Any'}
    }
}
function Invoke-MockAction([string]$Action, [switch]$Extended) {
    $taskPrefix = if ($Extended) { '\\?\' } else { '' }
    $taskOutput = & $taskEntry -Action $Action -Program ($taskPrefix+$taskProgram) -LocalAddress '10.9.0.1' -Port 48020 -StateFile ($taskPrefix+$taskStateFile)
    return ($taskOutput -join "`n" | ConvertFrom-Json)
}
function Assert-Mock($Condition,[string]$Message) { if (-not $Condition) { throw $Message } }
function Reset-Mock {
    foreach ($taskFile in @($taskStateFile, ($taskStateFile+'.pending'))) { if (Test-Path -LiteralPath $taskFile) { Remove-Item -LiteralPath $taskFile -Force } }
    $script:taskRules=@(); $script:taskNetworkCategory='Public'; $script:taskRejectNewRule=$false; $script:taskMutations=@()
    $script:taskProcesses=@(); $script:queryDenied=$false
}
function New-MockOrphan {
    $rule = New-NetFirewallRule -Name 'LLRemote-Annotation-TCP' -DisplayName 'LLRemote-Annotation-TCP' -Group 'LLRemote Annotation' -Program $oldProgram -Profile Any -Action Allow -Protocol TCP -LocalPort 48020 -LocalAddress '10.9.0.1' -InterfaceAlias 'Mock VPN'
    $script:taskMutations=@()
    return $rule
}
$taskPassed=0
try {
    $currentId=Get-AnnotationRuleId 'LLRemote-Annotation-TCP' $taskProgram
    Assert-Mock ($currentId -ne (Get-AnnotationRuleId 'LLRemote-Annotation-TCP' $oldProgram) -and $currentId -eq (Get-AnnotationRuleId 'LLRemote-Annotation-TCP' $taskProgram.ToUpperInvariant())) 'stable per-installation rule IDs'
    $sdkGuid='00000622-ffff-ffff-ffe9-76e58c74063e'
    foreach ($kind in @('guid','braces','pending','wrong-guid','renamed','v12','v12-other-guid','v12-other-alias','v12-edited-port','v12-other-id')) {
        Reset-Mock
        $script:taskRules=@((New-MockBlock))
        Assert-Mock (Invoke-MockAction 'apply').ok "create before teardown $kind"
        $state=Get-Content -LiteralPath $taskStateFile -Raw -Encoding UTF8 | ConvertFrom-Json
        Assert-Mock ($state.interfaceAlias -eq 'Mock VPN' -and $state.interfaceGuid -ceq 'ba8cf306-ae45-430a-9bba-4ba4b91e754f') 'store normalized GUID before adapter disappears'
        $allow=Get-AnnotationRule $currentId
        $allow.Interfaces.InterfaceAlias=@($state.interfaceGuid)
        if ($kind -like 'v12*') {
            $state.PSObject.Properties.Remove('interfaceGuid')
            $state.interfaceAlias='natpierce'
            $allow.Interfaces.InterfaceAlias=@($sdkGuid)
        }
        switch ($kind) {
            'braces' { $allow.Interfaces.InterfaceAlias=@('{'+$state.interfaceGuid.ToUpperInvariant()+'}') }
            'wrong-guid' { $allow.Interfaces.InterfaceAlias=@($sdkGuid) }
            'renamed' { $allow.Interfaces.InterfaceAlias=@('Other VPN') }
            'v12-other-guid' { $allow.Interfaces.InterfaceAlias=@('11111111-1111-1111-1111-111111111111') }
            'v12-other-alias' { $state.interfaceAlias='Other VPN' }
            'v12-edited-port' { $allow.Ports.LocalPort=@('48021') }
            'v12-other-id' { $state.ruleName='LLRemote-Annotation-TCP'; $allow.Name=$state.ruleName; $allow.DisplayName=$state.ruleName }
        }
        $savedPath=if ($kind -eq 'pending') { $taskStateFile+'.pending' } else { $taskStateFile }
        Write-AnnotationState $savedPath $state
        $result=Invoke-MockAction 'remove'
        if ($kind -in @('guid','braces','pending','v12')) {
            Assert-Mock ($result.ok -and $script:taskRules.Count -eq 1 -and !(Test-Path -LiteralPath $taskStateFile) -and !(Test-Path -LiteralPath ($taskStateFile+'.pending'))) "lost adapter cleanup $kind"
            Assert-Mock ((Test-AnnotationSameSet $script:taskRules[0].Ports.LocalPort @('Any')) -and (Invoke-MockAction 'apply').ok -and (Invoke-MockAction 'remove').ok) "recover and reopen $kind"
        } else {
            Assert-Mock (!$result.ok -and $result.code -eq 'owned-rule-conflict' -and $script:taskRules.Count -eq 2 -and (Test-Path -LiteralPath $savedPath)) "reject altered binding $kind"
            if ($kind -in @('wrong-guid','renamed','v12-edited-port')) {
                Assert-Mock (!$result.interfaceUnresolved) "confirmed mismatch is not transient: $kind"
            }
        }
        $taskPassed++
    }
    # The first remove runs before acceptance has recreated the adapter.
    # Retry exactly the same journal after Windows starts resolving its alias.
    foreach ($kind in @('same','upgrade','custom-path','pending','edited-port','running')) {
        Reset-Mock
        $previous = switch ($kind) {
            'same' { $taskProgram }
            'custom-path' { Join-Path $taskTestDirectory 'Old LL\engines\Moonlight\Moonlight.exe' }
            default { $oldProgram }
        }
        $id = Get-AnnotationRuleId 'LLRemote-Annotation-TCP' $previous
        $allow = New-NetFirewallRule -Name $id -DisplayName $id -Group 'LLRemote Annotation' -Program $previous -Profile Any -Action Allow -Protocol TCP -LocalPort 48020 -LocalAddress '10.9.0.2' -InterfaceAlias '{BA8CF306-AE45-430A-9BBA-4BA4B91E754F}'
        $record = @{schema=1;program=$previous;ruleName=$id;address='10.9.0.2';port=48020;interfaceAlias='Mock VPN';blocks=@()}
        if ($kind -ne 'upgrade') { $record.interfaceGuid=$null }
        $savedPath = if ($kind -eq 'pending') { $taskStateFile+'.pending' } else { $taskStateFile }
        Write-AnnotationState $savedPath $record
        $script:taskMutations=@()
        if ($kind -eq 'edited-port') { $allow.Ports.LocalPort=@('48021') }
        $first=Invoke-MockAction 'remove'
        Assert-Mock (!$first.ok -and $first.code -eq 'owned-rule-conflict' -and $first.phase -eq 'restore' -and $first.conflictProgram -eq $previous) "startup conflict $kind"
        Assert-Mock ($first.interfaceUnresolved -eq ($kind -ne 'edited-port') -and !$script:taskMutations.Count -and (Test-Path -LiteralPath $savedPath)) "unresolved binding must be retained: $kind"
        $allow.Interfaces.InterfaceAlias=@('Mock VPN')
        if ($kind -eq 'running') { $script:taskProcesses=@([pscustomobject]@{ExecutablePath=$previous}) }
        $second=Invoke-MockAction 'remove'
        if ($kind -in @('edited-port','running')) {
            $expected=if ($kind -eq 'running') { 'owner-running' } else { 'owned-rule-conflict' }
            Assert-Mock ($second.code -eq $expected -and !$second.interfaceUnresolved -and !$script:taskMutations.Count -and (Test-Path -LiteralPath $savedPath)) "recheck must preserve genuine conflict $kind"
        } else {
            Assert-Mock ($second.ok -and !$script:taskRules.Count -and !(Test-Path -LiteralPath $savedPath)) "recover after binding $kind"
            Assert-Mock ((Invoke-MockAction 'apply').ok -and (Get-AnnotationRule $currentId).Addresses.LocalAddress -eq '10.9.0.1') "verify new binding $kind"
            Assert-Mock ((Invoke-MockAction 'remove').ok -and !$script:taskRules.Count) "clean stop $kind"
        }
        $taskPassed++
    }
    Reset-Mock
    New-MockOrphan | Out-Null
    $script:taskProcesses=@([pscustomobject]@{ExecutablePath=$taskProgram})
    Assert-Mock ((Invoke-MockAction 'remove').ok -and !$script:taskMutations.Count) 'startup must leave unrelated old directories alone'
    $plan=Invoke-MockAction 'plan'
    Assert-Mock ($plan.ok -and $plan.replaceRule -and !$script:taskMutations.Count -and !(Test-Path -LiteralPath ($taskStateFile+'.pending'))) 'plan must not migrate'
    $migrated=Invoke-MockAction 'apply'
    Assert-Mock ($migrated.ok -and $migrated.replacedRule -and $script:taskRules.Count -eq 1 -and $script:taskRules[0].Application.Program -eq $taskProgram) 'stale versioned package must migrate'
    Assert-Mock ((Invoke-MockAction 'remove').ok -and !$script:taskRules.Count) 'stop migrated host must remove only current lease'
    $taskPassed++

    Reset-Mock
    $oldRule=New-MockOrphan
    $oldRule.Interfaces.InterfaceAlias=@('Old VPN')
    $oldRule.Addresses.LocalAddress=@('10.6.22.1')
    Write-AnnotationState ($taskStateFile+'.pending') @{schema=1;program=$oldProgram;ruleName=$oldRule.Name;address='10.6.22.1';port=48020;blocks=@()}
    Assert-Mock ((Invoke-MockAction 'apply').ok -and $script:taskRules.Count -eq 1 -and (Get-AnnotationRule $currentId).Interfaces.InterfaceAlias -eq 'Mock VPN') 'recover old IP and interface before applying new lease'
    Assert-Mock ((Invoke-MockAction 'remove').ok -and (Invoke-MockAction 'apply').ok -and $script:taskRules.Count -eq 1) 'reopen after migrating old network'
    $taskPassed++

    Reset-Mock
    $oldRule=New-MockOrphan
    $oldRule.Interfaces.InterfaceAlias=@('Old VPN')
    $script:taskRules += New-MockBlock
    $script:taskRejectNewRule=$true
    $failed=Invoke-MockAction 'apply'
    Assert-Mock (!$failed.ok -and $failed.phase -eq 'create-rule' -and (Test-AnnotationSameSet $script:taskRules[1].Ports.LocalPort @('Any')) -and $script:taskRules[0] -eq $oldRule) 'rollback with a foreign rule must leave it untouched'
    $script:taskRejectNewRule=$false
    Assert-Mock ((Invoke-MockAction 'apply').ok -and (Invoke-MockAction 'remove').ok -and $script:taskRules.Count -eq 2) 'retry after failed migration'
    $taskPassed++

    Reset-Mock
    $oldRule=New-MockOrphan
    $script:taskRules += New-MockBlock 'custom-block'
    Assert-Mock ((Invoke-MockAction 'apply').code -eq 'explicit-port-block' -and !$script:taskMutations.Count) 'a new rule ID must never override a current custom block'
    $taskPassed++

    Reset-Mock
    $oldRule=New-MockOrphan
    $oldRule.Application.Program=$taskProgram
    $oldRule.Enabled='False'
    $failed=Invoke-MockAction 'apply'
    Assert-Mock ($failed.code -eq 'owned-rule-conflict' -and $failed.conflictProgram -eq $taskProgram -and !$script:taskMutations.Count) 'same-path disabled rule must not be re-enabled'
    $taskPassed++

    foreach ($kind in @('running','running-main','unknown','denied','foreign','port','ip','interface','profile','display','disabled','group','gpo','remote','description','direction','protocol','edge')) {
        Reset-Mock
        $oldRule=New-MockOrphan
        switch ($kind) {
            'running' { $script:taskProcesses=@([pscustomobject]@{ExecutablePath=$oldProgram}) }
            'running-main' { $script:taskProcesses=@([pscustomobject]@{ExecutablePath="$oldRoot\LLRemote.exe"}) }
            'unknown' { $script:taskProcesses=@([pscustomobject]@{ExecutablePath=$null}) }
            'denied' { $script:queryDenied=$true }
            'foreign' { $oldRule.Application.Program='C:\other\Moonlight.exe' }
            'port' { $oldRule.Ports.LocalPort=@('48021') }
            'ip' { $oldRule.Addresses.LocalAddress=@('10.9.0.2') }
            'interface' { $oldRule.Interfaces.InterfaceAlias=@('Other VPN') }
            'profile' { $oldRule.Profile='Private' }
            'display' { $oldRule.DisplayName='Edited' }
            'disabled' { $oldRule.Enabled='False' }
            'group' { $oldRule.Group='Other owner' }
            'gpo' { $oldRule.PolicyStoreSourceType='GroupPolicy' }
            'remote' { $oldRule.Addresses.RemoteAddress=@('LocalSubnet') }
            'description' { $oldRule.Description='Edited' }
            'direction' { $oldRule.Direction='Outbound' }
            'protocol' { $oldRule.Ports.Protocol='UDP' }
            'edge' { $oldRule.EdgeTraversalPolicy='Allow' }
        }
        $original=$oldRule | ConvertTo-Json -Depth 5 -Compress
        foreach ($cycle in 1,2) {
            $result=Invoke-MockAction 'apply'
            Assert-Mock ($result.ok -and !$result.replacedRule -and (Get-AnnotationRule $currentId).Application.Program -eq $taskProgram) ("independent rule $kind must succeed "+($result | ConvertTo-Json -Compress))
            Assert-Mock ((Invoke-MockAction 'remove').ok -and $script:taskRules.Count -eq 1 -and ($script:taskRules[0] | ConvertTo-Json -Depth 5 -Compress) -eq $original) "preserve other entry $kind"
        }
        $taskPassed++
    }

    Reset-Mock
    $oldRule=New-MockOrphan
    $record=@{schema=1;program=$oldProgram;ruleName=$oldRule.Name;address='10.9.0.1';port=48020;blocks=@()}
    Write-AnnotationState $taskStateFile $record
    $script:taskProcesses=@([pscustomobject]@{ExecutablePath=$oldProgram})
    Assert-Mock ((Invoke-MockAction 'remove').code -eq 'owner-running' -and !$script:taskMutations.Count -and (Test-Path -LiteralPath $taskStateFile)) 'copied Data must not take over a running old host'
    $script:taskProcesses=@()
    Assert-Mock ((Invoke-MockAction 'apply').ok -and $script:taskRules[0].Application.Program -eq $taskProgram) 'copied legacy Data can migrate after old host exits'
    $script:taskRules[0].Interfaces.InterfaceAlias=@('User interface')
    $script:taskMutations=@()
    Assert-Mock ((Invoke-MockAction 'remove').code -eq 'owned-rule-conflict' -and !$script:taskMutations.Count -and (Test-Path -LiteralPath $taskStateFile)) 'preserve edited allow rule and its recovery record'
    $taskPassed++

    Reset-Mock
    $script:taskRules=@((New-MockBlock), (New-MockBlock 'prompt-udp' 'UDP'))
    $taskPlan=Invoke-MockAction 'plan'
    Assert-Mock ($taskPlan.ok -and $taskPlan.promptBlockExceptions -eq 1 -and -not $script:taskMutations.Count) 'plan must be read-only'
    $taskApplied=Invoke-MockAction 'apply'
    Assert-Mock $taskApplied.ok 'default TCP block apply failed'
    Assert-Mock (Test-AnnotationSameSet $script:taskRules[0].Ports.LocalPort @('1-48019','48021-65535')) 'only annotation port must be excluded'
    Assert-Mock (Test-AnnotationSameSet $script:taskRules[1].Ports.LocalPort @('Any')) 'UDP must remain unchanged'
    $taskAllow=Get-AnnotationRule $currentId
    Assert-Mock ($taskAllow.Application.Program -eq $taskProgram -and $taskAllow.Addresses.LocalAddress -eq '10.9.0.1' -and $taskAllow.Interfaces.InterfaceAlias -eq 'Mock VPN') 'allow must use exact program/address/interface'
    $taskReapplied=Invoke-MockAction 'apply'
    Assert-Mock ($taskReapplied.ok -and $taskReapplied.promptBlockExceptions -eq 1) 'reapply must rescan after recovery'
    Assert-Mock (-not (Test-AnnotationPortOverlap $script:taskRules[0].Ports.LocalPort 48020)) 'reapply must not restore overlapping block'
    $taskRemoved=Invoke-MockAction 'remove'
    Assert-Mock ($taskRemoved.ok -and (Test-AnnotationSameSet $script:taskRules[0].Ports.LocalPort @('Any')) -and -not (Get-AnnotationRule $currentId)) 'stop must restore original TCP block and remove owned rule'
    $taskPassed++

    Reset-Mock
    $script:taskNetworkCategory='Private'; $script:taskRules=@((New-MockBlock))
    $taskApplied=Invoke-MockAction 'apply'
    Assert-Mock ($taskApplied.ok -and $taskApplied.promptBlockExceptions -eq 0 -and (Test-AnnotationSameSet $script:taskRules[0].Ports.LocalPort @('Any'))) 'Public block must not reject Private interface'
    Invoke-MockAction 'remove' | Out-Null
    $taskPassed++

    foreach ($taskKind in @('custom','custom-name','gpo','port','subnet','all-programs')) {
        Reset-Mock
        $taskBlock=New-MockBlock
        if ($taskKind -eq 'custom') { $taskBlock.DisplayName='User explicit block' }
        if ($taskKind -eq 'custom-name') { $taskBlock.Name='User explicit block' }
        if ($taskKind -eq 'gpo') { $taskBlock.PolicyStoreSourceType='GroupPolicy' }
        if ($taskKind -eq 'port') { $taskBlock.Ports.LocalPort=@('48020') }
        if ($taskKind -eq 'subnet') { $taskBlock.Addresses.LocalAddress=@('10.9.0.0/24') }
        if ($taskKind -eq 'all-programs') { $taskBlock.Application.Program='Any' }
        $script:taskRules=@($taskBlock)
        $taskDenied=Invoke-MockAction 'apply'
        Assert-Mock (-not $taskDenied.ok -and $taskDenied.code -eq 'explicit-port-block' -and -not $script:taskMutations.Count) ('explicit policy must be preserved: '+$taskKind)
        $taskPassed++
    }

    Reset-Mock
    $script:taskRules=@((New-MockBlock))
    Invoke-MockAction 'apply' | Out-Null
    $script:taskRules[0].Ports.LocalPort=@('12345')
    $taskRemoved=Invoke-MockAction 'remove'
    Assert-Mock ($taskRemoved.ok -and (Test-AnnotationSameSet $script:taskRules[0].Ports.LocalPort @('12345'))) 'later user edits must not be overwritten'
    $taskPassed++

    Reset-Mock
    $script:taskRules=@((New-MockBlock)); $script:taskRejectNewRule=$true
    $taskFailed=Invoke-MockAction 'apply'
    Assert-Mock (-not $taskFailed.ok -and $taskFailed.phase -eq 'create-rule') 'injected creation failure must report phase'
    Assert-Mock ((Test-AnnotationSameSet $script:taskRules[0].Ports.LocalPort @('Any')) -and -not (Test-Path -LiteralPath ($taskStateFile+'.pending'))) 'failed transaction must roll back narrowed block'
    $taskPassed++

    Reset-Mock
    $script:taskRules=@((New-MockBlock))
    $taskState=[ordered]@{schema=1;program=$taskProgram;ruleName='LLRemote-Annotation-TCP';blocks=@([pscustomobject]@{name=$script:taskRules[0].Name;originalPorts=@('Any');changedPorts=@('1-48019','48021-65535')})}
    Write-AnnotationState ($taskStateFile+'.pending') $taskState
    $script:taskRules[0].Ports.LocalPort=@('1-48019','48021-65535')
    $taskApplied=Invoke-MockAction 'apply'
    Assert-Mock ($taskApplied.ok -and $taskApplied.promptBlockExceptions -eq 1) 'interrupted transaction must recover before rescan'
    Invoke-MockAction 'remove' | Out-Null
    $taskPassed++

    Reset-Mock
    $script:taskRules=@((New-MockBlock))
    $taskApplied=Invoke-MockAction 'apply' -Extended
    Assert-Mock ($taskApplied.ok -and (Test-Path -LiteralPath $taskStateFile)) 'extended Data path must persist real journal file'
    $taskRemoved=Invoke-MockAction 'remove' -Extended
    Assert-Mock ($taskRemoved.ok -and -not (Test-Path -LiteralPath $taskStateFile) -and (Test-AnnotationSameSet $script:taskRules[0].Ports.LocalPort @('Any'))) 'extended Data path must recover and delete journal'
    $taskPassed++

    Assert-Mock (Test-AnnotationSameSet (Get-AnnotationOtherPorts 1) @('2-65535')) 'first port boundary'
    Assert-Mock (Test-AnnotationSameSet (Get-AnnotationOtherPorts 65535) @('1-65534')) 'last port boundary'
    Assert-Mock (Test-AnnotationProfileOverlap 'Domain, Private' @('Private')) 'multiple-profile matching'
    Assert-Mock (Test-AnnotationAddressOverlap @('10.9.0.0/24') '10.9.0.1') 'IPv4 subnet overlap'
    Assert-Mock (-not (Test-AnnotationAddressOverlap @('10.8.0.0/24') '10.9.0.1')) 'unrelated subnet'
    Assert-Mock (Test-AnnotationAddressOverlap @('2001:db8::/32') '2001:db8::1') 'IPv6 subnet overlap'
    Assert-Mock (Test-AnnotationAddressOverlap @('10.9.0.1-10.9.0.10') '10.9.0.5') 'address range overlap'
    Assert-Mock (-not (Test-AnnotationAddressOverlap @('10.9.0.1-10.9.0.10') '10.9.0.11')) 'unrelated address range'
    Assert-Mock (Test-AnnotationAddressOverlap @('LocalSubnet') '10.9.0.1') 'symbolic scopes must not hide explicit blocks'
    $taskPassed++
    @{ok=$true;cases=$taskPassed;realFirewallMutations=0} | ConvertTo-Json -Compress
} finally {
    # This uniquely-created directory contains only mock files. Check workspace
    # containment before cleanup and never touch real Data or live rules.
    $taskAbsolute=[IO.Path]::GetFullPath($taskTestDirectory)
    $taskWork=[IO.Path]::GetFullPath((Join-Path $taskRoot '.work')) + [IO.Path]::DirectorySeparatorChar
    if ($taskAbsolute.StartsWith($taskWork,[StringComparison]::OrdinalIgnoreCase) -and ((Get-Item -LiteralPath $taskAbsolute).Attributes -band [IO.FileAttributes]::ReparsePoint) -eq 0) {
        Remove-Item -LiteralPath $taskAbsolute -Recurse -Force
    }
}
