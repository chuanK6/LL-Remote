param(
    [switch]$Apply,
    [string]$ResourceRoot
)
# Source-only developer validation. The LL application uses its integrated
# virtual-display toggle and never presents this script as an installation UI.
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
if([string]::IsNullOrEmpty($ResourceRoot)){ $ResourceRoot=[IO.Path]::GetDirectoryName($PSScriptRoot) }
if($ResourceRoot.StartsWith('\\?\')){ $ResourceRoot=$ResourceRoot.Substring(4) }
$ResourceRoot=[IO.Path]::GetFullPath($ResourceRoot)
$helper=[IO.Path]::Combine($ResourceRoot,'component-tools','ConfigureVirtualDisplay.ps1')

function InvokeHelper([hashtable]$Request){
    $Request.resourceRoot=$ResourceRoot
    if($Apply){
        $diagnosticRoot=[IO.Path]::Combine($ResourceRoot,'.work','virtual-display-evaluation','native-install-probe')
        [IO.Directory]::CreateDirectory($diagnosticRoot) | Out-Null
        $Request.dataRoot=$diagnosticRoot
    }
    $start=New-Object Diagnostics.ProcessStartInfo
    $start.FileName=[IO.Path]::Combine($env:windir,'System32','WindowsPowerShell','v1.0','powershell.exe')
    $start.Arguments='-NoProfile -ExecutionPolicy Bypass -File "'+$helper+'"'
    $start.UseShellExecute=$false
    $start.CreateNoWindow=$true
    $start.RedirectStandardInput=$true
    $start.RedirectStandardOutput=$true
    $start.RedirectStandardError=$true
    $start.StandardOutputEncoding=New-Object Text.UTF8Encoding($false)
    $process=New-Object Diagnostics.Process
    $process.StartInfo=$start
    $process.Start() | Out-Null
    $process.StandardInput.Write(($Request | ConvertTo-Json -Depth 16 -Compress))
    $process.StandardInput.Close()
    $outputTask=$process.StandardOutput.ReadToEndAsync()
    $errorTask=$process.StandardError.ReadToEndAsync()
    if(-not $process.WaitForExit(60000)){ $process.Kill(); throw 'helper-timeout' }
    $output=$outputTask.Result
    $errors=$errorTask.Result
    $process.Dispose()
    if(-not [string]::IsNullOrWhiteSpace($errors)){ throw 'helper-stderr' }
    $response=$output | ConvertFrom-Json
    if($Apply -and $Request.operation -eq 'install'){ [IO.File]::WriteAllText([IO.Path]::Combine($diagnosticRoot,'installation-report.json'),($response | ConvertTo-Json -Depth 16),(New-Object Text.UTF8Encoding($false))) }
    if(-not $response.ok){ throw [string]$response.code }
    return $response.data
}

$plan=InvokeHelper @{operation='plan'}
if(-not $Apply){ @{scope='Read-only package and environment plan';plan=$plan;systemChanged=$false} | ConvertTo-Json -Depth 8; exit }
if(-not $plan.administrator){ throw 'administrator-required: Run this optional validation from an elevated PowerShell. No UAC request or installation was started.' }
if($plan.conflictingVdd -or $plan.registryConflict -or -not $plan.physicalLayoutAvailable){ throw 'environment-conflict: The existing virtual display/configuration or missing physical output must be resolved before this isolated validation.' }
$before=InvokeHelper @{operation='status'}
if($before.driverInstalled -or $before.recoveryPending){ throw 'existing-driver-or-recovery: This validation will not adopt or uninstall an existing installation.' }

$original=(InvokeHelper @{operation='capture'}).layout
$applied=$null
$attempted=$false
$installed=$false
$restored=$false
try {
    $attempted=$true
    InvokeHelper @{operation='install'} | Out-Null
    $installed=$true
    InvokeHelper @{operation='enable'} | Out-Null
    $modes=@(@{width=1920;height=1080;refreshRate=60},@{width=1920;height=1080;refreshRate=30},@{width=2560;height=1440;refreshRate=60},@{width=2560;height=1440;refreshRate=30})
    foreach($mode in $modes){
        $mode.operation='activate'
        $activated=InvokeHelper $mode
        $applied=$activated.layout
    }
    $result=InvokeHelper @{operation='restore';originalLayout=$original;appliedLayout=$applied;explicitRestore=$false}
    if(-not $result.restored){ throw 'display-restore-pending' }
    $restored=$true
}
finally {
    if($attempted){
        $status=InvokeHelper @{operation='status'}
        if($status.driverManaged -and $status.deviceEnabled){
            if(-not $restored){
                $result=InvokeHelper @{operation='restore';originalLayout=$original;appliedLayout=$applied;explicitRestore=$true}
                if(-not $result.restored){ throw 'display-restore-pending: The working virtual output was preserved. Restore the physical display, then use the application recovery control.' }
            }
            InvokeHelper @{operation='disable'} | Out-Null
        }
        if($installed){ InvokeHelper @{operation='remove';explicitRestore=$true} | Out-Null }
        elseif($status.recoveryPending){ InvokeHelper @{operation='recover';explicitRestore=$true} | Out-Null }
    }
}
$after=InvokeHelper @{operation='status'}
if($after.driverInstalled -or $after.recoveryPending){ throw 'driver-restore-pending' }
@{scope='Optional administrator-only native driver and topology validation';version=$plan.version;install=$true;enable=$true;advertisedModesPassed=4;activate1080p60=$true;originalDisplayLayoutRestored=$restored;ownedDriverRemoved=$true;blackScreenAcceptanceTested=$false} | ConvertTo-Json -Depth 8
