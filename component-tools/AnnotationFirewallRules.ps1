function Get-AnnotationProgramPath([string]$Value) {
    $taskPath = [IO.Path]::GetFullPath($Value)
    if ($taskPath.StartsWith('\\?\', [StringComparison]::Ordinal)) { $taskPath = $taskPath.Substring(4) }
    if ($taskPath -notmatch '^[A-Za-z]:\\' -or [IO.Path]::GetFileName($taskPath) -ine 'Moonlight.exe') { throw 'program-invalid' }
    return $taskPath
}
function Test-AnnotationSameSet($Left, $Right) {
    return (@($Left | ForEach-Object { [string]$_ } | Sort-Object) -join '|') -eq (@($Right | ForEach-Object { [string]$_ } | Sort-Object) -join '|')
}
function Get-AnnotationOtherPorts([int]$Port) {
    $taskPorts = @()
    if ($Port -gt 1) { $taskPorts += if ($Port -eq 2) { '1' } else { '1-' + ($Port - 1) } }
    if ($Port -lt 65535) { $taskPorts += if ($Port -eq 65534) { '65535' } else { ($Port + 1).ToString() + '-65535' } }
    return $taskPorts
}
function Test-AnnotationPortOverlap($Ports, [int]$Port) {
    foreach ($taskValue in @($Ports)) {
        if ($taskValue -eq 'Any' -or $taskValue -eq [string]$Port) { return $true }
        if ($taskValue -match '^([0-9]+)-([0-9]+)$' -and $Port -ge [int]$Matches[1] -and $Port -le [int]$Matches[2]) { return $true }
    }
    return $false
}
function Test-AnnotationProfileOverlap($Profiles, $Selected) {
    $taskValues = @(([string]$Profiles -split ',') | ForEach-Object { $_.Trim() })
    return 'Any' -in $taskValues -or @($Selected | Where-Object { $_ -in $taskValues }).Count -gt 0
}
function Compare-AnnotationIpBytes($Left, $Right) {
    for ($taskIndex=0; $taskIndex -lt $Left.Length; $taskIndex++) {
        if ($Left[$taskIndex] -lt $Right[$taskIndex]) { return -1 }
        if ($Left[$taskIndex] -gt $Right[$taskIndex]) { return 1 }
    }
    return 0
}
function Test-AnnotationAddressOverlap($Addresses, [string]$Address) {
    $taskTarget = [Net.IPAddress]::Parse($Address).GetAddressBytes()
    foreach ($taskValue in @($Addresses)) {
        if ($taskValue -eq 'Any') { return $true }
        $taskParsed = $null
        if ([Net.IPAddress]::TryParse($taskValue, [ref]$taskParsed)) {
            if ($taskTarget.Length -eq $taskParsed.GetAddressBytes().Length -and (Compare-AnnotationIpBytes $taskTarget $taskParsed.GetAddressBytes()) -eq 0) { return $true }
            continue
        }
        if ($taskValue -match '^(.+)/([0-9]+)$') {
            $taskNetwork = $null; $taskPrefix = [int]$Matches[2]
            if ([Net.IPAddress]::TryParse($Matches[1], [ref]$taskNetwork)) {
                $taskBytes = $taskNetwork.GetAddressBytes()
                if ($taskBytes.Length -ne $taskTarget.Length) { continue }
                if ($taskPrefix -le $taskTarget.Length * 8) {
                    $taskSame=$true
                    for ($taskBit=0; $taskBit -lt $taskPrefix; $taskBit++) {
                        $taskByte=[int][Math]::Floor($taskBit/8); $taskMask=1 -shl (7-($taskBit%8))
                        if (($taskBytes[$taskByte] -band $taskMask) -ne ($taskTarget[$taskByte] -band $taskMask)) { $taskSame=$false; break }
                    }
                    if ($taskSame) { return $true }
                    continue
                }
            }
        }
        if ($taskValue -match '^([^-]+)-([^-]+)$') {
            $taskStart=$null; $taskEnd=$null
            if ([Net.IPAddress]::TryParse($Matches[1], [ref]$taskStart) -and [Net.IPAddress]::TryParse($Matches[2], [ref]$taskEnd)) {
                if ($taskStart.GetAddressBytes().Length -ne $taskTarget.Length -or $taskEnd.GetAddressBytes().Length -ne $taskTarget.Length) { continue }
                if ((Compare-AnnotationIpBytes $taskTarget $taskStart.GetAddressBytes()) -ge 0 -and (Compare-AnnotationIpBytes $taskTarget $taskEnd.GetAddressBytes()) -le 0) { return $true }
                continue
            }
        }
        # Windows symbolic address scopes may include this interface. Never
        # report an explicit block as absent when it cannot be resolved here.
        return $true
    }
    return $false
}
function Test-AnnotationPromptBlock($Rule, $Application, $PortFilter, $Address, $Interface, $Service, [string]$Program) {
    return $Rule.PolicyStoreSourceType -eq 'Local' -and $Rule.Direction -eq 'Inbound' -and $Rule.Action -eq 'Block' -and
        $Rule.Enabled -eq 'True' -and -not $Rule.Group -and
        $Rule.DisplayName -in @('Moonlight Game Streaming Client','Moonlight','Moonlight.exe') -and
        $Application.Program -eq $Program -and (-not $Application.Package -or $Application.Package -eq 'Any') -and
        $PortFilter.Protocol -in @('TCP','6') -and
        (Test-AnnotationSameSet $PortFilter.LocalPort @('Any')) -and (Test-AnnotationSameSet $PortFilter.RemotePort @('Any')) -and
        (Test-AnnotationSameSet $Address.LocalAddress @('Any')) -and (Test-AnnotationSameSet $Address.RemoteAddress @('Any')) -and
        (Test-AnnotationSameSet $Interface.InterfaceAlias @('Any')) -and $Service.Service -eq 'Any'
}
function Get-AnnotationRule([string]$Name, [string]$Store='PersistentStore') {
    if ([string]::IsNullOrWhiteSpace($Name)) { return $null }
    $taskQuery = @{PolicyStore=$Store;ErrorAction='Stop'}
    if ($Name.IndexOfAny([char[]]'[]*?') -lt 0) { $taskQuery.Name = $Name }
    try {
        return Get-NetFirewallRule @taskQuery | Where-Object Name -eq $Name | Select-Object -First 1
    } catch { if ($_.CategoryInfo.Category -ne 'ObjectNotFound') { throw } }
}
function Get-AnnotationInboundBlocks {
    try {
        Get-NetFirewallRule -PolicyStore ActiveStore -Direction Inbound -Action Block -Enabled True -ErrorAction Stop
    } catch { if ($_.CategoryInfo.Category -ne 'ObjectNotFound') { throw } }
}
function Write-AnnotationState([string]$Path, $State) {
    $taskParent = [IO.Path]::GetDirectoryName($Path)
    [IO.Directory]::CreateDirectory($taskParent) | Out-Null
    $taskTemporary = $Path + '.tmp-' + [guid]::NewGuid().ToString('N')
    try {
        [IO.File]::WriteAllText($taskTemporary, ($State | ConvertTo-Json -Depth 8), [Text.UTF8Encoding]::new($false))
        Move-Item -LiteralPath $taskTemporary -Destination $Path -Force
    } finally { if (Test-Path -LiteralPath $taskTemporary) { Remove-Item -LiteralPath $taskTemporary -Force } }
}
function Restore-AnnotationState([string]$StatePath, [string]$JournalPath, [string]$CurrentProgram, [string]$RuleName, [string]$Group) {
    $taskPath = if (Test-Path -LiteralPath $JournalPath) { $JournalPath } else { $StatePath }
    $taskRestored = 0
    if (Test-Path -LiteralPath $taskPath) {
        $taskState = Get-Content -LiteralPath $taskPath -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($taskState.schema -ne 1 -or $taskState.ruleName -ne $RuleName) { throw 'state-invalid' }
        $taskRecordedProgram = Get-AnnotationProgramPath $taskState.program
        foreach ($taskChange in @($taskState.blocks)) {
            $taskRule = Get-AnnotationRule $taskChange.name
            if (-not $taskRule) { continue }
            $taskApplication = $taskRule | Get-NetFirewallApplicationFilter
            $taskFilter = $taskRule | Get-NetFirewallPortFilter
            if ($taskApplication.Program -ne $taskRecordedProgram -or $taskRule.Action -ne 'Block' -or $taskRule.Direction -ne 'Inbound' -or $taskRule.Group -or $taskFilter.Protocol -notin @('TCP','6')) { throw 'state-conflict' }
            # Preserve a user's later rule edits. Restore only our exact port edit.
            if (Test-AnnotationSameSet $taskFilter.LocalPort $taskChange.changedPorts) {
                Set-NetFirewallRule -InputObject $taskRule -LocalPort @($taskChange.originalPorts) | Out-Null
                $taskRestored++
            }
        }
        $taskOwned = Get-AnnotationRule $RuleName
        if ($taskOwned) {
            if ($taskOwned.Group -ne $Group -or ($taskOwned | Get-NetFirewallApplicationFilter).Program -ne $taskRecordedProgram) { throw 'owned-rule-conflict' }
            Remove-NetFirewallRule -InputObject $taskOwned | Out-Null
        }
        foreach ($taskFile in @($StatePath,$JournalPath)) { if (Test-Path -LiteralPath $taskFile) { Remove-Item -LiteralPath $taskFile -Force } }
    } else {
        $taskOwned = Get-AnnotationRule $RuleName
        if ($taskOwned -and $taskOwned.Group -ne $Group) { throw 'owned-rule-conflict' }
        if ($taskOwned -and ($taskOwned | Get-NetFirewallApplicationFilter).Program -eq $CurrentProgram) { Remove-NetFirewallRule -InputObject $taskOwned | Out-Null }
    }
    return $taskRestored
}
