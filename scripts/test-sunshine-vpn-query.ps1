# Full production transaction with mocked NetSecurity; no system rule changes.
$ErrorActionPreference='Stop'
$workspace=[IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot,'..'))
$testRoot=[IO.Path]::Combine($workspace,'.work','sunshine-reachability','adaptive-firewall-fixture')
[IO.Directory]::CreateDirectory($testRoot) | Out-Null
$program=[IO.Path]::Combine($testRoot,'sunshine.exe');[IO.File]::WriteAllText($program,'mock-program')
$state=[IO.Path]::Combine($testRoot,'state.json')
foreach($fixtureFile in @($state,$state+'.pending',$state+'.progress')){if([IO.File]::Exists($fixtureFile)){[IO.File]::Delete($fixtureFile)}}
$source=[IO.File]::ReadAllText([IO.Path]::Combine($workspace,'component-tools','ConfigureSunshineVpn.ps1'))
$entry=[scriptblock]::Create($source.Replace('exit 1','return'))
$script:rules=[Collections.Generic.List[object]]::new()
$script:fullQueries=0;$script:newCalls=0;$script:failCreate=0;$script:failRemove=$false;$script:passed=0
function Assert-Test([bool]$Condition,[string]$Name){if(-not $Condition){throw "vpn-query-fixture-$Name"};$script:passed++}
function New-TestRule($Name,$Group,$Program,$Action='Allow',$Profile='Any',$Protocol='TCP',$Ports=@('Any'),$Address=@('Any'),$Alias=@('Any')) {
 return [pscustomobject]@{Name=$Name;DisplayName=$Name;Description=$Group;Group=$Group;Enabled='True';Direction='Inbound';Action=$Action;Profile=$Profile;PolicyStoreSourceType='Local';EdgeTraversalPolicy='Block';
  Application=[pscustomobject]@{Program=$Program;Package='Any'};Port=[pscustomobject]@{Protocol=$Protocol;LocalPort=@($Ports);RemotePort=@('Any')};Address=[pscustomobject]@{LocalAddress=@($Address);RemoteAddress=@('Any')};
  Interface=[pscustomobject]@{InterfaceAlias=@($Alias)};InterfaceType=[pscustomobject]@{InterfaceType='Any'};Service=[pscustomobject]@{Service='Any'};
  Security=[pscustomobject]@{Authentication='NotRequired';Encryption='NotRequired';LocalUser='Any';RemoteUser='Any';RemoteMachine='Any';OverrideBlockRules='False'}}
}
function Get-NetFirewallRule {
 [CmdletBinding()]param($PolicyStore,$Name,$Enabled,$Direction,$Action,$Group)
 $values=@($script:rules)
 if($Name){$values=@($values|Where-Object Name -eq $Name)}
 if($Enabled){$values=@($values|Where-Object Enabled -eq ([string]$Enabled))}
 if($Direction){$values=@($values|Where-Object Direction -eq $Direction)}
 if($Action){$values=@($values|Where-Object Action -eq $Action)}
 if($Group){$values=@($values|Where-Object Group -eq $Group)}
 if(-not $Name -and -not $Action -and -not $Group){$script:fullQueries++}
 if(-not $values.Count){$PSCmdlet.ThrowTerminatingError([Management.Automation.ErrorRecord]::new([Exception]::new('mock-empty'),'mock-empty',[Management.Automation.ErrorCategory]::ObjectNotFound,$null))}
 return $values
}
function Get-NetFirewallApplicationFilter {param([Parameter(ValueFromPipeline=$true)]$InputObject)process{$InputObject.Application}}
function Get-NetFirewallPortFilter {param([Parameter(ValueFromPipeline=$true)]$InputObject)process{$InputObject.Port}}
function Get-NetFirewallAddressFilter {param([Parameter(ValueFromPipeline=$true)]$InputObject)process{$InputObject.Address}}
function Get-NetFirewallInterfaceFilter {param([Parameter(ValueFromPipeline=$true)]$InputObject)process{$InputObject.Interface}}
function Get-NetFirewallInterfaceTypeFilter {param([Parameter(ValueFromPipeline=$true)]$InputObject)process{$InputObject.InterfaceType}}
function Get-NetFirewallServiceFilter {param([Parameter(ValueFromPipeline=$true)]$InputObject)process{$InputObject.Service}}
function Get-NetFirewallSecurityFilter {param([Parameter(ValueFromPipeline=$true)]$InputObject)process{$InputObject.Security}}
function Get-NetIPAddress {[CmdletBinding()]param($AddressFamily) [pscustomobject]@{IPAddress='10.9.0.1';InterfaceIndex=10}}
function Get-NetAdapter {[CmdletBinding()]param([switch]$IncludeHidden) [pscustomobject]@{ifIndex=10;PnPDeviceID='SWD\WINTUN\fixture';DriverFileName='wintun.sys';Status='Up';Name='Fixture VPN'}}
function Get-NetConnectionProfile {[CmdletBinding()]param($InterfaceIndex) [pscustomobject]@{NetworkCategory='Public'}}
function Get-NetFirewallProfile {[CmdletBinding()]param($PolicyStore) [pscustomobject]@{Name='Public';Enabled='True';AllowInboundRules='True';AllowLocalFirewallRules='True';DisabledInterfaceAliases=@()}}
function New-NetFirewallRule {
 [CmdletBinding()]param($PolicyStore,$Name,$DisplayName,$Group,$Description,$Enabled,$Direction,$Action,$Profile,$Program,$Protocol,$LocalPort,$RemotePort,$LocalAddress,$RemoteAddress,$InterfaceAlias,$InterfaceType,$EdgeTraversalPolicy)
 $script:newCalls++;if($script:failCreate -eq $script:newCalls){throw 'fixture-create-failed'}
 $value=New-TestRule $Name $Group $Program $Action $Profile $Protocol $LocalPort $LocalAddress $InterfaceAlias
 $script:rules.Add($value);return $value
}
function Set-NetFirewallRule {
 [CmdletBinding()]param($InputObject,$Enabled,$Direction,$Action,$Profile,$Program,$Protocol,$LocalPort,$RemotePort,$LocalAddress,$RemoteAddress,$InterfaceAlias,$InterfaceType,$EdgeTraversalPolicy,$Description)
 foreach($key in @('Enabled','Direction','Action','Profile','Description','EdgeTraversalPolicy')){if($PSBoundParameters.ContainsKey($key)){$InputObject.$key=Get-Variable $key -ValueOnly}}
 if($PSBoundParameters.ContainsKey('LocalAddress')){$InputObject.Address.LocalAddress=@($LocalAddress)}
 if($PSBoundParameters.ContainsKey('LocalPort')){$InputObject.Port.LocalPort=@($LocalPort)}
 if($PSBoundParameters.ContainsKey('Protocol')){$InputObject.Port.Protocol=$Protocol}
 if($PSBoundParameters.ContainsKey('Program')){$InputObject.Application.Program=$Program}
 if($PSBoundParameters.ContainsKey('InterfaceAlias')){$InputObject.Interface.InterfaceAlias=@($InterfaceAlias)}
 return $InputObject
}
function Remove-NetFirewallRule {[CmdletBinding()]param($InputObject)if($script:failRemove){throw 'fixture-remove-failed'};[void]$script:rules.Remove($InputObject)}
function Invoke-Test([switch]$Restore) {
 $script:newCalls=0
 $arguments=@{Program=$program;StateFile=$state;BasePort=47989;Apply=$true}
 if($Restore){$arguments.Restore=$true}else{$arguments.LocalAddress='10.9.0.1'}
 return (& $entry @arguments | ConvertFrom-Json)
}
$report=Invoke-Test
Assert-Test $report.ok 'empty-filtered-queries-are-readiness-not-provider-errors'
Assert-Test ($report.ownedRuleCount -eq 2 -and $script:rules.Count -eq 2) 'creates-only-scoped-tcp-and-udp-rules'
Assert-Test ($script:fullQueries -eq 0) 'generated-rule-ids-use-provider-query-without-whole-store-enumeration'
$progress=[IO.File]::ReadAllText($state+'.progress')|ConvertFrom-Json
Assert-Test ($progress.pid -eq $PID -and $progress.mutationStarted -and $progress.phase -eq 'persist-state') 'progress-identifies-pid-phase-and-mutation'
$report=Invoke-Test -Restore
Assert-Test ($report.ok -and $script:rules.Count -eq 0 -and -not [IO.File]::Exists($state)) 'restores-and-cleans-owned-rules'
$script:rules.Add((New-TestRule 'custom-block' 'user-rule' 'Any' 'Block'))
$before=$script:rules|ConvertTo-Json -Depth 6
$report=Invoke-Test
Assert-Test (-not $report.ok -and $report.code -eq 'policy-blocked' -and -not $report.mutationStarted) 'custom-global-blocks-remain-rejected-before-mutation'
Assert-Test (($script:rules|ConvertTo-Json -Depth 6) -eq $before) 'custom-rule-remains-unchanged'
$script:rules.Clear()
$automatic=New-TestRule 'automatic-sunshine-block' 'Sunshine Defaults' $program 'Block' 'Public'
$script:rules.Add($automatic)
$report=Invoke-Test
Assert-Test ($report.ok -and $report.blockCount -eq 1 -and $report.ownedRuleCount -eq 3) 'scoped-automatic-block-has-reversible-exception-and-port-guard'
Assert-Test ('Any' -notin @($automatic.Address.LocalAddress)) 'temporarily-exempts-only-selected-vpn-address'
$report=Invoke-Test -Restore
Assert-Test ($report.ok -and $script:rules.Count -eq 1 -and $automatic.Address.LocalAddress[0] -eq 'Any') 'original-block-restored-without-removing-user-rule'
$script:rules.Clear();$script:failCreate=2
$report=Invoke-Test
Assert-Test (-not $report.ok -and $report.mutationStarted -and $report.rollbackComplete) 'failed-second-create-restores-first-rule'
Assert-Test ($script:rules.Count -eq 0 -and -not [IO.File]::Exists($state+'.pending')) 'successful-rollback-clears-journal'
$script:failRemove=$true
$report=Invoke-Test
Assert-Test (-not $report.ok -and -not $report.rollbackComplete -and [IO.File]::Exists($state+'.pending')) 'failed-cleanup-retains-recovery-record'
$script:failCreate=0;$script:failRemove=$false
$report=Invoke-Test -Restore
Assert-Test ($report.ok -and $script:rules.Count -eq 0 -and -not [IO.File]::Exists($state+'.pending')) 'fresh-restore-recovers-interrupted-transaction'
$currentProgram=$program
$program=[IO.Path]::Combine($testRoot,'previous','engines','Sunshine','sunshine.exe')
[IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($program))|Out-Null
[IO.File]::WriteAllText($program,'old-mock')
$report=Invoke-Test
Assert-Test ($report.ok -and $script:rules.Count -eq 2) 'old-package-installed'
[IO.File]::Delete($program)
$previousProgram=$program
$program=$currentProgram
$report=Invoke-Test
Assert-Test (-not $report.ok -and $report.code -eq 'state-conflict' -and $script:rules.Count -eq 2) 'new-package-cannot-adopt-old-state'
$program=$previousProgram
$report=Invoke-Test -Restore
Assert-Test ($report.ok -and $script:rules.Count -eq 0) 'removed-package-restores-by-old-path'
$program=$currentProgram
$report=Invoke-Test
Assert-Test ($report.ok -and $script:rules.Count -eq 2 -and @($script:rules | Where-Object {$_.Application.Program -ne $currentProgram}).Count -eq 0) 'new-package-uses-current-path'
$report=Invoke-Test -Restore
Assert-Test ($report.ok -and $script:rules.Count -eq 0) 'restored-after-upgrade'
@{passed=$script:passed;productionTransaction=$true;netSecurity='mocked';systemChanged=$false}|ConvertTo-Json -Compress
