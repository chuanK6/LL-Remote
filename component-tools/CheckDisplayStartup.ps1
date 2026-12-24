# Read-only diagnostic for the affected host. Run before opening LL after
# reboot. Do not expose user SIDs, command lines, paths or monitor serials.
param()
$ErrorActionPreference='Stop'
$report=[ordered]@{
    fastStartupSetting=$null; recentBoots=$null
    logonTask='unknown'; legacyRun=$null; llRunning=$null
    localSession=$null; machineRestorePending=$null; originalPaths=$null
    localMatchesMachine=$null; monitorMatches=$null; originalMatches=$null; appliedMatches=$null
    currentLayout=$null; modeChanged=$null
    lastDisplayEvents=$null
    compatibleAdapters=$null; llAdapterPresent=$null; llDeviceEnabled=$null
    llProblemCode=$null; disabledOnBoot=$null
    activePaths=$null; llOutputActive=$null; llOnlyOutput=$null
}
try {
    $key=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Control\Session Manager\Power')
    try {
        $setting=$key.GetValue('HiberbootEnabled')
        if($null -ne $setting){$report.fastStartupSetting=($setting -eq 1)}
    } finally {if($key){$key.Close()}}
} catch {}
try {
    $report.recentBoots=@(Get-WinEvent -FilterHashtable @{LogName='System';ProviderName='Microsoft-Windows-Kernel-Boot';Id=27} -MaxEvents 3 |
        ForEach-Object {
            $kind=([xml]$_.ToXml()).SelectSingleNode("//*[local-name()='Data' and @Name='BootType']")
            if($kind){[ordered]@{time=$_.TimeCreated.ToString('s');type=[int]$kind.InnerText}}
        })
} catch {}
try {
    $state=[IO.Path]::Combine($env:ProgramData,'LLRemote','VirtualDisplayDriver','state.json')
    $record=[IO.File]::ReadAllText($state) | ConvertFrom-Json
    if($record.schema -eq 1 -and $record.deviceInstance -eq 'ROOT\LLREMOTE_VIRTUALDISPLAY\0000') {
        $report.machineRestorePending=$record.originalRestoreDeferred -eq $true
        if($record.originalInstallLayout){$report.originalPaths=[int]($record.originalInstallLayout | ConvertFrom-Json).pathCount}
    }
} catch {}
try {
    $data=Join-Path (Split-Path -Parent $PSScriptRoot) 'Data'
    if(Test-Path -LiteralPath $data) {
        $report.localSession=Test-Path -LiteralPath (Join-Path $data 'virtual-display-session.json') -PathType Leaf
        if($report.localSession -and $report.machineRestorePending) {
            try {
                $journal=[IO.File]::ReadAllText((Join-Path $data 'virtual-display-session.json')) | ConvertFrom-Json
                $report.monitorMatches=[bool]$journal.monitorInstance -and $journal.monitorInstance -eq $record.monitorInstance
                $report.originalMatches=[bool]$journal.originalLayout -and $journal.originalLayout -ceq $record.originalInstallLayout
                $report.appliedMatches=[bool]$journal.appliedLayout -and $journal.appliedLayout -ceq $record.appliedInstallLayout
                $report.localMatchesMachine=$journal.deviceInstance -eq $record.deviceInstance -and
                    $report.monitorMatches -and $report.originalMatches -and $report.appliedMatches
            } catch {}
        }
        $log=Get-ChildItem -LiteralPath (Join-Path $data 'logs') -Filter 'llremote.log.*' -File |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if($log) {
            # Emit only fixed event labels and enumerated states, never a raw line.
            $report.lastDisplayEvents=@(Get-Content -LiteralPath $log.FullName -Encoding utf8 -Tail 1500 |
                ForEach-Object {
                    if($_ -cmatch 'Virtual display (device inventory|startup return|boot layout recovery|disabled after restart|native operation failed|preparation failed|preflight|activated|capture unavailable|Sunshine preparation|return check|session handoff|stale journal archived|current desktop confirmed)') {
                        $event=$Matches[1]
                        $fields=[regex]::Matches($_,'\b(?:(?:empty|apply_failed|restored|only_if_empty|starting|asleep|boot_disabled|paths|capture|action|external|running|adaptive|conflict|local|explicit|deferred|disabled)=(?:true|false|None|Some\((?:true|false|\d{1,3})\)|Physical|Virtual|Retry|Wait|Wake|Protected)|layout="?(?:virtual|physical|beside|current|mixed|empty|conflict|unverified|record-mismatch|monitor-mismatch)"?)')
                        ($event+' '+(($fields | ForEach-Object {$_.Value}) -join ' ')).Trim()
                    }
                } | Select-Object -Last 12)
        }
    }
} catch {}
try {
    $name="LLRemote-$([Security.Principal.WindowsIdentity]::GetCurrent().User.Value)"
    $scheduler=New-Object -ComObject 'Schedule.Service'
    $scheduler.Connect()
    $root=$scheduler.GetFolder('\')
    try {
        $task=$root.GetTask($name)
        $actions=$task.Definition.Actions
        if($actions.Count -eq 1 -and $actions.Item(1).Type -eq 0 -and
            [IO.Path]::GetFileName($actions.Item(1).Path) -eq 'LLRemote.exe' -and
            $actions.Item(1).Arguments -eq '--background') {
            $report.logonTask=if($task.Enabled){'enabled'}else{'disabled'}
        } else {$report.logonTask='different-action'}
    } catch {
        if($_.Exception.HResult -eq -2147024894){$report.logonTask='absent'}
    }
} catch {}
try {
    $key=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Run')
    try {$report.legacyRun=($null -ne $key -and $null -ne $key.GetValue('LLRemote'))}
    finally {if($key){$key.Close()}}
} catch {}
try {$report.llRunning=@(Get-Process -Name LLRemote -ErrorAction SilentlyContinue).Count -gt 0} catch {}
try {
    Add-Type -TypeDefinition ([IO.File]::ReadAllText((Join-Path $PSScriptRoot 'VirtualDisplayDevice.cs')))
    $all=@([LLRemote.VirtualDisplayDevice]::Enumerate())
    $report.compatibleAdapters=$all.Count
    $owned=@($all | Where-Object {$_.instanceId -eq [LLRemote.VirtualDisplayDevice]::ExpectedInstance})
    $report.llAdapterPresent=$owned.Count -gt 0
    if($owned.Count -eq 1) {
        $report.disabledOnBoot=$owned[0].bootDisabled
        if($owned[0].configurationResult -eq 0) {
            $report.llDeviceEnabled=$owned[0].enabled
            $report.llProblemCode=$owned[0].problemCode
        }
    }
} catch {}
try {
    Add-Type -TypeDefinition ([IO.File]::ReadAllText((Join-Path $PSScriptRoot 'VirtualDisplayTopology.cs'))) -ReferencedAssemblies 'System.Web.Extensions','System.Core'
    $report.activePaths=([LLRemote.VirtualDisplayTopology]::Capture() | ConvertFrom-Json).pathCount
    $monitor=[LLRemote.VirtualDisplayDevice]::FindMonitor()
    if($monitor) {
        $report.llOutputActive=[bool][LLRemote.VirtualDisplayTopology]::GetOutput($monitor)
        $report.llOnlyOutput=[bool][LLRemote.VirtualDisplayTopology]::SoleOwnedOutput($monitor)
    } elseif($report.llDeviceEnabled -eq $false -or $report.llAdapterPresent -eq $false) {
        $report.llOutputActive=$false
        $report.llOnlyOutput=$false
    }
    if($report.machineRestorePending -and $record.monitorInstance -and $record.originalInstallLayout) {
        $live=[LLRemote.VirtualDisplayTopology]::InspectSession($record.originalInstallLayout,$record.monitorInstance) | ConvertFrom-Json
        $report.currentLayout=$live.kind
        if($live.kind -eq 'virtual' -and $record.appliedInstallLayout) {
            $report.modeChanged=-not [LLRemote.VirtualDisplayTopology]::MatchesCurrent($record.appliedInstallLayout)
        } elseif($live.kind -eq 'physical') {
            $report.modeChanged=-not [LLRemote.VirtualDisplayTopology]::MatchesCurrent($record.originalInstallLayout)
        }
    }
} catch {}
$report | ConvertTo-Json -Depth 4
