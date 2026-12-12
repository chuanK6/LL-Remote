using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;

namespace LLRemote
{
    public sealed class VirtualDisplayNativeDevice
    {
        public string instanceId;
        public string driverInf;
        public bool enabled;
        public bool present;
    }

    public sealed class VirtualDisplayStageResult
    {
        public string publishedInf;
        public bool created;
    }

    public static class VirtualDisplayDevice
    {
        public const string ExpectedInstance = @"ROOT\LLREMOTE_VIRTUALDISPLAY\0000";
        static readonly Guid DisplayClass = new Guid("4d36e968-e325-11ce-bfc1-08002be10318");
        static readonly Guid MonitorClass = new Guid("4d36e96e-e325-11ce-bfc1-08002be10318");
        static readonly IntPtr InvalidHandle = new IntPtr(-1);

        [StructLayout(LayoutKind.Sequential)]
        struct DeviceInfo { public uint size; public Guid classGuid; public uint devInst; public IntPtr reserved; }
        [StructLayout(LayoutKind.Sequential)]
        struct ClassHeader { public uint size; public uint function; }
        [StructLayout(LayoutKind.Sequential)]
        struct ChangeParameters { public ClassHeader header; public uint change; public uint scope; public uint profile; }
        [StructLayout(LayoutKind.Sequential)]
        struct RemoveParameters { public ClassHeader header; public uint scope; public uint profile; }
        [StructLayout(LayoutKind.Sequential)]
        struct PropertyKey { public Guid format; public uint id; }

        [DllImport("setupapi.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern IntPtr SetupDiGetClassDevsW(ref Guid classGuid, string enumerator, IntPtr parent, uint flags);
        [DllImport("setupapi.dll", SetLastError=true)]
        static extern bool SetupDiDestroyDeviceInfoList(IntPtr devices);
        [DllImport("setupapi.dll", SetLastError=true)]
        static extern bool SetupDiEnumDeviceInfo(IntPtr devices, uint index, ref DeviceInfo info);
        [DllImport("setupapi.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern bool SetupDiGetDeviceInstanceIdW(IntPtr devices, ref DeviceInfo info, StringBuilder value, uint capacity, out uint required);
        [DllImport("setupapi.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern bool SetupDiGetDeviceRegistryPropertyW(IntPtr devices, ref DeviceInfo info, uint property, out uint type, byte[] value, uint capacity, out uint required);
        [DllImport("setupapi.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern bool SetupDiGetDevicePropertyW(IntPtr devices, ref DeviceInfo info, ref PropertyKey property, out uint type, byte[] value, uint capacity, out uint required, uint flags);
        [DllImport("setupapi.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern bool SetupDiOpenDeviceInfoW(IntPtr devices, string instance, IntPtr parent, uint flags, ref DeviceInfo info);
        [DllImport("setupapi.dll", SetLastError=true)]
        static extern IntPtr SetupDiCreateDeviceInfoList(ref Guid classGuid, IntPtr parent);
        [DllImport("setupapi.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern bool SetupDiCreateDeviceInfoW(IntPtr devices, string name, ref Guid classGuid, string description, IntPtr parent, uint flags, ref DeviceInfo info);
        [DllImport("setupapi.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern bool SetupDiSetDeviceRegistryPropertyW(IntPtr devices, ref DeviceInfo info, uint property, byte[] value, uint size);
        [DllImport("setupapi.dll", SetLastError=true)]
        static extern bool SetupDiCallClassInstaller(uint function, IntPtr devices, ref DeviceInfo info);
        [DllImport("setupapi.dll", SetLastError=true)]
        static extern bool SetupDiSetClassInstallParamsW(IntPtr devices, ref DeviceInfo info, ref ChangeParameters parameters, uint size);
        [DllImport("setupapi.dll", SetLastError=true, EntryPoint="SetupDiSetClassInstallParamsW")]
        static extern bool SetRemoveParameters(IntPtr devices, ref DeviceInfo info, ref RemoveParameters parameters, uint size);
        [DllImport("setupapi.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern bool SetupCopyOEMInfW(string source, string media, uint mediaType, uint style, StringBuilder destination, uint capacity, out uint required, IntPtr component);
        [DllImport("setupapi.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern bool SetupUninstallOEMInfW(string publishedInf, uint flags, IntPtr reserved);
        [DllImport("newdev.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern bool DiInstallDevice(IntPtr parent, IntPtr devices, ref DeviceInfo info, IntPtr driver, uint flags, out bool reboot);
        [DllImport("cfgmgr32.dll")]
        static extern uint CM_Get_DevNode_Status(out uint status, out uint problem, uint device, uint flags);
        [DllImport("cfgmgr32.dll")]
        static extern uint CM_Get_Parent(out uint parent, uint device, uint flags);
        [DllImport("cfgmgr32.dll", CharSet=CharSet.Unicode)]
        static extern uint CM_Get_Device_IDW(uint device, StringBuilder value, uint capacity, uint flags);
        [DllImport("wintrust.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern IntPtr CryptCATOpen(string file, uint flags, IntPtr provider, uint version, uint encoding);
        [DllImport("wintrust.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern IntPtr CryptCATGetMemberInfo(IntPtr catalog, string tag);
        [DllImport("wintrust.dll")]
        static extern bool CryptCATClose(IntPtr catalog);
        [DllImport("wintrust.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern bool CryptCATAdminAcquireContext2(out IntPtr context, IntPtr subsystem, string algorithm, IntPtr policy, uint flags);
        [DllImport("wintrust.dll", SetLastError=true)]
        static extern bool CryptCATAdminCalcHashFromFileHandle2(IntPtr context, IntPtr file, ref uint size, byte[] hash, uint flags);
        [DllImport("wintrust.dll", SetLastError=true)]
        static extern bool CryptCATAdminReleaseContext(IntPtr context, uint flags);

        static DeviceInfo Info() { DeviceInfo result = new DeviceInfo(); result.size=(uint)Marshal.SizeOf(typeof(DeviceInfo)); return result; }
        static void Check(bool result) { if (!result) throw new Win32Exception(Marshal.GetLastWin32Error()); }
        static string Instance(IntPtr devices, ref DeviceInfo info)
        {
            StringBuilder value=new StringBuilder(1024); uint required;
            Check(SetupDiGetDeviceInstanceIdW(devices, ref info, value, (uint)value.Capacity, out required));
            return value.ToString();
        }
        static string RegistryString(IntPtr devices, ref DeviceInfo info, uint property)
        {
            byte[] bytes=new byte[8192]; uint type, required;
            if (!SetupDiGetDeviceRegistryPropertyW(devices, ref info, property, out type, bytes, (uint)bytes.Length, out required)) return null;
            return Encoding.Unicode.GetString(bytes,0,(int)required).TrimEnd('\0');
        }
        static bool IsVdd(IntPtr devices, ref DeviceInfo info)
        {
            if (info.classGuid!=DisplayClass) return false;
            string ids=RegistryString(devices,ref info,1);
            if (ids==null) return false;
            foreach(string id in ids.Split('\0'))
                if (String.Equals(id,@"Root\MttVDD",StringComparison.OrdinalIgnoreCase) || String.Equals(id,"MttVDD",StringComparison.OrdinalIgnoreCase)) return true;
            return false;
        }
        static string DriverInf(IntPtr devices, ref DeviceInfo info)
        {
            PropertyKey key=new PropertyKey(); key.format=new Guid("a8b865dd-2e3d-4094-ad97-e593a70c75d6"); key.id=5;
            byte[] bytes=new byte[2048]; uint type,required;
            if (!SetupDiGetDevicePropertyW(devices,ref info,ref key,out type,bytes,(uint)bytes.Length,out required,0)) return null;
            return Encoding.Unicode.GetString(bytes,0,(int)required).TrimEnd('\0');
        }
        public static VirtualDisplayNativeDevice[] Enumerate()
        {
            Guid guid=DisplayClass; IntPtr devices=SetupDiGetClassDevsW(ref guid,null,IntPtr.Zero,0);
            if(devices==InvalidHandle) throw new Win32Exception(Marshal.GetLastWin32Error());
            try
            {
                List<VirtualDisplayNativeDevice> result=new List<VirtualDisplayNativeDevice>();
                for(uint index=0;;index++)
                {
                    DeviceInfo info=Info();
                    if(!SetupDiEnumDeviceInfo(devices,index,ref info))
                    {
                        int error=Marshal.GetLastWin32Error(); if(error==259) break; throw new Win32Exception(error);
                    }
                    if(!IsVdd(devices,ref info)) continue;
                    uint status,problem; uint code=CM_Get_DevNode_Status(out status,out problem,info.devInst,0);
                    VirtualDisplayNativeDevice device=new VirtualDisplayNativeDevice();
                    device.instanceId=Instance(devices,ref info); device.driverInf=DriverInf(devices,ref info);
                    device.present=(code==0); device.enabled=(code==0 && problem!=22 && (status&8)!=0);
                    result.Add(device);
                }
                return result.ToArray();
            }
            finally { SetupDiDestroyDeviceInfoList(devices); }
        }
        static IntPtr OpenOwned(out DeviceInfo info)
        {
            Guid guid=DisplayClass; IntPtr devices=SetupDiCreateDeviceInfoList(ref guid,IntPtr.Zero);
            if(devices==InvalidHandle) throw new Win32Exception(Marshal.GetLastWin32Error());
            info=Info();
            try
            {
                Check(SetupDiOpenDeviceInfoW(devices,ExpectedInstance,IntPtr.Zero,0,ref info));
                if(!IsVdd(devices,ref info) || !String.Equals(Instance(devices,ref info),ExpectedInstance,StringComparison.OrdinalIgnoreCase))
                    throw new InvalidOperationException("device-identity-mismatch");
                return devices;
            }
            catch { SetupDiDestroyDeviceInfoList(devices); throw; }
        }
        public static VirtualDisplayStageResult Stage(string inf)
        {
            StringBuilder destination=new StringBuilder(32768); uint required;
            bool success=SetupCopyOEMInfW(Path.GetFullPath(inf),Path.GetDirectoryName(Path.GetFullPath(inf)),1,8,destination,(uint)destination.Capacity,out required,IntPtr.Zero);
            int error=Marshal.GetLastWin32Error();
            if(!success && error!=80 && error!=183) throw new Win32Exception(error);
            string name=Path.GetFileName(destination.ToString());
            if(String.IsNullOrEmpty(name) || !System.Text.RegularExpressions.Regex.IsMatch(name,@"^oem[0-9]+\.inf$",System.Text.RegularExpressions.RegexOptions.IgnoreCase))
                throw new InvalidOperationException("published-inf-unresolved");
            VirtualDisplayStageResult result=new VirtualDisplayStageResult(); result.publishedInf=name; result.created=success;
            return result;
        }
        public static void Register()
        {
            if(Enumerate().Length!=0) throw new InvalidOperationException("foreign-driver-present");
            Guid guid=DisplayClass; IntPtr devices=SetupDiCreateDeviceInfoList(ref guid,IntPtr.Zero);
            if(devices==InvalidHandle) throw new Win32Exception(Marshal.GetLastWin32Error());
            try
            {
                DeviceInfo info=Info();
                Check(SetupDiCreateDeviceInfoW(devices,ExpectedInstance,ref guid,"LLRemote Virtual Display",IntPtr.Zero,0,ref info));
                byte[] hardware=Encoding.Unicode.GetBytes("Root\\MttVDD\0\0");
                Check(SetupDiSetDeviceRegistryPropertyW(devices,ref info,1,hardware,(uint)hardware.Length));
                Check(SetupDiCallClassInstaller(0x19,devices,ref info));
                if(!String.Equals(Instance(devices,ref info),ExpectedInstance,StringComparison.OrdinalIgnoreCase)) throw new InvalidOperationException("device-instance-mismatch");
            }
            finally { SetupDiDestroyDeviceInfoList(devices); }
        }
        public static bool Install()
        {
            DeviceInfo info; IntPtr devices=OpenOwned(out info);
            try { bool reboot; Check(DiInstallDevice(IntPtr.Zero,devices,ref info,IntPtr.Zero,2,out reboot)); return reboot; }
            finally { SetupDiDestroyDeviceInfoList(devices); }
        }
        static void Change(uint change)
        {
            DeviceInfo info; IntPtr devices=OpenOwned(out info);
            try
            {
                ChangeParameters parameters=new ChangeParameters(); parameters.header.size=(uint)Marshal.SizeOf(typeof(ClassHeader));
                parameters.header.function=0x12; parameters.change=change; parameters.scope=1;
                Check(SetupDiSetClassInstallParamsW(devices,ref info,ref parameters,(uint)Marshal.SizeOf(typeof(ChangeParameters))));
                Check(SetupDiCallClassInstaller(0x12,devices,ref info));
            }
            finally { SetupDiDestroyDeviceInfoList(devices); }
        }
        public static void Enable() { Change(1); }
        public static void Disable() { Change(2); }
        public static void Remove()
        {
            DeviceInfo info; IntPtr devices=OpenOwned(out info);
            try
            {
                RemoveParameters parameters=new RemoveParameters(); parameters.header.size=(uint)Marshal.SizeOf(typeof(ClassHeader));
                parameters.header.function=5; parameters.scope=1;
                Check(SetRemoveParameters(devices,ref info,ref parameters,(uint)Marshal.SizeOf(typeof(RemoveParameters))));
                Check(SetupDiCallClassInstaller(5,devices,ref info));
            }
            finally { SetupDiDestroyDeviceInfoList(devices); }
        }
        public static void Unstage(string publishedInf)
        {
            if(!System.Text.RegularExpressions.Regex.IsMatch(publishedInf,@"^oem[0-9]+\.inf$",System.Text.RegularExpressions.RegexOptions.IgnoreCase)) throw new InvalidOperationException("invalid-published-inf");
            // No force flag: Windows refuses deletion when another device still references this package.
            Check(SetupUninstallOEMInfW(publishedInf,0,IntPtr.Zero));
        }
        public static string FindMonitor()
        {
            Guid guid=MonitorClass; IntPtr devices=SetupDiGetClassDevsW(ref guid,null,IntPtr.Zero,2);
            if(devices==InvalidHandle) throw new Win32Exception(Marshal.GetLastWin32Error());
            try
            {
                List<string> matches=new List<string>();
                for(uint index=0;;index++)
                {
                    DeviceInfo info=Info();
                    if(!SetupDiEnumDeviceInfo(devices,index,ref info)) { int error=Marshal.GetLastWin32Error(); if(error==259) break; throw new Win32Exception(error); }
                    uint ancestor=info.devInst;
                    for(int depth=0;depth<32;depth++)
                    {
                        uint parent; if(CM_Get_Parent(out parent,ancestor,0)!=0) break; ancestor=parent;
                        StringBuilder id=new StringBuilder(1024); if(CM_Get_Device_IDW(ancestor,id,(uint)id.Capacity,0)!=0) break;
                        if(String.Equals(id.ToString(),ExpectedInstance,StringComparison.OrdinalIgnoreCase))
                        {
                            string monitor=Instance(devices,ref info);
                            if(!monitor.StartsWith(@"DISPLAY\",StringComparison.OrdinalIgnoreCase)) throw new InvalidOperationException("monitor-identity-unavailable");
                            matches.Add(monitor); break;
                        }
                    }
                }
                if(matches.Count>1) throw new InvalidOperationException("monitor-identity-ambiguous");
                return matches.Count==1 ? matches[0] : null;
            }
            finally { SetupDiDestroyDeviceInfoList(devices); }
        }
        public static void VerifyCatalogMember(string catalog,string member)
        {
            IntPtr handle=CryptCATOpen(Path.GetFullPath(catalog),4,IntPtr.Zero,0,0);
            if(handle==InvalidHandle) throw new Win32Exception(Marshal.GetLastWin32Error());
            try
            {
                foreach(string algorithm in new string[]{"SHA1","SHA256"})
                {
                    IntPtr context;
                    if(!CryptCATAdminAcquireContext2(out context,IntPtr.Zero,algorithm,IntPtr.Zero,0)) continue;
                    try
                    {
                        using(FileStream file=new FileStream(member,FileMode.Open,FileAccess.Read,FileShare.Read))
                        {
                            uint size=0;
                            Check(CryptCATAdminCalcHashFromFileHandle2(context,file.SafeFileHandle.DangerousGetHandle(),ref size,null,0));
                            byte[] hash=new byte[size];
                            Check(CryptCATAdminCalcHashFromFileHandle2(context,file.SafeFileHandle.DangerousGetHandle(),ref size,hash,0));
                            if(CryptCATGetMemberInfo(handle,BitConverter.ToString(hash).Replace("-",""))!=IntPtr.Zero) return;
                        }
                    }
                    finally { CryptCATAdminReleaseContext(context,0); }
                }
                throw new InvalidOperationException("catalog-member-invalid");
            }
            finally { CryptCATClose(handle); }
        }
    }
}
