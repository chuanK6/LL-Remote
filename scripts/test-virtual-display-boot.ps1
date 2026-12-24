param()
$ErrorActionPreference='Stop'
# Compile only the production policy methods. This fixture has no P/Invoke
# declarations and cannot touch an installed device or the display topology.
$source=[IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\component-tools\VirtualDisplayDevice.cs'))
$start=$source.IndexOf('const uint ConfigFlags =')
$end=$source.IndexOf('public static void Remove()',$start)
if($start -lt 0 -or $end -le $start){throw 'boot-policy-methods-missing'}
$methods=$source.Substring($start,$end-$start)
if($methods.Contains('DllImport')){throw 'unexpected-native-boundary'}
$mock=@'
using System;
using System.Runtime.InteropServices;
public static class BootFixture {
    struct DeviceInfo { public uint devInst; }
    [StructLayout(LayoutKind.Sequential)] struct ClassHeader { public uint size, function; }
    [StructLayout(LayoutKind.Sequential)] struct ChangeParameters { public ClassHeader header; public uint change, scope; }
    public static uint Flags;
    public static bool Live, LoseWrite, BadType, Edit, FailEnable, WrongDriver;
    public static int Reads, Writes, Changes, Closed;
    static uint pending;
    static IntPtr OpenOwned(out DeviceInfo info) {
        info = new DeviceInfo {devInst=7};
        return new IntPtr(1);
    }
    static string DriverInf(IntPtr set, ref DeviceInfo info) { return WrongDriver ? "oem2.inf" : "oem1.inf"; }
    static void Check(bool result) { if(!result) throw new Exception("mock-native-failure"); }
    static void SetupDiDestroyDeviceInfoList(IntPtr set) { Closed++; }
    static bool SetupDiGetDeviceRegistryPropertyW(IntPtr set, ref DeviceInfo info, uint key,
        out uint type, byte[] value, uint capacity, out uint required) {
        if (key!=10 || capacity!=4 || info.devInst!=7) throw new Exception("bad-read");
        Reads++;
        if(Edit && Reads==2) Flags|=0x80;
        type=BadType ? 1u : 4u; required=4;
        BitConverter.GetBytes(Flags).CopyTo(value,0);
        return true;
    }
    static bool SetupDiSetDeviceRegistryPropertyW(IntPtr set, ref DeviceInfo info, uint key, byte[] value, uint size) {
        if(key!=10 || size!=4 || info.devInst!=7) throw new Exception("bad-write");
        Writes++;
        if(!LoseWrite) Flags=BitConverter.ToUInt32(value,0);
        return true;
    }
    static bool SetupDiSetClassInstallParamsW(IntPtr set,ref DeviceInfo info,ref ChangeParameters p,uint size) {
        pending=p.change;
        return p.scope==1 && p.header.function==0x12;
    }
    static bool SetupDiCallClassInstaller(uint action,IntPtr set,ref DeviceInfo info) {
        Changes++;
        Live=pending==1;
        if(Live) Flags&=~1u;
        return !FailEnable;
    }
    static uint CM_Disable_DevNode(uint device,uint flags) {
        if(device!=7 || flags!=12) throw new Exception("bad-stop");
        Live=false; Flags|=1; Changes++; return 0;
    }
    static uint CM_Get_DevNode_Status(out uint status,out uint problem,uint device,uint flags) {
        status=Live ? 8u : 0u; problem=Live ? 0u : 22u; return 0;
    }
    public static void Reset() {
        Flags=0x420; Live=LoseWrite=BadType=Edit=FailEnable=WrongDriver=false;
        Reads=Writes=Changes=Closed=0;
    }
'@
Add-Type -TypeDefinition ($mock+[Environment]::NewLine+$methods+'}')
$script:passed=0
function Assert-BootPolicy([bool]$Condition,[string]$Label) {
    if(-not $Condition){throw "Boot policy failed: $Label"}
    $script:passed++
}
[BootFixture]::Reset()
[BootFixture]::Live=$true
[BootFixture]::PrepareBootPolicy('oem1.inf',$false)
Assert-BootPolicy ([BootFixture]::Live -and [BootFixture]::Changes -eq 0) 'preserve current output'
Assert-BootPolicy ([BootFixture]::Flags -eq 0x421 -and [BootFixture]::Writes -eq 1) 'only disable bit added'
[BootFixture]::PrepareBootPolicy('oem1.inf',$false)
Assert-BootPolicy ([BootFixture]::Writes -eq 1) 'already guarded is read-only'
[BootFixture]::Live=$false
[BootFixture]::PrepareBootPolicy('oem1.inf',$true)
Assert-BootPolicy ([BootFixture]::Live -and [BootFixture]::Flags -eq 0x421) 'enable clears bit then policy re-arms'
[BootFixture]::Disable()
Assert-BootPolicy (-not [BootFixture]::Live -and [BootFixture]::Flags -eq 0x421) 'persistent live stop'
foreach($case in @('BadType','LoseWrite','Edit','WrongDriver','FailEnable')) {
    [BootFixture]::Reset()
    [BootFixture]::$case=$true
    $failed=$false
    try {[BootFixture]::PrepareBootPolicy('oem1.inf',($case -eq 'FailEnable'))}
    catch {$failed=$_.Exception.GetBaseException().Message -in @('boot-policy-unconfirmed','boot-policy-changed','device-driver-mismatch','mock-native-failure')}
    Assert-BootPolicy ($failed -and [BootFixture]::Closed -eq 1) "$case refused and closed"
    if($case -eq 'FailEnable'){Assert-BootPolicy ([BootFixture]::Flags -eq 0x421) 'guard partial start'}
    elseif($case -ne 'LoseWrite'){Assert-BootPolicy ([BootFixture]::Writes -eq 0) "$case avoids write"}
}
@{passed=$script:passed;productionPolicy=$true;mocked='SetupAPI and configuration manager';systemChanged=$false} | ConvertTo-Json -Compress
