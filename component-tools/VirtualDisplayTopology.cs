using System;
using System.Collections.Generic;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Web.Script.Serialization;

namespace LLRemote
{
    // No persisted Windows display database is changed. The Rust journal owns
    // the original/applied snapshots; this helper only changes a live topology.
    public static class VirtualDisplayTopology
    {
        private const uint QdcAllPaths = 1, QdcActivePaths = 2;
        private const uint PathActive = 1, InvalidMode = 0xffffffff;
        private const uint SdcUseSupplied = 0x20, SdcValidate = 0x40,
            SdcApply = 0x80, SdcAllowChanges = 0x400;
        private const int MaxPaths = 64, MaxModes = 256, MaxSnapshot = 131072;
        // QDC_ALL_PATHS includes many supported source/target combinations on
        // hybrid GPUs. These arrays are transient candidates, never journalled.
        private const uint MaxCandidatePaths = 4096, MaxCandidateModes = 8192;

        [StructLayout(LayoutKind.Sequential)]
        private struct Luid { public uint Low; public int High; }
        [StructLayout(LayoutKind.Sequential)]
        private struct Rational { public uint Numerator, Denominator; }
        [StructLayout(LayoutKind.Sequential)]
        private struct Point { public int X, Y; }
        [StructLayout(LayoutKind.Sequential)]
        private struct Size { public uint Width, Height; }
        [StructLayout(LayoutKind.Sequential)]
        private struct SourceMode { public uint Width, Height, PixelFormat; public Point Position; }
        [StructLayout(LayoutKind.Sequential)]
        private struct VideoSignal
        {
            public ulong PixelRate;
            public Rational HSync, VSync;
            public Size Active, Total;
            public uint Additional, ScanLine;
        }
        [StructLayout(LayoutKind.Explicit, Size = 48)]
        private struct ModeUnion
        {
            [FieldOffset(0)] public SourceMode Source;
            [FieldOffset(0)] public VideoSignal Target;
        }
        [StructLayout(LayoutKind.Sequential)]
        private struct Mode { public uint Type, Id; public Luid Adapter; public ModeUnion Info; }
        [StructLayout(LayoutKind.Sequential)]
        private struct PathSource { public Luid Adapter; public uint Id, ModeIndex, Status; }
        [StructLayout(LayoutKind.Sequential)]
        private struct PathTarget
        {
            public Luid Adapter;
            public uint Id, ModeIndex, Technology, Rotation, Scaling;
            public Rational Refresh;
            public uint ScanLine;
            [MarshalAs(UnmanagedType.Bool)] public bool Available;
            public uint Status;
        }
        [StructLayout(LayoutKind.Sequential)]
        private struct DisplayPath { public PathSource Source; public PathTarget Target; public uint Flags; }
        [StructLayout(LayoutKind.Sequential)]
        private struct DeviceHeader { public uint Type, Size; public Luid Adapter; public uint Id; }
        [StructLayout(LayoutKind.Sequential)]
        private struct DpiGet { public DeviceHeader Header; public int Minimum, Current, Maximum; }
        [StructLayout(LayoutKind.Sequential)]
        private struct DpiSet { public DeviceHeader Header; public int Relative; }
        private static readonly int[] ScaleSteps = {100,125,150,175,200,225,250,300,350,400,450,500};
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct TargetName
        {
            public DeviceHeader Header;
            public uint Flags, Technology;
            public ushort EdidManufacturer, EdidProduct;
            public uint Connector;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string FriendlyName;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string DevicePath;
        }
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct SourceName
        {
            public DeviceHeader Header;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string GdiName;
        }
        [StructLayout(LayoutKind.Sequential)]
        private struct Rect { public int Left, Top, Right, Bottom; }
        [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
        private struct MonitorInfo { public uint Size; public Rect Monitor, Work; public uint Flags;
            [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)] public string Device; }
        [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
        private struct PhysicalMonitor { public IntPtr Handle;
            [MarshalAs(UnmanagedType.ByValTStr,SizeConst=128)] public string Description; }
        private delegate bool MonitorCallback(IntPtr monitor, IntPtr dc, IntPtr rect, IntPtr data);
        [DllImport("user32.dll")]
        private static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr clip, MonitorCallback callback, IntPtr data);
        [DllImport("user32.dll",CharSet=CharSet.Unicode,EntryPoint="GetMonitorInfoW")]
        private static extern bool GetMonitorInfo(IntPtr monitor, ref MonitorInfo info);
        [DllImport("dxva2.dll")]
        private static extern bool GetNumberOfPhysicalMonitorsFromHMONITOR(IntPtr monitor,out uint count);
        [DllImport("dxva2.dll")]
        private static extern bool GetPhysicalMonitorsFromHMONITOR(IntPtr monitor,uint count,[Out] PhysicalMonitor[] monitors);
        [DllImport("dxva2.dll")]
        private static extern bool GetVCPFeatureAndVCPFeatureReply(IntPtr monitor,byte code,out uint type,out uint current,out uint maximum);
        [DllImport("dxva2.dll")]
        private static extern bool SetVCPFeature(IntPtr monitor,byte code,uint value);
        [DllImport("dxva2.dll")]
        private static extern bool DestroyPhysicalMonitor(IntPtr monitor);

        [DllImport("user32.dll")]
        private static extern int GetDisplayConfigBufferSizes(uint flags, out uint paths, out uint modes);
        [DllImport("user32.dll")]
        private static extern int QueryDisplayConfig(uint flags, ref uint pathCount,
            [Out] DisplayPath[] paths, ref uint modeCount, [Out] Mode[] modes, IntPtr topology);
        [DllImport("user32.dll", EntryPoint = "DisplayConfigGetDeviceInfo")]
        private static extern int GetTargetName(ref TargetName request);
        [DllImport("user32.dll", EntryPoint = "DisplayConfigGetDeviceInfo")]
        private static extern int GetSourceName(ref SourceName request);
        [DllImport("user32.dll", EntryPoint = "DisplayConfigGetDeviceInfo")]
        private static extern int GetSourceDpi(ref DpiGet request);
        [DllImport("user32.dll", EntryPoint = "DisplayConfigSetDeviceInfo")]
        private static extern int SetSourceDpi(ref DpiSet request);
        [DllImport("user32.dll")]
        private static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
        [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "CreateWindowExW")]
        private static extern IntPtr CreateDpiWindow(uint exStyle,string className,string title,uint style,
            int x,int y,int width,int height,IntPtr parent,IntPtr menu,IntPtr instance,IntPtr parameter);
        [DllImport("user32.dll")]
        private static extern uint GetDpiForWindow(IntPtr window);
        [DllImport("user32.dll")]
        private static extern bool DestroyWindow(IntPtr window);
        [DllImport("user32.dll")]
        private static extern int SetDisplayConfig(uint pathCount, [In] DisplayPath[] paths,
            uint modeCount, [In] Mode[] modes, uint flags);

        public sealed class Layout
        {
            public int schema, pathCount, modeCount;
            public string pathBytes, modeBytes;
            public string[] targetIdentities, semantic;
        }

        private sealed class NativeLayout
        {
            public DisplayPath[] Paths;
            public Mode[] Modes;
            public string[] Identities;
        }
        public sealed class DisplayFailure : Exception
        {
            public readonly string Code;
            public readonly int Native;
            public readonly uint? PathCount, ModeCount, PathLimit, ModeLimit;
            public DisplayFailure(string code, int native) : base(code) { Code = code; Native = native; }
            public DisplayFailure(string code, int native, uint paths, uint modes, uint pathLimit, uint modeLimit)
                : this(code, native)
            {
                PathCount = paths; ModeCount = modes;
                PathLimit = pathLimit; ModeLimit = modeLimit;
            }
        }

        private static JavaScriptSerializer Serializer()
        {
            return new JavaScriptSerializer { MaxJsonLength = MaxSnapshot, RecursionLimit = 16 };
        }
        private static string Json(object value) { return Serializer().Serialize(value); }
        private static void Check(int result, string code)
        {
            if (result != 0) throw new DisplayFailure(code, result);
        }
        private static string AdapterKey(Luid adapter)
        {
            return adapter.High.ToString("X8", CultureInfo.InvariantCulture) +
                adapter.Low.ToString("X8", CultureInfo.InvariantCulture);
        }
        private static string SourceKey(PathSource source)
        {
            return AdapterKey(source.Adapter) + ":" + source.Id.ToString(CultureInfo.InvariantCulture);
        }
        private static string CanonicalInstance(string value)
        {
            if (String.IsNullOrEmpty(value) || value.Length > 512 || value.IndexOf('\0') >= 0)
                throw new DisplayFailure("monitor-identity-invalid", 0);
            string normalized = value.Trim();
            if (normalized.StartsWith(@"\\?\", StringComparison.Ordinal)) normalized = normalized.Substring(4);
            int interfaceSuffix = normalized.LastIndexOf("#{", StringComparison.Ordinal);
            if (interfaceSuffix >= 0) normalized = normalized.Substring(0, interfaceSuffix);
            normalized = normalized.Replace('#', '\\').ToUpperInvariant();
            if (!normalized.StartsWith(@"DISPLAY\", StringComparison.Ordinal) ||
                normalized.Split('\\').Length != 3 || normalized.IndexOfAny(new char[] { '\r', '\n', '"' }) >= 0)
                throw new DisplayFailure("monitor-identity-invalid", 0);
            return normalized;
        }
        private static string TargetIdentity(DisplayPath path)
        {
            TargetName request = new TargetName();
            request.Header.Type = 2;
            request.Header.Size = (uint)Marshal.SizeOf(typeof(TargetName));
            request.Header.Adapter = path.Target.Adapter;
            request.Header.Id = path.Target.Id;
            int result = GetTargetName(ref request);
            // Windows can keep a forced desktop source after a DP monitor powers
            // down. Such a target has no monitor interface to save or restore.
            // Keep named targets even if the availability bit is stale.
            const uint forced = 0x4 | 0x8 | 0x10;
            bool detached = !path.Target.Available || (path.Target.Status & forced) != 0;
            if (!path.Target.Available && result == 1168) return null; // ERROR_NOT_FOUND
            Check(result, "monitor-query-failed");
            if (String.IsNullOrEmpty(request.DevicePath) &&
                (detached || ((request.Flags & 0x5) == 0 && String.IsNullOrEmpty(request.FriendlyName) &&
                    request.EdidManufacturer == 0 && request.EdidProduct == 0))) return null;
            return CanonicalInstance(request.DevicePath);
        }
        private static string OutputName(DisplayPath path)
        {
            SourceName request = new SourceName();
            request.Header.Type = 1;
            request.Header.Size = (uint)Marshal.SizeOf(typeof(SourceName));
            request.Header.Adapter = path.Source.Adapter;
            request.Header.Id = path.Source.Id;
            Check(GetSourceName(ref request), "output-query-failed");
            if (String.IsNullOrEmpty(request.GdiName) || !request.GdiName.StartsWith(@"\\.\DISPLAY", StringComparison.OrdinalIgnoreCase))
                throw new DisplayFailure("output-name-invalid", 0);
            return request.GdiName;
        }
        private static void CheckQueryCounts(uint flags, uint paths, uint modes)
        {
            if (flags != QdcActivePaths && flags != QdcAllPaths)
                throw new DisplayFailure("display-query-flags-invalid", 0);
            uint pathLimit = flags == QdcAllPaths ? MaxCandidatePaths : (uint)MaxPaths;
            uint modeLimit = flags == QdcAllPaths ? MaxCandidateModes : (uint)MaxModes;
            if (paths > pathLimit || modes > modeLimit)
                throw new DisplayFailure("display-count-invalid", 0, paths, modes, pathLimit, modeLimit);
        }
        private static NativeLayout Query(uint flags)
        {
            // A hotplug can grow the arrays between the size query and read.
            for (int attempt = 0; attempt < 4; attempt++)
            {
                uint pathCount, modeCount;
                Check(GetDisplayConfigBufferSizes(flags, out pathCount, out modeCount), "display-query-failed");
                CheckQueryCounts(flags, pathCount, modeCount);
                // QueryDisplayConfig requires non-null buffers even when the
                // sizing call saw no paths. Always confirm with the real query.
                pathCount = Math.Max(1u, pathCount);
                modeCount = Math.Max(1u, modeCount);
                DisplayPath[] paths = new DisplayPath[pathCount];
                Mode[] modes = new Mode[modeCount];
                int result = QueryDisplayConfig(flags, ref pathCount, paths, ref modeCount, modes, IntPtr.Zero);
                if (result == 122) continue;
                Check(result, "display-query-failed");
                CheckQueryCounts(flags, pathCount, modeCount);
                Array.Resize(ref paths, (int)pathCount);
                Array.Resize(ref modes, (int)modeCount);
                string[] identities = new string[pathCount];
                for (int i = 0; i < paths.Length; i++)
                {
                    try { identities[i] = TargetIdentity(paths[i]); }
                    catch (DisplayFailure) { if (flags == QdcActivePaths) throw; identities[i] = null; }
                }
                if (flags == QdcActivePaths && Array.IndexOf(identities, null) >= 0)
                {
                    // Keep the original mode indexes of all identified outputs.
                    // In particular a disappearing target must not hide a second
                    // physical display or the exact LL output beside it.
                    int retained = 0;
                    for (int i = 0; i < paths.Length; i++)
                    {
                        if (identities[i] == null) continue;
                        paths[retained] = paths[i];
                        identities[retained++] = identities[i];
                    }
                    Array.Resize(ref paths, retained);
                    Array.Resize(ref identities, retained);
                }
                if (flags == QdcActivePaths && paths.Length == 0) modes = new Mode[0];
                return new NativeLayout { Paths = paths, Modes = modes, Identities = identities };
            }
            throw new DisplayFailure("display-query-changed", 122);
        }
        private static byte[] Bytes<T>(T[] values) where T : struct
        {
            int size = Marshal.SizeOf(typeof(T));
            byte[] bytes = new byte[checked(size * values.Length)];
            IntPtr memory = Marshal.AllocHGlobal(size);
            try
            {
                for (int i = 0; i < values.Length; i++)
                {
                    Marshal.StructureToPtr(values[i], memory, false);
                    Marshal.Copy(memory, bytes, i * size, size);
                }
            }
            finally { Marshal.FreeHGlobal(memory); }
            return bytes;
        }
        private static T[] Structures<T>(string encoded, int count) where T : struct
        {
            byte[] bytes = Convert.FromBase64String(encoded ?? "");
            int size = Marshal.SizeOf(typeof(T));
            if (bytes.Length != checked(count * size)) throw new DisplayFailure("layout-size-invalid", 0);
            T[] values = new T[count];
            IntPtr memory = Marshal.AllocHGlobal(size);
            try
            {
                for (int i = 0; i < count; i++)
                {
                    Marshal.Copy(bytes, i * size, memory, size);
                    values[i] = (T)Marshal.PtrToStructure(memory, typeof(T));
                }
            }
            finally { Marshal.FreeHGlobal(memory); }
            return values;
        }
        private static SourceMode SourceFor(NativeLayout layout, DisplayPath path)
        {
            if (path.Source.ModeIndex == InvalidMode || path.Source.ModeIndex >= layout.Modes.Length)
                throw new DisplayFailure("layout-mode-invalid", 0);
            Mode mode = layout.Modes[path.Source.ModeIndex];
            SourceMode source = mode.Info.Source;
            if (mode.Type != 1 || mode.Id != path.Source.Id || AdapterKey(mode.Adapter) != AdapterKey(path.Source.Adapter) ||
                source.Width == 0 || source.Width > 16384 || source.Height == 0 || source.Height > 16384 ||
                source.PixelFormat < 1 || source.PixelFormat > 5 ||
                Math.Abs((long)source.Position.X) > 131072 || Math.Abs((long)source.Position.Y) > 131072)
                throw new DisplayFailure("layout-mode-invalid", 0);
            return source;
        }
        private static uint Gcd(uint a, uint b)
        {
            while (b != 0) { uint next = a % b; a = b; b = next; }
            return a == 0 ? 1 : a;
        }
        private static string[] Semantics(NativeLayout layout)
        {
            return Semantics(layout, null);
        }
        private static string[] Semantics(NativeLayout layout, string ignoredCloneIdentity)
        {
            string[] values = new string[layout.Paths.Length];
            HashSet<string> targets = new HashSet<string>(StringComparer.Ordinal);
            for (int i = 0; i < values.Length; i++)
            {
                DisplayPath path = layout.Paths[i];
                if ((path.Flags & PathActive) == 0 || path.Target.Refresh.Denominator == 0 ||
                    path.Target.Rotation < 1 || path.Target.Rotation > 4 || path.Target.Scaling < 1 || path.Target.Scaling > 128)
                    throw new DisplayFailure("layout-path-invalid", 0);
                SourceMode source = SourceFor(layout, path);
                uint gcd = Gcd(path.Target.Refresh.Numerator, path.Target.Refresh.Denominator);
                string identity = CanonicalInstance(layout.Identities[i]);
                if (!targets.Add(identity)) throw new DisplayFailure("layout-target-duplicate", 0);
                List<string> cloneTargets = new List<string>();
                for (int j = 0; j < layout.Paths.Length; j++)
                    if (SourceKey(layout.Paths[j].Source) == SourceKey(path.Source))
                    {
                        string cloneIdentity = CanonicalInstance(layout.Identities[j]);
                        if (cloneIdentity != ignoredCloneIdentity) cloneTargets.Add(cloneIdentity);
                    }
                cloneTargets.Sort(StringComparer.Ordinal);
                values[i] = String.Join("|", new string[] {
                    identity, source.Width.ToString(CultureInfo.InvariantCulture),
                    source.Height.ToString(CultureInfo.InvariantCulture), source.Position.X.ToString(CultureInfo.InvariantCulture),
                    source.Position.Y.ToString(CultureInfo.InvariantCulture), source.PixelFormat.ToString(CultureInfo.InvariantCulture),
                    path.Target.Rotation.ToString(CultureInfo.InvariantCulture), path.Target.Scaling.ToString(CultureInfo.InvariantCulture),
                    (path.Target.Refresh.Numerator / gcd).ToString(CultureInfo.InvariantCulture),
                    (path.Target.Refresh.Denominator / gcd).ToString(CultureInfo.InvariantCulture),
                    path.Target.ScanLine.ToString(CultureInfo.InvariantCulture), String.Join(">", cloneTargets.ToArray()) });
            }
            Array.Sort(values, StringComparer.Ordinal);
            return values;
        }
        private static bool Same(string[] first, string[] second)
        {
            if (first == null || second == null || first.Length != second.Length) return false;
            for (int i = 0; i < first.Length; i++) if (!String.Equals(first[i], second[i], StringComparison.Ordinal)) return false;
            return true;
        }
        private static bool ValidAppliedForRestore(NativeLayout original, NativeLayout applied, string identity)
        {
            // A normal stream uses only our virtual screen. Driver installation
            // can first extend an unchanged physical desktop with that screen.
            // Accept that installer snapshot only if it adds exactly our target
            // and preserves every original target's geometry and clone group.
            foreach (string target in original.Identities)
                if (CanonicalInstance(target) == identity) return false;
            int ownTargets = 0;
            foreach (string target in applied.Identities)
                if (CanonicalInstance(target) == identity) ownTargets++;
            if (ownTargets != 1) return false;
            if (applied.Paths.Length == 1) return true;
            if (applied.Paths.Length != original.Paths.Length + 1) return false;
            // Windows may mirror the newly registered target onto a physical
            // source instead of extending it. Ignore only that added target in
            // clone membership; relationships among original displays and all
            // geometry must still match. Live current/applied comparisons use
            // unfiltered Semantics so subsequent user changes remain visible.
            HashSet<string> appliedSemantics = new HashSet<string>(Semantics(applied, identity), StringComparer.Ordinal);
            foreach (string value in Semantics(original))
                if (!appliedSemantics.Contains(value)) return false;
            return true;
        }
        private static string Serialize(NativeLayout native)
        {
            return Json(new Layout { schema = 1, pathCount = native.Paths.Length, modeCount = native.Modes.Length,
                pathBytes = Convert.ToBase64String(Bytes(native.Paths)), modeBytes = Convert.ToBase64String(Bytes(native.Modes)),
                targetIdentities = native.Identities, semantic = Semantics(native) });
        }
        private static NativeLayout Parse(string json)
        {
            return Parse(json, false);
        }
        private static NativeLayout Parse(string json, bool allowEmpty)
        {
            if (String.IsNullOrEmpty(json) || json.Length > MaxSnapshot) throw new DisplayFailure("layout-invalid", 0);
            Layout saved = Serializer().Deserialize<Layout>(json);
            bool empty = saved != null && saved.pathCount == 0 && saved.modeCount == 0;
            if (saved == null || saved.schema != 1 || saved.pathCount < 0 || saved.pathCount > MaxPaths ||
                saved.modeCount < 0 || saved.modeCount > MaxModes ||
                ((!allowEmpty || !empty) && (saved.pathCount < 1 || saved.modeCount < 1)) ||
                (empty && (saved.pathBytes != "" || saved.modeBytes != "")) || saved.targetIdentities == null ||
                saved.targetIdentities.Length != saved.pathCount || saved.semantic == null || saved.semantic.Length != saved.pathCount)
                throw new DisplayFailure("layout-invalid", 0);
            NativeLayout native = new NativeLayout { Paths = Structures<DisplayPath>(saved.pathBytes, saved.pathCount),
                Modes = Structures<Mode>(saved.modeBytes, saved.modeCount), Identities = saved.targetIdentities };
            if (!Same(Semantics(native), saved.semantic)) throw new DisplayFailure("layout-semantic-invalid", 0);
            return native;
        }
        private static void Apply(NativeLayout layout) { Apply(layout, null); }
        private static void Apply(NativeLayout layout, Action beforeApply)
        {
            uint supplied = SdcUseSupplied | SdcAllowChanges;
            Check(SetDisplayConfig((uint)layout.Paths.Length, layout.Paths, (uint)layout.Modes.Length, layout.Modes,
                supplied | SdcValidate), "display-validation-failed");
            if (beforeApply != null) beforeApply();
            Check(SetDisplayConfig((uint)layout.Paths.Length, layout.Paths, (uint)layout.Modes.Length, layout.Modes,
                supplied | SdcApply), "display-apply-failed");
        }
        private static List<int> Candidates(NativeLayout available, string identity)
        {
            List<int> result = new List<int>();
            for (int i = 0; i < available.Paths.Length; i++)
                if (available.Paths[i].Target.Available && String.Equals(available.Identities[i], identity, StringComparison.Ordinal))
                    result.Add(i);
            return result;
        }
        private static string PathKey(DisplayPath path)
        {
            return SourceKey(path.Source) + ">" + AdapterKey(path.Target.Adapter) + ":" + path.Target.Id.ToString(CultureInfo.InvariantCulture);
        }
        private static bool ActiveSource(NativeLayout layout, int index)
        {
            if ((layout.Paths[index].Flags & PathActive) == 0) return false;
            try { SourceFor(layout, layout.Paths[index]); return true; }
            catch (DisplayFailure) { return false; }
        }
        private static bool OwnActive(NativeLayout current, string identity)
        {
            if (identity == null) return false;
            int found = -1;
            for (int i = 0; i < current.Paths.Length; i++)
            {
                if (CanonicalInstance(current.Identities[i]) != identity) continue;
                if (found >= 0 || !ActiveSource(current, i)) return false;
                found = i;
            }
            return found >= 0;
        }
        private static bool CanDefer(NativeLayout original, NativeLayout current, string identity, string code)
        {
            if (code != "original-monitor-unavailable" && code != "original-path-unavailable") return false;
            if (identity == null || !OwnActive(current, identity)) return false;
            foreach (string target in original.Identities)
                if (CanonicalInstance(target) == identity) return false;
            return true;
        }
        private static NativeLayout MergeRestoreCandidates(NativeLayout available, NativeLayout current)
        {
            List<DisplayPath> paths = new List<DisplayPath>();
            List<string> identities = new List<string>();
            Dictionary<string, int> indexes = new Dictionary<string, int>(StringComparer.Ordinal);
            for (int i = 0; i < available.Paths.Length; i++)
            {
                string key = PathKey(available.Paths[i]);
                int old;
                if (indexes.TryGetValue(key, out old))
                {
                    if (available.Paths[i].Target.Available && available.Identities[i] != null)
                    { paths[old] = available.Paths[i]; identities[old] = available.Identities[i]; }
                }
                else { indexes[key] = paths.Count; paths.Add(available.Paths[i]); identities.Add(available.Identities[i]); }
            }
            for (int i = 0; i < current.Paths.Length; i++)
            {
                if (!ActiveSource(current, i)) continue;
                string identity = CanonicalInstance(current.Identities[i]);
                DisplayPath path = current.Paths[i];
                // ACTIVE plus a validated source is authoritative even when ALL
                // has stale availability/name metadata. Windows Validate still
                // rechecks the exact proposed source/target before any Apply.
                path.Target.Available = true;
                string key = PathKey(path);
                int old;
                if (indexes.TryGetValue(key, out old)) { paths[old] = path; identities[old] = identity; }
                else { indexes[key] = paths.Count; paths.Add(path); identities.Add(identity); }
            }
            return new NativeLayout { Paths = paths.ToArray(), Modes = available.Modes, Identities = identities.ToArray() };
        }
        private static NativeLayout Without(NativeLayout current, string identity)
        {
            // Preserve exact target identities and physical clone source IDs;
            // repack only retained source modes and drop unused target indexes.
            Semantics(current);
            List<DisplayPath> paths = new List<DisplayPath>();
            List<Mode> modes = new List<Mode>();
            List<string> identities = new List<string>();
            Dictionary<uint, uint> sourceIndexes = new Dictionary<uint, uint>();
            for (int i = 0; i < current.Paths.Length; i++)
            {
                string target = CanonicalInstance(current.Identities[i]);
                if (target == identity) continue;
                DisplayPath path = current.Paths[i];
                uint packed;
                if (!sourceIndexes.TryGetValue(path.Source.ModeIndex, out packed))
                {
                    packed = (uint)modes.Count;
                    sourceIndexes[path.Source.ModeIndex] = packed;
                    modes.Add(current.Modes[path.Source.ModeIndex]);
                }
                path.Source.ModeIndex = packed;
                path.Target.ModeIndex = InvalidMode;
                paths.Add(path); identities.Add(target);
            }
            return new NativeLayout { Paths = paths.ToArray(), Modes = modes.ToArray(), Identities = identities.ToArray() };
        }
        private static string EmptyOriginalResult(NativeLayout current, string identity)
        {
            if (current.Paths.Length == 0) return Json(new { restored = true, deferred = false, conflict = false });
            if (identity == null) return Json(new { restored = false, deferred = false, conflict = false, error = "monitor-identity-unknown" });
            for (int i = 0; i < current.Paths.Length; i++)
                if (CanonicalInstance(current.Identities[i]) != identity && ActiveSource(current, i))
                    return Json(new { restored = true, deferred = false, conflict = false, preserveCurrent = true });
            if (OwnActive(current, identity))
                return Json(new { restored = false, deferred = true, conflict = false, originalUnavailable = true, error = "original-monitor-unavailable" });
            return Json(new { restored = false, deferred = false, conflict = false, error = "virtual-monitor-unavailable" });
        }
        private static NativeLayout Rebind(NativeLayout original, NativeLayout available, string ownIdentity)
        {
            // Match monitor identities first. Current LUID/source IDs are chosen
            // from supported paths, so an adapter restart cannot target a stranger.
            Dictionary<string, List<int>> groups = new Dictionary<string, List<int>>(StringComparer.Ordinal);
            for (int i = 0; i < original.Paths.Length; i++)
            {
                if (String.Equals(original.Identities[i], ownIdentity, StringComparison.Ordinal))
                    throw new DisplayFailure("original-includes-virtual", 0);
                string group = SourceKey(original.Paths[i].Source);
                if (!groups.ContainsKey(group)) groups[group] = new List<int>();
                groups[group].Add(i);
            }
            DisplayPath[] paths = new DisplayPath[original.Paths.Length];
            List<Mode> modes = new List<Mode>();
            HashSet<string> usedSources = new HashSet<string>(StringComparer.Ordinal);
            foreach (KeyValuePair<string, List<int>> group in groups)
            {
                HashSet<string> common = null;
                Dictionary<int, List<int>> candidates = new Dictionary<int, List<int>>();
                foreach (int index in group.Value)
                {
                    List<int> choices = Candidates(available, original.Identities[index]);
                    if (choices.Count == 0) throw new DisplayFailure("original-monitor-unavailable", 0);
                    candidates[index] = choices;
                    HashSet<string> sourceKeys = new HashSet<string>(StringComparer.Ordinal);
                    foreach (int choice in choices) sourceKeys.Add(SourceKey(available.Paths[choice].Source));
                    if (common == null) common = sourceKeys; else common.IntersectWith(sourceKeys);
                }
                if (common == null) throw new DisplayFailure("original-path-unavailable", 0);
                common.ExceptWith(usedSources);
                string selected = common.Contains(group.Key) ? group.Key : null;
                if (selected == null)
                {
                    List<string> ordered = new List<string>(common); ordered.Sort(StringComparer.Ordinal);
                    if (ordered.Count > 0) selected = ordered[0];
                }
                if (selected == null) throw new DisplayFailure("original-path-unavailable", 0);
                usedSources.Add(selected);
                uint modeIndex = (uint)modes.Count;
                bool addedMode = false;
                foreach (int index in group.Value)
                {
                    int chosen = -1;
                    foreach (int choice in candidates[index])
                        if (SourceKey(available.Paths[choice].Source) == selected) { chosen = choice; break; }
                    if (chosen < 0) throw new DisplayFailure("original-path-unavailable", 0);
                    DisplayPath path = available.Paths[chosen];
                    path.Flags = PathActive;
                    path.Source.ModeIndex = modeIndex;
                    path.Source.Status = 1;
                    path.Target.ModeIndex = InvalidMode;
                    path.Target.Rotation = original.Paths[index].Target.Rotation;
                    path.Target.Scaling = original.Paths[index].Target.Scaling;
                    path.Target.Refresh = original.Paths[index].Target.Refresh;
                    path.Target.ScanLine = original.Paths[index].Target.ScanLine;
                    paths[index] = path;
                    if (!addedMode)
                    {
                        Mode mode = new Mode { Type = 1, Id = path.Source.Id, Adapter = path.Source.Adapter };
                        mode.Info.Source = SourceFor(original, original.Paths[index]);
                        modes.Add(mode); addedMode = true;
                    }
                }
            }
            return new NativeLayout { Paths = paths, Modes = modes.ToArray(), Identities = original.Identities };
        }

        public static string Capture() { return Serialize(Query(QdcActivePaths)); }
        public static string CaptureWithout(string monitorInstance)
        {
            string identity = String.IsNullOrEmpty(monitorInstance) ? null : CanonicalInstance(monitorInstance);
            return Serialize(Without(Query(QdcActivePaths), identity));
        }

        private static bool? PhysicalPower(string output,bool wake=false)
        {
            IntPtr found=IntPtr.Zero;
            MonitorCallback callback=delegate(IntPtr monitor,IntPtr dc,IntPtr rect,IntPtr data) {
                MonitorInfo info=new MonitorInfo();info.Size=(uint)Marshal.SizeOf(typeof(MonitorInfo));
                if(GetMonitorInfo(monitor,ref info) && String.Equals(info.Device,output,StringComparison.OrdinalIgnoreCase)){found=monitor;return false;}
                return true;
            };
            EnumDisplayMonitors(IntPtr.Zero,IntPtr.Zero,callback,IntPtr.Zero);
            if(found==IntPtr.Zero)return null;
            uint count;
            if(!GetNumberOfPhysicalMonitorsFromHMONITOR(found,out count) || count==0 || count>8)return null;
            if(wake && count!=1)return null;
            PhysicalMonitor[] monitors=new PhysicalMonitor[count];
            bool known=false,unknown=false;
            try {
                if(!GetPhysicalMonitorsFromHMONITOR(found,count,monitors))return null;
                foreach(PhysicalMonitor monitor in monitors) {
                    uint type,current,maximum;
                    if(monitor.Handle==IntPtr.Zero || !GetVCPFeatureAndVCPFeatureReply(monitor.Handle,0xd6,out type,out current,out maximum) || current<1 || current>5){unknown=true;continue;}
                    known=true;
                    if(current==1)return true;
                    if(wake) return SetVCPFeature(monitor.Handle,0xd6,1);
                }
                return known && !unknown ? (bool?)false : null;
            } finally {foreach(PhysicalMonitor monitor in monitors)if(monitor.Handle!=IntPtr.Zero)DestroyPhysicalMonitor(monitor.Handle);}
        }

        // Read-only detection. An unsupported DDC/CI reply is unknown, never
        // evidence that a working screen should be switched off.
        public static string ProbePhysical(string monitorInstance,string preferredOutput,bool displayOff)
        {
            NativeLayout current=Query(QdcActivePaths);
            string identity=String.IsNullOrEmpty(monitorInstance)?null:CanonicalInstance(monitorInstance);
            Dictionary<string,bool?> outputs=new Dictionary<string,bool?>(StringComparer.OrdinalIgnoreCase);
            string primary=null;
            for(int i=0;i<current.Paths.Length;i++) {
                if(identity!=null && CanonicalInstance(current.Identities[i])==identity)continue;
                if(!ActiveSource(current,i))continue;
                string output=OutputName(current.Paths[i]);
                if(!outputs.ContainsKey(output))outputs[output]=displayOff?(bool?)null:PhysicalPower(output);
                SourceMode source=SourceFor(current,current.Paths[i]);
                if(source.Position.X==0 && source.Position.Y==0)primary=output;
            }
            string selected=primary;
            bool selectedSpecified=!String.IsNullOrEmpty(preferredOutput) && preferredOutput.StartsWith(@"\\.\DISPLAY",StringComparison.OrdinalIgnoreCase);
            if(selectedSpecified)selected=preferredOutput;
            int off=0,known=0;
            foreach(KeyValuePair<string,bool?> output in outputs){if(selected==null && output.Value!=false)selected=output.Key;if(output.Value.HasValue){known++;if(!output.Value.Value)off++;}}
            bool available=!displayOff && selected!=null && outputs.ContainsKey(selected) && outputs[selected]!=false;
            if(!selectedSpecified && !available && !displayOff){foreach(KeyValuePair<string,bool?> output in outputs)if(output.Value!=false){selected=output.Key;available=true;break;}}
            string selectedIdentity=null;
            double? scale=null;
            for(int i=0;i<current.Paths.Length;i++)
                if((identity==null || CanonicalInstance(current.Identities[i])!=identity) && ActiveSource(current,i) &&
                    outputs.ContainsKey(OutputName(current.Paths[i])) && String.Equals(OutputName(current.Paths[i]),selected,StringComparison.OrdinalIgnoreCase))
                { selectedIdentity=current.Identities[i]; scale=ReadScale(current.Paths[i]); }
            return Json(new {physicalAvailable=available,physicalCount=outputs.Count,activePaths=current.Paths.Length,powerKnownCount=known,powerOffCount=off,outputName=selected,
                physicalLayout=Serialize(Without(current,identity)),preferredIdentity=selectedIdentity,scalePercent=scale});
        }

        public static bool WakePhysical(string output)
        {
            return !String.IsNullOrEmpty(output) && PhysicalPower(output,true)==true;
        }

        private static int PhysicalIndex(NativeLayout original,string preferredIdentity)
        {
            int selected=0;
            for(int i=0;i<original.Paths.Length;i++) {
                SourceMode source=SourceFor(original,original.Paths[i]);
                if(source.Position.X==0 && source.Position.Y==0)selected=i;
                if(!String.IsNullOrEmpty(preferredIdentity) && String.Equals(original.Identities[i],preferredIdentity,StringComparison.OrdinalIgnoreCase))return i;
            }
            return selected;
        }
        private static double? ReadScale(DisplayPath path)
        {
            // A hidden per-monitor-aware window gives effective Windows DPI,
            // including custom scaling. It never becomes visible or changes DPI.
            string output=OutputName(path);
            IntPtr previous=SetThreadDpiAwarenessContext(new IntPtr(-4));
            if(previous==IntPtr.Zero)return null;
            IntPtr window=IntPtr.Zero;
            try {
                Rect bounds=new Rect(); bool found=false;
                MonitorCallback callback=delegate(IntPtr monitor,IntPtr dc,IntPtr rect,IntPtr data) {
                    MonitorInfo info=new MonitorInfo {Size=(uint)Marshal.SizeOf(typeof(MonitorInfo))};
                    if(GetMonitorInfo(monitor,ref info) && String.Equals(info.Device,output,StringComparison.OrdinalIgnoreCase)){bounds=info.Monitor;found=true;}
                    return true;
                };
                EnumDisplayMonitors(IntPtr.Zero,IntPtr.Zero,callback,IntPtr.Zero);
                if(!found)return null;
                window=CreateDpiWindow(0,"STATIC","",0x80000000,bounds.Left+8,bounds.Top+8,1,1,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero);
                if(window==IntPtr.Zero)return null;
                uint dpi=GetDpiForWindow(window);
                return dpi>=48 && dpi<=960 ? (double?)Math.Round(dpi*100.0/96,2) : null;
            } finally {if(window!=IntPtr.Zero)DestroyWindow(window);SetThreadDpiAwarenessContext(previous);}
        }
        public static string ScaleFromSnapshot(string snapshot,string preferredIdentity)
        {
            NativeLayout original=Parse(snapshot,true);
            if(original.Paths.Length==0)return Json(new {sourceIdentity=(string)null,scalePercent=(double?)null});
            int selected=PhysicalIndex(original,preferredIdentity);
            string identity=original.Identities[selected];
            NativeLayout current=Query(QdcActivePaths);
            for(int i=0;i<current.Paths.Length;i++)
                if(CanonicalInstance(current.Identities[i])==identity && ActiveSource(current,i))
                    return Json(new {sourceIdentity=identity,scalePercent=ReadScale(current.Paths[i])});
            // The physical source can retain its configured DPI while its target
            // is off. Verify both the saved source and exact monitor before reading.
            string savedSource=SourceKey(original.Paths[selected].Source);
            foreach(DisplayPath active in current.Paths)
                if(SourceKey(active.Source)==savedSource)return Json(new {sourceIdentity=identity,scalePercent=(double?)null});
            NativeLayout available=Query(QdcAllPaths);
            for(int i=0;i<available.Paths.Length;i++)
                if(available.Identities[i]!=null && CanonicalInstance(available.Identities[i])==identity && SourceKey(available.Paths[i].Source)==savedSource) {
                    DisplayPath path=available.Paths[i];
                    DpiGet request=new DpiGet {Header=new DeviceHeader {Type=unchecked((uint)-3),Size=(uint)Marshal.SizeOf(typeof(DpiGet)),Adapter=path.Source.Adapter,Id=path.Source.Id}};
                    if(GetSourceDpi(ref request)==0) {
                        int index=-request.Minimum+request.Current;
                        if(request.Minimum<=0 && request.Minimum>=-ScaleSteps.Length+1 && request.Maximum>=0 && request.Maximum<ScaleSteps.Length &&
                            request.Current>=request.Minimum && request.Current<=request.Maximum && index>=0 && index<ScaleSteps.Length)
                            return Json(new {sourceIdentity=identity,scalePercent=(double?)ScaleSteps[index]});
                    }
                }
            return Json(new {sourceIdentity=identity,scalePercent=(double?)null});
        }
        public static int? ScaleRelative(int minimum,int maximum,double percent)
        {
            int recommended=-minimum;
            if(minimum>0 || minimum < -ScaleSteps.Length+1 || maximum<0 || recommended>=ScaleSteps.Length)return null;
            for(int i=0;i<ScaleSteps.Length;i++)
                if(Math.Abs(ScaleSteps[i]-percent)<0.1 && i-recommended>=minimum && i-recommended<=maximum)return i-recommended;
            return null;
        }
        public static string ApplyScale(string monitorInstance,double? requested)
        {
            string identity=CanonicalInstance(monitorInstance);
            NativeLayout current=Query(QdcActivePaths);
            int selected=-1;
            for(int i=0;i<current.Paths.Length;i++)if(current.Identities[i]==identity && ActiveSource(current,i)) {
                if(selected>=0)return Json(new {scaleMatched=false,scaleReason="scale-output-ambiguous"});
                selected=i;
            }
            if(selected<0)return Json(new {scaleMatched=false,scaleReason="scale-output-unavailable"});
            DisplayPath path=current.Paths[selected]; double? actual=ReadScale(path);
            if(!requested.HasValue)return Json(new {scalePercent=actual,scaleMatched=false,scaleReason="physical-scale-unavailable"});
            if(actual.HasValue && Math.Abs(actual.Value-requested.Value)<0.1)
                return Json(new {scalePercent=actual,scaleMatched=true,scaleReason="inherited"});
            for(int i=0;i<current.Paths.Length;i++)
                if(i!=selected && SourceKey(current.Paths[i].Source)==SourceKey(path.Source))
                    return Json(new {scalePercent=actual,scaleMatched=false,scaleReason="scale-output-shared"});
            DpiGet query=new DpiGet {Header=new DeviceHeader {Type=unchecked((uint)-3),Size=(uint)Marshal.SizeOf(typeof(DpiGet)),Adapter=path.Source.Adapter,Id=path.Source.Id}};
            int result=GetSourceDpi(ref query);
            int? relative=result==0 ? ScaleRelative(query.Minimum,query.Maximum,requested.Value) : null;
            if(relative.HasValue) {
                DpiSet setting=new DpiSet {Header=new DeviceHeader {Type=unchecked((uint)-4),Size=(uint)Marshal.SizeOf(typeof(DpiSet)),Adapter=path.Source.Adapter,Id=path.Source.Id},Relative=relative.Value};
                result=SetSourceDpi(ref setting);
                if(result==0)for(int i=0;i<20;i++) {
                    actual=ReadScale(path);
                    if(actual.HasValue && Math.Abs(actual.Value-requested.Value)<0.1)break;
                    System.Threading.Thread.Sleep(100);
                }
            }
            bool matched=actual.HasValue && Math.Abs(actual.Value-requested.Value)<0.1;
            return Json(new {scalePercent=actual,scaleMatched=matched,scaleReason=matched ? "inherited" : "scale-not-applied",nativeErrorCode=result});
        }

        // Pure snapshot selection also works after the physical output disappears.
        // Preserve desktop dimensions (including portrait orientation) and fractional Hz.
        public static string ModeFromSnapshot(string snapshot,string preferredIdentity)
        {
            NativeLayout original=Parse(snapshot,true);
            if(original.Paths.Length==0)
                return Json(new {width=1920,height=1080,refreshRate=60.0,reason="no-physical-mode"});
            int selected=PhysicalIndex(original,preferredIdentity);
            SourceMode mode=SourceFor(original,original.Paths[selected]);
            Rational timing=original.Paths[selected].Target.Refresh;
            double refresh=(double)timing.Numerator/timing.Denominator;
            long pixels=(long)mode.Width*mode.Height;
            if(mode.Width<640 || mode.Height<480 || mode.Width>7680 || mode.Height>7680 || pixels>3840L*2160)
                return Json(new {width=1920,height=1080,refreshRate=60.0,reason="mode-out-of-range",sourceIdentity=original.Identities[selected]});
            if(refresh<24 || refresh>1000)
                return Json(new {width=mode.Width,height=mode.Height,refreshRate=60.0,reason="refresh-invalid",sourceIdentity=original.Identities[selected]});
            double maximum=Math.Min(240,Math.Floor(3840.0*2160*120/pixels));
            double actual=Math.Round(Math.Min(refresh,maximum),4);
            return Json(new {width=mode.Width,height=mode.Height,refreshRate=actual,
                reason=refresh>maximum ? "refresh-limited" : "inherited",sourceIdentity=original.Identities[selected]});
        }

        public static string GetOutput(string monitorInstance)
        {
            string identity = CanonicalInstance(monitorInstance);
            NativeLayout active = Query(QdcActivePaths);
            string found = null;
            for (int i = 0; i < active.Paths.Length; i++)
            {
                if (!String.Equals(active.Identities[i], identity, StringComparison.Ordinal)) continue;
                string output = OutputName(active.Paths[i]);
                if (found != null && found != output) throw new DisplayFailure("monitor-output-ambiguous", 0);
                found = output;
            }
            return found;
        }

        public static string Activate(string monitorInstance, int width, int height, double refreshRate)
        {
            return Activate(monitorInstance, width, height, refreshRate, false);
        }
        public static string Activate(string monitorInstance, int width, int height, double refreshRate, bool onlyIfEmpty)
        {
            NativeLayout original = null;
            bool changed = false;
            string layout = null;
            string identity = null;
            try
            {
                identity = CanonicalInstance(monitorInstance);
                if (width < 640 || width > 7680 || height < 480 || height > 7680 || (long)width*height>3840L*2160 ||
                    Double.IsNaN(refreshRate) || Double.IsInfinity(refreshRate) || refreshRate < 24 || refreshRate > Math.Min(240,Math.Floor(3840.0*2160*120/((long)width*height))))
                    throw new DisplayFailure("virtual-mode-invalid", 0);
                original = Query(QdcActivePaths);
                // A headless desktop legitimately has no active output yet.
                // The owned target below can establish its first working screen.
                NativeLayout available = MergeRestoreCandidates(Query(QdcAllPaths), original);
                List<int> choices = Candidates(available, identity);
                if (choices.Count == 0) throw new DisplayFailure("virtual-monitor-unavailable", 0);
                // Multiple source choices for the same target are normal; prefer
                // its active path, otherwise use the first supported source path.
                int chosen = choices[0];
                foreach (int choice in choices) if ((available.Paths[choice].Flags & PathActive) != 0) { chosen = choice; break; }
                DisplayPath path = available.Paths[chosen];
                path.Flags = PathActive;
                path.Source.ModeIndex = 0;
                path.Source.Status = 1;
                path.Target.ModeIndex = InvalidMode;
                path.Target.Rotation = 1;
                path.Target.Scaling = 1;
                path.Target.Refresh = new Rational { Numerator = (uint)Math.Round(refreshRate*10000), Denominator = 10000 };
                path.Target.ScanLine = 1;
                Mode mode = new Mode { Type = 1, Id = path.Source.Id, Adapter = path.Source.Adapter };
                mode.Info.Source = new SourceMode { Width = (uint)width, Height = (uint)height, PixelFormat = 4,
                    Position = new Point { X = 0, Y = 0 } };
                NativeLayout desired = new NativeLayout { Paths = new DisplayPath[] { path }, Modes = new Mode[] { mode },
                    Identities = new string[] { identity } };
                Apply(desired, delegate {
                    if (onlyIfEmpty && Without(Query(QdcActivePaths), identity).Paths.Length != 0)
                        throw new DisplayFailure("physical-returned", 0);
                    changed = true;
                });
                NativeLayout applied = Query(QdcActivePaths);
                layout = Serialize(applied);
                if (applied.Paths.Length != 1 || applied.Identities[0] != identity)
                    throw new DisplayFailure("virtual-topology-not-applied", 0);
                SourceMode actual = SourceFor(applied, applied.Paths[0]);
                Rational actualRefresh = applied.Paths[0].Target.Refresh;
                if (actual.Width != width || actual.Height != height || actual.Position.X != 0 || actual.Position.Y != 0 ||
                    actualRefresh.Denominator == 0 || Math.Abs((double)actualRefresh.Numerator / actualRefresh.Denominator - refreshRate) > 0.1)
                    throw new DisplayFailure("virtual-mode-not-applied", 0);
                return Json(new { ok = true, outputName = OutputName(applied.Paths[0]), layout = layout });
            }
            catch (Exception error)
            {
                bool rollback = !changed;
                if (changed && original != null && original.Paths.Length > 0)
                {
                    // Enabling the driver may already have extended this
                    // topology. This restores just the Activate step; the
                    // caller must still restore its pre-enable journal layout.
                    try { Apply(original); rollback = Same(Semantics(Query(QdcActivePaths)), Semantics(original)); }
                    catch (Exception) { rollback = false; }
                }
                else if (changed && original != null && original.Paths.Length == 0)
                {
                    // Never apply a zero-path topology over a newly working
                    // virtual screen. The caller keeps it while the monitor is off.
                    try { rollback = Query(QdcActivePaths).Paths.Length == 0; }
                    catch (Exception) { rollback = false; }
                }
                if (!rollback) { try { layout = Capture(); } catch (Exception) { } }
                DisplayFailure failure = error as DisplayFailure;
                return Json(new { ok = false, error = failure == null ? "display-operation-failed" : failure.Code,
                    nativeErrorCode = failure == null ? 0 : failure.Native, rollbackComplete = rollback, layout = layout,
                    pathCount = failure == null ? null : failure.PathCount, modeCount = failure == null ? null : failure.ModeCount,
                    pathLimit = failure == null ? null : failure.PathLimit, modeLimit = failure == null ? null : failure.ModeLimit });
            }
        }

        public static string Restore(string originalSnapshot, string appliedSnapshot, string monitorInstance)
        {
            return Restore(originalSnapshot, appliedSnapshot, monitorInstance, false);
        }

        public static string Restore(string originalSnapshot, string appliedSnapshot, string monitorInstance, bool explicitRestore)
        {
            return Restore(originalSnapshot, appliedSnapshot, monitorInstance, explicitRestore, false);
        }

        public static string Restore(string originalSnapshot, string appliedSnapshot, string monitorInstance, bool explicitRestore, bool allowDeferred)
        {
            return Restore(originalSnapshot, appliedSnapshot, monitorInstance, explicitRestore, allowDeferred, false);
        }

        private static bool KnownPhysicalReturn(NativeLayout original, NativeLayout applied, NativeLayout current, string identity)
        {
            if (applied.Paths.Length != 1 || !OwnActive(applied, identity) || !OwnActive(current, identity)) return false;
            var originals = new HashSet<string>(StringComparer.Ordinal);
            foreach (string monitor in original.Identities) originals.Add(CanonicalInstance(monitor));
            bool returned = false;
            foreach (string monitor in current.Identities)
            {
                string target = CanonicalInstance(monitor);
                if (target == identity) continue;
                if (!originals.Contains(target)) return false;
                returned = true;
            }
            return returned;
        }

        public static bool IsKnownPhysicalReturn(string originalSnapshot, string appliedSnapshot, string currentSnapshot, string monitorInstance)
        {
            NativeLayout original = Parse(originalSnapshot, true);
            NativeLayout current = Parse(currentSnapshot);
            return Same(Semantics(original), Semantics(current)) ||
                KnownPhysicalReturn(original, Parse(appliedSnapshot), current, CanonicalInstance(monitorInstance));
        }

        // Attach the recorded physical desktop without dropping the capture
        // source. The LL screen stays available to the right until DXGI has
        // confirmed the intended physical output. Never persist this layout.
        private static NativeLayout ExtendWithOwned(NativeLayout physical, NativeLayout current, string identity)
        {
            if (physical.Paths.Length == 0 || physical.Paths.Length >= MaxPaths ||
                current.Paths.Length != 1 || !OwnActive(current, identity))
                throw new DisplayFailure("display-layout-changed", 0);
            DisplayPath own = current.Paths[0];
            int right = Int32.MinValue, top = 0;
            foreach (DisplayPath path in physical.Paths)
            {
                if (SourceKey(path.Source) == SourceKey(own.Source))
                    throw new DisplayFailure("original-path-unavailable", 0);
                SourceMode source = SourceFor(physical, path);
                int edge = checked(source.Position.X + (int)source.Width);
                if (edge > right) { right = edge; top = source.Position.Y; }
            }
            Mode mode = current.Modes[own.Source.ModeIndex];
            mode.Info.Source.Position = new Point { X = right, Y = top };
            own.Source.ModeIndex = (uint)physical.Modes.Length;
            own.Target.ModeIndex = InvalidMode;
            own.Flags = PathActive;
            return new NativeLayout {
                Paths = new List<DisplayPath>(physical.Paths) { own }.ToArray(),
                Modes = new List<Mode>(physical.Modes) { mode }.ToArray(),
                Identities = new List<string>(physical.Identities) { identity }.ToArray()
            };
        }

        public static bool MatchesCurrent(string snapshot)
        {
            return Same(Semantics(Parse(snapshot, true)), Semantics(Query(QdcActivePaths)));
        }

        public static string SoleOwnedOutput(string monitorInstance)
        {
            string identity = CanonicalInstance(monitorInstance);
            NativeLayout current = Query(QdcActivePaths);
            return current.Paths.Length == 1 && OwnActive(current, identity) ? OutputName(current.Paths[0]) : null;
        }

        public static string RefreshOwnedOutput(string monitorInstance, string appliedLayout)
        {
            return RefreshSingleOutput(CanonicalInstance(monitorInstance), Parse(appliedLayout));
        }

        public static string RefreshReturnedOutput(string monitorInstance, string originalLayout)
        {
            NativeLayout original = Parse(originalLayout, true);
            if (original.Paths.Length != 1) return null;
            string identity = CanonicalInstance(original.Identities[0]);
            if (identity == CanonicalInstance(monitorInstance)) return null;
            string output = GetOutput(identity);
            if (String.IsNullOrEmpty(output) || PhysicalPower(output) == false) return null;
            return RefreshSingleOutput(identity, original);
        }

        private static string RefreshSingleOutput(string identity, NativeLayout expected)
        {
            // Reissue the live mode on the sole verified path even if the resolution
            // is unchanged. This lets DXGI invalidate a stale duplication without
            // cycling the driver, changing timing, or saving a new topology.
            const uint SdcNoOptimization = 0x100;
            NativeLayout current = Query(QdcActivePaths);
            if (current.Paths.Length != 1 || !OwnActive(current, identity) ||
                !Same(Semantics(current), Semantics(expected))) return null;
            string output = OutputName(current.Paths[0]);
            Func<bool> stillOwned = delegate {
                NativeLayout live = Query(QdcActivePaths);
                return live.Paths.Length == 1 && OwnActive(live, identity) &&
                    SourceKey(live.Paths[0].Source) == SourceKey(current.Paths[0].Source) &&
                    live.Paths[0].Target.Id == current.Paths[0].Target.Id &&
                    AdapterKey(live.Paths[0].Target.Adapter) == AdapterKey(current.Paths[0].Target.Adapter) &&
                    OutputName(live.Paths[0]) == output && Same(Semantics(current), Semantics(live));
            };
            if (SetDisplayConfig(1, current.Paths, (uint)current.Modes.Length, current.Modes,
                SdcUseSupplied | SdcValidate) != 0 || !stillOwned()) return null;
            if (SetDisplayConfig(1, current.Paths, (uint)current.Modes.Length, current.Modes,
                SdcUseSupplied | SdcApply | SdcNoOptimization) != 0) return null;
            return stillOwned() ? output : null;
        }

        private static bool OriginalBesideOwned(NativeLayout original, NativeLayout current, string identity)
        {
            if (original.Paths.Length == 0 || !OwnActive(current, identity)) return false;
            NativeLayout physical = Without(current, identity);
            if (physical.Paths.Length != original.Paths.Length) return false;
            // A hot-plug can leave the virtual screen at (0,0) and put the
            // entire original desktop next to it. Permit a single translation;
            // retain checks for resolution, clone groups and relative positions.
            int first = Array.IndexOf(physical.Identities, original.Identities[0]);
            if (first < 0) return false;
            Point from = SourceFor(physical, physical.Paths[first]).Position;
            Point to = SourceFor(original, original.Paths[0]).Position;
            if (from.X != to.X || from.Y != to.Y)
            {
                int own = Array.IndexOf(current.Identities, identity);
                if (own < 0) return false;
                Point primary = SourceFor(current, current.Paths[own]).Position;
                if (primary.X != 0 || primary.Y != 0) return false;
                for (int i = 0; i < physical.Modes.Length; ++i)
                {
                    physical.Modes[i].Info.Source.Position.X += to.X - from.X;
                    physical.Modes[i].Info.Source.Position.Y += to.Y - from.Y;
                }
            }
            return Same(Semantics(physical), Semantics(original));
        }

        public static bool NoActivePaths()
        {
            return Query(QdcActivePaths).Paths.Length == 0;
        }

        // Called only after the protected installation record and LL monitor
        // have been verified. Read one live snapshot. Never apply it here.
        public static string InspectSession(string originalSnapshot, string monitorInstance)
        {
            string identity = CanonicalInstance(monitorInstance);
            NativeLayout original = Parse(originalSnapshot, true);
            NativeLayout live = Query(QdcActivePaths);
            string snapshot = Serialize(live);
            if (live.Paths.Length == 0) return Json(new { kind = "empty" });
            bool owned = OwnActive(live, identity);
            if (owned && live.Paths.Length == 1)
                return Json(new { kind = "virtual", layout = snapshot });
            NativeLayout physical = Without(live, identity);
            bool sameTargets = original.Paths.Length == physical.Paths.Length &&
                new HashSet<string>(original.Identities, StringComparer.Ordinal).SetEquals(physical.Identities);
            // A saved desktop is a fallback, not an inventory of screens that
            // must stay connected. Without an LL path there is nothing to move.
            if (!owned) return Json(new { kind = sameTargets ? "physical" : "current", layout = snapshot,
                primary = live.Identities[PhysicalIndex(live, null)] });
            // A single original monitor may have returned at another mode
            // beside LL. Keep its live timings and make it primary on return.
            // Do not infer a different multi-monitor arrangement or clone group.
            if (sameTargets && physical.Paths.Length == 1 &&
                SourceKey(live.Paths[0].Source) != SourceKey(live.Paths[1].Source))
            {
                physical.Modes[0].Info.Source.Position = new Point();
                return Json(new { kind = "beside", layout = snapshot, physical = Serialize(physical) });
            }
            if (OriginalBesideOwned(original, live, identity))
                return Json(new { kind = "beside", layout = snapshot, physical = originalSnapshot });
            // Only an explicit local close may use this alternative. Preserve
            // every other target, clone group, mode and relative position.
            // When LL was primary, translate the remaining desktop as a unit.
            int primary = PhysicalIndex(physical, null);
            Point origin = SourceFor(physical, physical.Paths[primary]).Position;
            for (int i = 0; i < physical.Modes.Length; ++i)
            {
                checked {
                    physical.Modes[i].Info.Source.Position.X -= origin.X;
                    physical.Modes[i].Info.Source.Position.Y -= origin.Y;
                }
            }
            return Json(new { kind = "mixed", layout = snapshot, physical = Serialize(physical),
                primary = physical.Identities[primary] });
        }

        public static string StagePhysicalReturn(string originalSnapshot, string appliedSnapshot, string monitorInstance,
            bool allowInactive, bool bootDisabled)
        {
            string identity = CanonicalInstance(monitorInstance);
            NativeLayout original = Parse(originalSnapshot, true);
            NativeLayout applied = Parse(appliedSnapshot);
            NativeLayout current = Query(QdcActivePaths);
            if (!ValidAppliedForRestore(original, applied, identity))
                throw new DisplayFailure("applied-layout-invalid", 0);
            // An initially headless host has no target to attach by name.
            // Only an already active desktop may replace the LL output.
            if (original.Paths.Length == 0)
            {
                if (Without(current, identity).Paths.Length == 0) return Json(new { ready = false });
                return Json(new { ready = true, staged = false, layout = Serialize(current) });
            }
            if (Same(Semantics(original), Semantics(current)))
                return Json(new { ready = true, staged = false, layout = Serialize(current) });
            if (bootDisabled && original.Paths.Length == current.Paths.Length &&
                new HashSet<string>(original.Identities, StringComparer.Ordinal).SetEquals(current.Identities))
            {
                // Windows may choose a different refresh rate on restart.
                // Observe the returned desktop without overwriting its mode.
                return Json(new { ready = true, staged = false, keepCurrent = true, layout = Serialize(current) });
            }
            // The last stream used only LL. On a fresh PnP start that device
            // can already be disabled, leaving no source to extend or roll back.
            if (bootDisabled && applied.Paths.Length == 1 && current.Paths.Length == 0)
            {
                if (!allowInactive) return Json(new { ready = false, empty = true });
                try
                {
                    NativeLayout rebound = Rebind(original, Query(QdcAllPaths), identity);
                    Apply(rebound, delegate {
                        if (!NoActivePaths()) throw new DisplayFailure("display-layout-changed", 0);
                    });
                }
                catch (DisplayFailure failure)
                {
                    if (failure.Code == "original-monitor-unavailable" || failure.Code == "original-path-unavailable")
                        return Json(new { ready = false, connected = false, empty = NoActivePaths() });
                    if (failure.Code == "display-validation-failed" || failure.Code == "display-apply-failed")
                        return Json(new { ready = false, applyFailed = true, empty = NoActivePaths() });
                    throw;
                }
                if (!MatchesCurrent(originalSnapshot)) return Json(new { ready = false, conflict = true });
                return Json(new { ready = true, staged = false, rebound = true, layout = originalSnapshot });
            }
            if (OriginalBesideOwned(original, current, identity))
                return Json(new { ready = true, staged = false, beside = true, layout = Serialize(current) });
            if (current.Paths.Length != 1 || !OwnActive(current, identity) ||
                !Same(Semantics(current), Semantics(applied)))
                return Json(new { ready = false, conflict = true });

            // QDC_ONLY_ACTIVE_PATHS cannot see a monitor that LL itself
            // detached. Look up every saved identity in ALL_PATHS instead.
            NativeLayout desired;
            try
            {
                NativeLayout candidates = MergeRestoreCandidates(Query(QdcAllPaths), current);
                desired = ExtendWithOwned(Rebind(original, candidates, identity), current, identity);
            }
            catch (DisplayFailure failure)
            {
                if (CanDefer(original, current, identity, failure.Code))
                    return Json(new { ready = false, connected = false });
                throw;
            }
            if (!allowInactive) return Json(new { ready = false, connected = true });
            string before = Serialize(current), expected = Serialize(desired);
            Apply(desired, delegate {
                if (!MatchesCurrent(before)) throw new DisplayFailure("display-layout-changed", 0);
            });
            NativeLayout actual = Query(QdcActivePaths);
            if (!Same(Semantics(desired), Semantics(actual)))
            {
                // A driver can adjust a mode despite SDC_VALIDATE. Undo only
                // our own addition, never a newly connected third display.
                if (KnownPhysicalReturn(original, applied, actual, identity))
                    RollbackPhysicalReturn(before, Serialize(actual), null, identity);
                return Json(new { ready = false, connected = true });
            }
            return Json(new { ready = true, staged = true, layout = expected });
        }

        public static bool RollbackPhysicalReturn(string appliedSnapshot, string stagedSnapshot,
            string originalSnapshot, string monitorInstance)
        {
            string identity = CanonicalInstance(monitorInstance);
            NativeLayout applied = Parse(appliedSnapshot);
            NativeLayout staged = Parse(stagedSnapshot);
            if (!OwnActive(applied, identity) ||
                (applied.Paths.Length != 1 && !Same(Semantics(applied), Semantics(staged)))) return false;
            NativeLayout current = Query(QdcActivePaths);
            if (Same(Semantics(current), Semantics(applied))) return true;
            if (current.Paths.Length != 0 && !Same(Semantics(current), Semantics(staged)) &&
                (String.IsNullOrEmpty(originalSnapshot) ||
                !Same(Semantics(current), Semantics(Parse(originalSnapshot, true))))) return false;
            NativeLayout rollback = Rebind(applied, MergeRestoreCandidates(Query(QdcAllPaths), current), null);
            string before = Serialize(current);
            Apply(rollback, delegate {
                if (!MatchesCurrent(before)) throw new DisplayFailure("display-layout-changed", 0);
            });
            return MatchesCurrent(appliedSnapshot);
        }

        public static string Restore(string originalSnapshot, string appliedSnapshot, string monitorInstance, bool explicitRestore,
            bool allowDeferred, bool allowPhysicalReturn)
        {
            return Restore(originalSnapshot, appliedSnapshot, monitorInstance, explicitRestore, allowDeferred, allowPhysicalReturn, null);
        }
        public static string Restore(string originalSnapshot, string appliedSnapshot, string monitorInstance, bool explicitRestore,
            bool allowDeferred, bool allowPhysicalReturn, string expectedCurrent)
        {
            try
            {
                NativeLayout original = Parse(originalSnapshot, allowDeferred);
                NativeLayout current = Query(QdcActivePaths);
                if (!String.IsNullOrEmpty(expectedCurrent) && !Same(Semantics(current), Semantics(Parse(expectedCurrent, true))))
                    return Json(new { restored = false, deferred = false, conflict = true, error = "display-layout-changed" });
                if (Same(Semantics(current), Semantics(original)))
                    return Json(new { restored = true, deferred = false, conflict = false });
                string identity = String.IsNullOrEmpty(monitorInstance) ? null : CanonicalInstance(monitorInstance);
                NativeLayout applied = null;
                if ((!explicitRestore || allowDeferred) && !String.IsNullOrEmpty(appliedSnapshot)) applied = Parse(appliedSnapshot);
                if (original.Paths.Length == 0) return EmptyOriginalResult(current, identity);
                NativeLayout restoration = null;
                if (allowDeferred)
                {
                    // A target can vanish after the recorded applied snapshot.
                    // Probe exact candidates before the unchanged-layout guard:
                    // deferring never applies or disables anything, even if a
                    // user rearranged the remaining desktop in that interval.
                    NativeLayout available = MergeRestoreCandidates(Query(QdcAllPaths), current);
                    try { restoration = Rebind(original, available, identity); }
                    catch (DisplayFailure failure)
                    {
                        if (CanDefer(original, current, identity, failure.Code))
                            return Json(new { restored = false, deferred = true, conflict = false,
                                originalUnavailable = true, error = failure.Code });
                        throw;
                    }
                }
                if (!explicitRestore)
                {
                    if (applied == null)
                        return Json(new { restored = false, deferred = false, conflict = true, error = "applied-layout-unknown" });
                    if (identity == null)
                        return Json(new { restored = false, deferred = false, conflict = true, error = "monitor-identity-unknown" });
                    if (!ValidAppliedForRestore(original, applied, identity))
                        throw new DisplayFailure("applied-layout-invalid", 0);
                    if (!Same(Semantics(current), Semantics(applied)) &&
                        !(allowPhysicalReturn && KnownPhysicalReturn(original, applied, current, identity)))
                        return Json(new { restored = false, deferred = false, conflict = true, error = "display-layout-changed" });
                }
                if (restoration == null)
                    restoration = Rebind(original, MergeRestoreCandidates(Query(QdcAllPaths), current), identity);
                Apply(restoration, delegate {
                    if (!Same(Semantics(current), Semantics(Query(QdcActivePaths))))
                        throw new DisplayFailure("display-layout-changed", 0);
                });
                bool restored = Same(Semantics(Query(QdcActivePaths)), Semantics(original));
                return Json(new { restored = restored, deferred = false, conflict = false,
                    error = restored ? null : "original-layout-not-applied" });
            }
            catch (Exception error)
            {
                DisplayFailure failure = error as DisplayFailure;
                return Json(new { restored = false, deferred = false, conflict = false,
                    error = failure == null ? "display-operation-failed" : failure.Code,
                    nativeErrorCode = failure == null ? 0 : failure.Native,
                    pathCount = failure == null ? null : failure.PathCount, modeCount = failure == null ? null : failure.ModeCount,
                    pathLimit = failure == null ? null : failure.PathLimit, modeLimit = failure == null ? null : failure.ModeLimit });
            }
        }

        // Structural fixture entry point: validates snapshots without invoking
        // any Windows display API. Useful for malformed/crash-journal checks.
        public static bool ValidateSnapshot(string snapshot)
        {
            try { Parse(snapshot); return true; } catch (Exception) { return false; }
        }
        public static bool ValidateOriginalSnapshot(string snapshot)
        {
            try { Parse(snapshot, true); return true; } catch (Exception) { return false; }
        }
        // Pure count guard used by both native allocation and fixtures. Active
        // snapshots retain their smaller persisted-layout bounds.
        public static bool ValidateQueryCounts(uint flags, uint pathCount, uint modeCount)
        {
            try { CheckQueryCounts(flags, pathCount, modeCount); return true; }
            catch (DisplayFailure) { return false; }
        }
        // Pure validation of the two permitted restore snapshots. Production
        // Restore also compares current/applied semantics before changing any
        // display, so subsequent user arrangement changes remain untouched.
        public static bool ValidateAppliedForRestore(string originalSnapshot, string appliedSnapshot, string monitorInstance)
        {
            try {
                return ValidAppliedForRestore(Parse(originalSnapshot, true), Parse(appliedSnapshot), CanonicalInstance(monitorInstance));
            } catch (Exception) { return false; }
        }
        public static bool CanDeferRestore(string originalSnapshot, string currentSnapshot, string monitorInstance, string code)
        {
            return CanDeferRestore(originalSnapshot, null, currentSnapshot, monitorInstance, code);
        }
        public static bool CanDeferRestore(string originalSnapshot, string appliedSnapshot, string currentSnapshot, string monitorInstance, string code)
        {
            try {
                if (!String.IsNullOrEmpty(appliedSnapshot)) Parse(appliedSnapshot);
                string identity = String.IsNullOrEmpty(monitorInstance) ? null : CanonicalInstance(monitorInstance);
                return CanDefer(Parse(originalSnapshot, true), Parse(currentSnapshot, true), identity, code);
            } catch (Exception) { return false; }
        }
        public static string ClassifyEmptyRestore(string originalSnapshot, string currentSnapshot, string monitorInstance)
        {
            try {
                NativeLayout original = Parse(originalSnapshot, true);
                if (original.Paths.Length != 0) throw new DisplayFailure("original-layout-not-empty", 0);
                string identity = String.IsNullOrEmpty(monitorInstance) ? null : CanonicalInstance(monitorInstance);
                return EmptyOriginalResult(Parse(currentSnapshot, true), identity);
            } catch (Exception) { return Json(new { restored = false, deferred = false, error = "layout-invalid" }); }
        }
        public static string CaptureWithoutFixture(string currentSnapshot, string monitorInstance)
        {
            string identity = String.IsNullOrEmpty(monitorInstance) ? null : CanonicalInstance(monitorInstance);
            return Serialize(Without(Parse(currentSnapshot, true), identity));
        }
        public static bool CanRestoreFromCandidates(string originalSnapshot, string candidateSnapshot, string currentSnapshot, string monitorInstance)
        {
            try {
                Layout saved = Serializer().Deserialize<Layout>(candidateSnapshot);
                if (saved == null || saved.schema != 1 || saved.pathCount < 0 || saved.modeCount < 0 ||
                    saved.pathCount > MaxCandidatePaths || saved.modeCount > MaxCandidateModes ||
                    saved.targetIdentities == null || saved.targetIdentities.Length != saved.pathCount) return false;
                NativeLayout available = new NativeLayout { Paths = Structures<DisplayPath>(saved.pathBytes, saved.pathCount),
                    Modes = Structures<Mode>(saved.modeBytes, saved.modeCount), Identities = saved.targetIdentities };
                string identity = String.IsNullOrEmpty(monitorInstance) ? null : CanonicalInstance(monitorInstance);
                Rebind(Parse(originalSnapshot), MergeRestoreCandidates(available, Parse(currentSnapshot, true)), identity);
                return true;
            } catch (Exception) { return false; }
        }
        public static string NativeSizes()
        {
            return Json(new { path = Marshal.SizeOf(typeof(DisplayPath)), mode = Marshal.SizeOf(typeof(Mode)),
                targetName = Marshal.SizeOf(typeof(TargetName)), sourceName = Marshal.SizeOf(typeof(SourceName)) });
        }
    }
}
