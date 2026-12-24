param(
    [Parameter(Mandatory=$true)][ValidateSet('apply','remove','plan')][string]$Action,
    [Parameter(Mandatory=$true)][string]$Program,
    [string]$LocalAddress,
    [ValidateRange(1,65535)][int]$Port=48020,
    [Parameter(Mandatory=$true)][string]$StateFile
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$taskName = 'LLRemote-Annotation-TCP'
$taskGroup = 'LLRemote Annotation'
$taskPhase = 'validation'
try {
    # Tauri/current_exe use Win32 extended paths. Windows PowerShell 5's
    # provider cmdlets (including Join-Path) cannot resolve that drive prefix.
    $taskScriptRoot = [IO.Path]::GetFullPath($PSScriptRoot)
    if ($taskScriptRoot.StartsWith('\\?\UNC\', [StringComparison]::OrdinalIgnoreCase)) { $taskScriptRoot = '\\' + $taskScriptRoot.Substring(8) }
    elseif ($taskScriptRoot.StartsWith('\\?\', [StringComparison]::Ordinal)) { $taskScriptRoot = $taskScriptRoot.Substring(4) }
    . ([IO.Path]::Combine($taskScriptRoot, 'AnnotationFirewallRules.ps1'))
    $taskStatePath = [IO.Path]::GetFullPath($StateFile)
    if ($taskStatePath.StartsWith('\\?\UNC\', [StringComparison]::OrdinalIgnoreCase)) { $taskStatePath = '\\' + $taskStatePath.Substring(8) }
    elseif ($taskStatePath.StartsWith('\\?\', [StringComparison]::Ordinal)) { $taskStatePath = $taskStatePath.Substring(4) }
    $taskJournalPath = $taskStatePath + '.pending'
    if ([IO.Path]::GetFileName($taskStatePath) -ne 'annotation-firewall.json') { throw 'state-invalid' }
    $taskProgram = Get-AnnotationProgramPath $Program
    if ((Get-Item -LiteralPath $taskProgram).Name -ine 'Moonlight.exe') { throw 'program-invalid' }
    if ($Action -eq 'remove') {
        $taskPhase = 'restore'
        $taskRestored = Restore-AnnotationState $taskStatePath $taskJournalPath $taskProgram $taskName $taskGroup
        @{ok=$true;restoredBlocks=$taskRestored} | ConvertTo-Json -Compress
        exit 0
    }
    $taskPhase = 'interfaces'
    $taskIp = [Net.IPAddress]::Parse($LocalAddress).ToString()
    $taskInterfaces = @(Get-NetIPAddress -AddressState Preferred | Where-Object IPAddress -eq $taskIp)
    if ($taskInterfaces.Count -ne 1) { throw 'address-not-bound' }
    $taskInterfaceGuid = Get-AnnotationInterfaceGuid $taskInterfaces[0]
    $taskProfiles = @(Get-NetConnectionProfile -InterfaceIndex $taskInterfaces[0].InterfaceIndex -ErrorAction SilentlyContinue | ForEach-Object { if ($_.NetworkCategory -eq 'DomainAuthenticated') { 'Domain' } else { [string]$_.NetworkCategory } })
    if (-not $taskProfiles.Count) { $taskProfiles = @('Public') }
    $taskPhase = 'policy'
    $taskActiveProfiles = @(Get-NetFirewallProfile -PolicyStore ActiveStore | Where-Object { $_.Name -in $taskProfiles -and $_.Enabled -eq 'True' })
    if ($taskActiveProfiles | Where-Object AllowInboundRules -eq 'False') { throw 'policy-inbound-disabled' }
    if ($taskActiveProfiles | Where-Object AllowLocalFirewallRules -eq 'False') { throw 'policy-local-rules-disabled' }
    # Restore a previous transaction BEFORE collecting current block filters.
    # Otherwise a reapply sees our narrowed ports, then restores Any too late.
    if ($Action -eq 'apply') {
        $taskPhase = 'recovery'
        Restore-AnnotationState $taskStatePath $taskJournalPath $taskProgram $taskName $taskGroup | Out-Null
        $taskPhase = 'policy'
    }
    $taskChanges = @()
    foreach ($taskBlock in Get-AnnotationInboundBlocks) {
        $taskApplication = $taskBlock | Get-NetFirewallApplicationFilter
        if ($taskApplication.Program -notin @($taskProgram,'Any')) { continue }
        $taskService = $taskBlock | Get-NetFirewallServiceFilter
        if ($taskService.Service -ne 'Any' -or ($taskApplication.Package -and $taskApplication.Package -ne 'Any')) { continue }
        if (-not (Test-AnnotationProfileOverlap $taskBlock.Profile $taskProfiles)) { continue }
        $taskAddress = $taskBlock | Get-NetFirewallAddressFilter
        if (-not (Test-AnnotationAddressOverlap $taskAddress.LocalAddress $taskIp)) { continue }
        $taskInterface = $taskBlock | Get-NetFirewallInterfaceFilter
        if ('Any' -notin @($taskInterface.InterfaceAlias) -and $taskInterfaces[0].InterfaceAlias -notin @($taskInterface.InterfaceAlias)) { continue }
        $taskFilter = $taskBlock | Get-NetFirewallPortFilter
        if ($taskFilter.Protocol -notin @('TCP','6','Any')) { continue }
        if (-not (Test-AnnotationPortOverlap $taskFilter.LocalPort $Port)) { continue }
        if (-not (Test-AnnotationPromptBlock $taskBlock $taskApplication $taskFilter $taskAddress $taskInterface $taskService $taskProgram)) { throw 'explicit-port-block' }
        $taskChanges += [pscustomobject]@{name=$taskBlock.Name;originalPorts=@($taskFilter.LocalPort);changedPorts=@(Get-AnnotationOtherPorts $Port)}
    }
    $taskAlias = $taskInterfaces[0].InterfaceAlias
    $taskId = Get-AnnotationRuleId $taskName $taskProgram
    $taskState = [ordered]@{schema=1;program=$taskProgram;ruleName=$taskId;port=$Port;address=$taskIp;interfaceAlias=$taskAlias;interfaceGuid=$taskInterfaceGuid;blocks=$taskChanges}
    $taskPhase = 'migration'
    $taskOrphans = @()
    foreach ($taskCandidate in @($taskId,$taskName)) {
        $taskExisting = Get-AnnotationRule $taskCandidate
        if (-not $taskExisting) { continue }
        $taskPrevious = ($taskExisting | Get-NetFirewallApplicationFilter).Program
        if ($taskCandidate -eq $taskId -and $taskPrevious -ne $taskProgram) { Stop-AnnotationConflict 'owned-rule-conflict' $taskPrevious }
        $taskOrphan = [ordered]@{schema=1;program=$taskPrevious;ruleName=$taskCandidate;port=$Port;address=$taskIp;interfaceAlias=$taskAlias;blocks=@();orphan=$true}
        try {
            Assert-AnnotationLease $taskExisting $taskOrphan $taskProgram $taskCandidate $taskGroup
            $taskOrphans += $taskOrphan
        } catch {
            # A different executable's legacy entry cannot authorize this one.
            # Leave it untouched when its scope, provenance or owner is uncertain.
            # Applicable inbound blocks were checked independently above.
            if ($taskCandidate -ne $taskName -or $taskPrevious -eq $taskProgram -or
                $taskPrevious -notmatch '^[A-Za-z]:\\.+\.exe$' -or
                $_.Exception.Message -notin @('owned-rule-conflict','owner-running','owner-unverified')) { throw }
        }
    }
    if ($Action -eq 'plan') {
        @{ok=$true;dryRun=$true;annotationPort=$Port;profiles=$taskProfiles;promptBlockExceptions=$taskChanges.Count;otherPortsRemainBlocked=$true;replaceRule=[bool]$taskOrphans.Count} | ConvertTo-Json -Compress
        exit 0
    }
    foreach ($taskOrphan in $taskOrphans) {
        Write-AnnotationState $taskJournalPath $taskOrphan
        Restore-AnnotationState $taskStatePath $taskJournalPath $taskProgram $taskName $taskGroup | Out-Null
    }
    $taskPhase = 'create-rule'
    Write-AnnotationState $taskJournalPath $taskState
    try {
        $taskPhase = 'port-exception'
        foreach ($taskChange in $taskChanges) {
            $taskRule = Get-AnnotationRule $taskChange.name
            if (-not $taskRule -or -not (Test-AnnotationPromptBlock $taskRule ($taskRule | Get-NetFirewallApplicationFilter) ($taskRule | Get-NetFirewallPortFilter) ($taskRule | Get-NetFirewallAddressFilter) ($taskRule | Get-NetFirewallInterfaceFilter) ($taskRule | Get-NetFirewallServiceFilter) $taskProgram)) { throw 'state-conflict' }
            Set-NetFirewallRule -InputObject $taskRule -LocalPort @($taskChange.changedPorts) | Out-Null
        }
        $taskPhase = 'create-rule'
        New-NetFirewallRule -PolicyStore PersistentStore -Name $taskId -DisplayName $taskId -Group $taskGroup -Program $taskProgram -Direction Inbound -Action Allow -Protocol TCP -LocalPort $Port -LocalAddress $taskIp -InterfaceAlias $taskAlias -RemoteAddress Any -Profile Any -Enabled True -EdgeTraversalPolicy Block | Out-Null
        $taskPhase = 'verify-rule'
        $taskActive = Get-AnnotationRule $taskId ActiveStore
        if (-not $taskActive) { throw 'rules-ineffective' }
        Assert-AnnotationLease $taskActive $taskState $taskProgram $taskId $taskGroup
        Write-AnnotationState $taskStatePath $taskState
        Remove-Item -LiteralPath $taskJournalPath -Force
    } catch {
        $taskFailure = $_
        try { Restore-AnnotationState $taskStatePath $taskJournalPath $taskProgram $taskName $taskGroup | Out-Null } catch {}
        throw $taskFailure
    }
    @{ok=$true;promptBlockExceptions=$taskChanges.Count;replacedRule=[bool]$taskOrphans.Count} | ConvertTo-Json -Compress
} catch {
    $taskCode = $_.Exception.Message
    if ($taskCode -notin @('program-invalid','owned-rule-conflict','owner-running','owner-unverified','address-not-bound','rules-ineffective','policy-inbound-disabled','policy-local-rules-disabled','explicit-port-block','state-invalid','state-conflict')) { $taskCode='firewall-operation-failed' }
    $taskDetail = $_.Exception
    while ($taskDetail.InnerException) { $taskDetail = $taskDetail.InnerException }
    $taskNativeError = if ($taskDetail.PSObject.Properties['NativeErrorCode']) { [int]$taskDetail.NativeErrorCode } else { $null }
    if ($taskCode -eq 'firewall-operation-failed' -and ($_.CategoryInfo.Category -eq 'PermissionDenied' -or $taskDetail.HResult -eq -2147024891 -or $taskNativeError -eq 5)) { $taskCode='access-denied' }
    @{ok=$false;code=$taskCode;phase=$taskPhase;hresult=[long]$taskDetail.HResult;nativeErrorCode=$taskNativeError;conflictProgram=$taskDetail.Data['conflictProgram'];interfaceUnresolved=[bool]$taskDetail.Data['interfaceUnresolved']} | ConvertTo-Json -Compress
    exit 1
}
