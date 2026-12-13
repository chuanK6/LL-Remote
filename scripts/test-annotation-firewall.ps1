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

function Get-NetIPAddress { param($AddressState) [pscustomobject]@{IPAddress='10.9.0.1';InterfaceIndex=10;InterfaceAlias='Mock VPN'} }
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
function New-MockBlock([string]$Name='prompt-tcp',[string]$Protocol='TCP',[string]$Profile='Public') {
    [pscustomobject]@{
        Name=$Name;DisplayName='Moonlight Game Streaming Client';Group='';PolicyStoreSourceType='Local'
        Direction='Inbound';Action='Block';Enabled='True';Profile=$Profile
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
}
$taskPassed=0
try {
    $script:taskRules=@((New-MockBlock), (New-MockBlock 'prompt-udp' 'UDP'))
    $taskPlan=Invoke-MockAction 'plan'
    Assert-Mock ($taskPlan.ok -and $taskPlan.promptBlockExceptions -eq 1 -and -not $script:taskMutations.Count) 'plan must be read-only'
    $taskApplied=Invoke-MockAction 'apply'
    Assert-Mock $taskApplied.ok 'default TCP block apply failed'
    Assert-Mock (Test-AnnotationSameSet $script:taskRules[0].Ports.LocalPort @('1-48019','48021-65535')) 'only annotation port must be excluded'
    Assert-Mock (Test-AnnotationSameSet $script:taskRules[1].Ports.LocalPort @('Any')) 'UDP must remain unchanged'
    $taskAllow=Get-AnnotationRule 'LLRemote-Annotation-TCP'
    Assert-Mock ($taskAllow.Application.Program -eq $taskProgram -and $taskAllow.Addresses.LocalAddress -eq '10.9.0.1' -and $taskAllow.Interfaces.InterfaceAlias -eq 'Mock VPN') 'allow must use exact program/address/interface'
    $taskReapplied=Invoke-MockAction 'apply'
    Assert-Mock ($taskReapplied.ok -and $taskReapplied.promptBlockExceptions -eq 1) 'reapply must rescan after recovery'
    Assert-Mock (-not (Test-AnnotationPortOverlap $script:taskRules[0].Ports.LocalPort 48020)) 'reapply must not restore overlapping block'
    $taskRemoved=Invoke-MockAction 'remove'
    Assert-Mock ($taskRemoved.ok -and (Test-AnnotationSameSet $script:taskRules[0].Ports.LocalPort @('Any')) -and -not (Get-AnnotationRule 'LLRemote-Annotation-TCP')) 'stop must restore original TCP block and remove owned rule'
    $taskPassed++

    Reset-Mock
    $script:taskNetworkCategory='Private'; $script:taskRules=@((New-MockBlock))
    $taskApplied=Invoke-MockAction 'apply'
    Assert-Mock ($taskApplied.ok -and $taskApplied.promptBlockExceptions -eq 0 -and (Test-AnnotationSameSet $script:taskRules[0].Ports.LocalPort @('Any'))) 'Public block must not reject Private interface'
    Invoke-MockAction 'remove' | Out-Null
    $taskPassed++

    foreach ($taskKind in @('custom','gpo','port','subnet','all-programs')) {
        Reset-Mock
        $taskBlock=New-MockBlock
        if ($taskKind -eq 'custom') { $taskBlock.DisplayName='User explicit block' }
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
    $taskState=[ordered]@{schema=1;program=$taskProgram;ruleName='LLRemote-Annotation-TCP';blocks=@([pscustomobject]@{name='prompt-tcp';originalPorts=@('Any');changedPorts=@('1-48019','48021-65535')})}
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
    if ($taskAbsolute.StartsWith($taskWork,[StringComparison]::OrdinalIgnoreCase) -and (Get-Item -LiteralPath $taskAbsolute).Attributes -band [IO.FileAttributes]::ReparsePoint -eq 0) {
        Remove-Item -LiteralPath $taskAbsolute -Recurse -Force
    }
}
