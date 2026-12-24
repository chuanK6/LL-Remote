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
function Test-AnnotationPromptBlock($Rule, $Application, $PortFilter, $Address, $Interface, $Service, [string]$Program, $ExpectedPorts=@('Any')) {
    return $Rule.PolicyStoreSourceType -eq 'Local' -and $Rule.Direction -eq 'Inbound' -and $Rule.Action -eq 'Block' -and
        $Rule.Name -match '^TCP Query User\{[0-9a-f-]{36}\}' -and
        $Rule.Enabled -eq 'True' -and -not $Rule.Group -and
        $Rule.DisplayName -in @('Moonlight Game Streaming Client','Moonlight','Moonlight.exe') -and
        $Application.Program -eq $Program -and (-not $Application.Package -or $Application.Package -eq 'Any') -and
        $PortFilter.Protocol -in @('TCP','6') -and
        (Test-AnnotationSameSet $PortFilter.LocalPort $ExpectedPorts) -and (Test-AnnotationSameSet $PortFilter.RemotePort @('Any')) -and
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
function Stop-AnnotationConflict([string]$Code, [string]$Path, [switch]$InterfaceUnresolved) {
    $taskException = [InvalidOperationException]::new($Code)
    $taskException.Data['conflictProgram'] = $Path
    if ($InterfaceUnresolved) { $taskException.Data['interfaceUnresolved'] = $true }
    throw $taskException
}

# Different portable directories must not compete for one machine-wide ID.
# Derive it from the same normalized path Windows uses for the program filter.
function Get-AnnotationRuleId([string]$BaseName, [string]$Program) {
    $hash = [Security.Cryptography.SHA256]::Create()
    try {
        $bytes = $hash.ComputeHash([Text.Encoding]::UTF8.GetBytes($Program.ToUpperInvariant()))
        return $BaseName + '-' + [BitConverter]::ToString($bytes,0,12).Replace('-','')
    } finally { $hash.Dispose() }
}

# Never infer ownership from the display name alone. A removed portable
# directory can only be recognized by its versioned LL distribution layout.
function Assert-AnnotationOldProgram([string]$Path, [bool]$Recorded) {
    if ($Path -notmatch '^[A-Za-z]:\\.+\\engines\\moonlight\\moonlight\.exe$' -or
        $Path -match '[\x00-\x1f*?"<>|%]|:.+:' -or [IO.Path]::GetFullPath($Path) -ne $Path) {
        Stop-AnnotationConflict 'owned-rule-conflict' $Path
    }
    $oldRoot = [IO.Path]::GetDirectoryName([IO.Path]::GetDirectoryName([IO.Path]::GetDirectoryName($Path)))
    if (-not $Recorded) {
        if (Test-Path -LiteralPath $oldRoot -PathType Container) {
            foreach ($marker in @('LLRemote.exe','portable.flag','component-tools\ConfigureAnnotation.ps1')) {
                if (-not (Test-Path -LiteralPath ([IO.Path]::Combine($oldRoot,$marker)) -PathType Leaf)) {
                    Stop-AnnotationConflict 'owned-rule-conflict' $Path
                }
            }
        } elseif ([IO.Path]::GetFileName($oldRoot) -notmatch '^LLRemote-Portable-x64-\d+\.\d+\.\d+(-v\d+)?$') {
            Stop-AnnotationConflict 'owned-rule-conflict' $Path
        }
    }
    try {
        $oldProcesses = @(Get-CimInstance -ClassName Win32_Process -Filter "Name='Moonlight.exe' OR Name='LLRemote.exe' OR Name='LLRemote.EngineHost.exe' OR Name='sunshine.exe'" -Property Name,ExecutablePath -ErrorAction Stop)
    } catch { Stop-AnnotationConflict 'owner-unverified' $Path }
    $oldPaths = @($Path, "$oldRoot\LLRemote.exe", "$oldRoot\LLRemote.EngineHost.exe", "$oldRoot\engines\Sunshine\sunshine.exe")
    foreach ($oldProcess in $oldProcesses) {
        if (-not $oldProcess.ExecutablePath) { Stop-AnnotationConflict 'owner-unverified' $Path }
        if (($oldProcess.ExecutablePath -replace '^\\\\\?\\','') -in $oldPaths) {
            Stop-AnnotationConflict 'owner-running' $Path
        }
    }
}

function Get-AnnotationInterfaceGuid($Binding) {
    $adapter = @(Get-NetAdapter -InterfaceIndex $Binding.InterfaceIndex -IncludeHidden -ErrorAction SilentlyContinue |
        Where-Object Name -eq $Binding.InterfaceAlias)
    $id = [guid]::Empty
    if ($adapter.Count -eq 1 -and [guid]::TryParse($adapter[0].InterfaceGuid, [ref]$id) -and $id -ne [guid]::Empty) {
        return $id.ToString('D')
    }
    # Some IP interfaces have no corresponding MSFT_NetAdapter.
    return $null
}

function Test-AnnotationLeaseInterface($State, [string]$Actual, [switch]$Restoring) {
    if (-not $State.interfaceAlias -or $Actual -eq $State.interfaceAlias) { return $true }
    # Once Wintun has gone away NetSecurity may return its GUID instead
    # of the alias. Never use this fallback to validate a new binding.
    if (-not $Restoring -or $State.orphan) { return $false }
    $id = [guid]::Empty
    if (-not [guid]::TryParse($Actual, [ref]$id) -or $id -eq [guid]::Empty) { return $false }
    if ($State.PSObject.Properties['interfaceGuid']) {
        return $id.ToString('D') -eq $State.interfaceGuid
    }
    # v12 saved only the alias. The bundled natpierce SDK's fixed Wintun
    # GUID is documented in the adapter diagnostics. Require the path-bound
    # v12 rule ID as well as all of the normal program/scope checks.
    return $State.interfaceAlias -eq 'natpierce' -and
        $id.ToString('D') -eq '00000622-ffff-ffff-ffe9-76e58c74063e' -and
        $State.ruleName -eq (Get-AnnotationRuleId 'LLRemote-Annotation-TCP' $State.program)
}

# Match the exact allow rule created by ConfigureAnnotation. Older journals
# have the address and port but no interface. Without a journal the caller
# must supply the exact address, interface and port requested for this host.
function Assert-AnnotationLease($Rule, $State, [string]$CurrentProgram, [string]$RuleName, [string]$Group, [switch]$Restoring) {
    $app = $Rule | Get-NetFirewallApplicationFilter
    $path = [string]$app.Program
    if ($Rule.Name -ne $RuleName -or $Rule.DisplayName -ne $RuleName -or $Rule.Group -ne $Group -or
        $Rule.PolicyStoreSourceType -ne 'Local' -or $Rule.Action -ne 'Allow' -or $Rule.Direction -ne 'Inbound' -or
        $Rule.Enabled -ne 'True' -or $Rule.Profile -ne 'Any' -or $Rule.EdgeTraversalPolicy -ne 'Block' -or
        $Rule.Description -or $Rule.Owner -or $Rule.Platform -or $Rule.RemoteDynamicKeywordAddresses -or $Rule.PolicyAppId -or
        $Rule.LocalOnlyMapping -eq 'True' -or $Rule.LooseSourceMapping -eq 'True' -or
        ($app.Package -and $app.Package -ne 'Any') -or $path -ne $State.program) {
        Stop-AnnotationConflict 'owned-rule-conflict' $path
    }
    $ports = $Rule | Get-NetFirewallPortFilter
    $addresses = $Rule | Get-NetFirewallAddressFilter
    $aliases = @(($Rule | Get-NetFirewallInterfaceFilter).InterfaceAlias)
    $security = $Rule | Get-NetFirewallSecurityFilter
    $expectedPort = [int]$State.port
    $ip = $null
    if ($expectedPort -lt 1 -or $expectedPort -gt 65535 -or $ports.Protocol -notin @('TCP','6') -or
        ($ports.DynamicTarget -and $ports.DynamicTarget -ne 'Any') -or
        -not (Test-AnnotationSameSet $ports.LocalPort @([string]$expectedPort)) -or
        -not (Test-AnnotationSameSet $ports.RemotePort @('Any')) -or
        -not (Test-AnnotationSameSet $addresses.RemoteAddress @('Any')) -or
        @($addresses.LocalAddress).Count -ne 1 -or -not [Net.IPAddress]::TryParse([string]$addresses.LocalAddress,[ref]$ip) -or
        $ip.ToString() -ne $State.address -or $aliases.Count -ne 1 -or
        [string]::IsNullOrWhiteSpace($aliases[0]) -or $aliases[0] -in @('Any','*') -or
        ($Rule | Get-NetFirewallServiceFilter).Service -ne 'Any' -or
        -not (Test-AnnotationSameSet ($Rule | Get-NetFirewallInterfaceTypeFilter).InterfaceType @('Any')) -or
        $security.Authentication -ne 'NotRequired' -or $security.Encryption -ne 'NotRequired' -or
        [string]$security.OverrideBlockRules -ne 'False' -or $security.LocalUser -ne 'Any' -or
        $security.RemoteUser -ne 'Any' -or $security.RemoteMachine -ne 'Any') {
        Stop-AnnotationConflict 'owned-rule-conflict' $path
    }
    if (-not (Test-AnnotationLeaseInterface $State $aliases[0] -Restoring:$Restoring)) {
        # With only an alias in the journal we cannot verify a disconnected
        # interface by GUID. Let the host re-read it after the binding returns.
        $actualId = [guid]::Empty
        $unresolved = $Restoring -and -not $State.orphan -and -not $State.interfaceGuid -and
            [guid]::TryParse($aliases[0], [ref]$actualId) -and $actualId -ne [guid]::Empty
        Stop-AnnotationConflict 'owned-rule-conflict' $path -InterfaceUnresolved:$unresolved
    }
    if ($path -ne $CurrentProgram) { Assert-AnnotationOldProgram $path (-not $State.orphan) }
}

function Restore-AnnotationState([string]$StatePath, [string]$JournalPath, [string]$CurrentProgram, [string]$RuleName, [string]$Group) {
    $taskPath = if (Test-Path -LiteralPath $JournalPath) { $JournalPath } else { $StatePath }
    $taskRestored = 0
    if (Test-Path -LiteralPath $taskPath) {
        $taskState = Get-Content -LiteralPath $taskPath -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($taskState.schema -ne 1) { throw 'state-invalid' }
        $taskRecordedProgram = Get-AnnotationProgramPath $taskState.program
        if ($taskState.ruleName -ne $RuleName -and $taskState.ruleName -ne (Get-AnnotationRuleId $RuleName $taskRecordedProgram)) { throw 'state-invalid' }
        $RuleName = $taskState.ruleName
        if ($taskRecordedProgram -ne $CurrentProgram -and $taskState.blocks.Count) {
            Assert-AnnotationOldProgram $taskRecordedProgram (-not $taskState.orphan)
        }
        foreach ($taskChange in @($taskState.blocks)) {
            $taskRule = Get-AnnotationRule $taskChange.name
            if (-not $taskRule) { continue }
            $taskApplication = $taskRule | Get-NetFirewallApplicationFilter
            $taskFilter = $taskRule | Get-NetFirewallPortFilter
            if ($taskApplication.Program -ne $taskRecordedProgram -or $taskRule.Action -ne 'Block' -or $taskRule.Direction -ne 'Inbound' -or $taskRule.Group -or $taskFilter.Protocol -notin @('TCP','6')) { throw 'state-conflict' }
            # Preserve a user's later rule edits. Restore only our exact port edit.
            if ((Test-AnnotationSameSet $taskFilter.LocalPort $taskChange.changedPorts) -and
                (Test-AnnotationSameSet $taskChange.originalPorts @('Any')) -and
                (Test-AnnotationPromptBlock $taskRule $taskApplication $taskFilter ($taskRule | Get-NetFirewallAddressFilter) ($taskRule | Get-NetFirewallInterfaceFilter) ($taskRule | Get-NetFirewallServiceFilter) $taskRecordedProgram $taskChange.changedPorts)) {
                Set-NetFirewallRule -InputObject $taskRule -LocalPort @($taskChange.originalPorts) | Out-Null
                $taskRestored++
            }
        }
        $taskLatest = Get-AnnotationRule $RuleName
        # A copied pre-upgrade journal may refer to a shared legacy ID
        # which has since been acquired by a different installation.
        if ($taskLatest -and ($taskLatest | Get-NetFirewallApplicationFilter).Program -eq $taskRecordedProgram) {
            Assert-AnnotationLease $taskLatest $taskState $CurrentProgram $RuleName $Group -Restoring
            Remove-NetFirewallRule -InputObject $taskLatest | Out-Null
            if (Get-AnnotationRule $RuleName) { throw 'rules-ineffective' }
        }
        foreach ($taskFile in @($StatePath,$JournalPath)) { if (Test-Path -LiteralPath $taskFile) { Remove-Item -LiteralPath $taskFile -Force } }
    }
    return $taskRestored
}
