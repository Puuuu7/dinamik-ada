using System;
using System.Collections.Generic;
using System.Net.NetworkInformation;

namespace DinamikAda
{
    /// <summary>Saniyede bir islemci, bellek ve ag hizini olcer; son 40 olcumu tutar.</summary>
    internal sealed class StatsService
    {
        public const int HistoryLength = 40;
        private long _idle, _kernel, _user;
        private long _rx, _tx;
        private DateTime _netTime;

        public double Cpu { get; private set; }      // 0..1
        public double Memory { get; private set; }   // 0..1
        public double Down { get; private set; }     // bayt/sn
        public double Up { get; private set; }       // bayt/sn

        public readonly List<double> CpuHistory = new List<double>();
        public readonly List<double> MemoryHistory = new List<double>();
        public readonly List<double> NetHistory = new List<double>();

        public void Sample()
        {
            if (Native.GetSystemTimes(out long idle, out long kernel, out long user))
            {
                long di = idle - _idle, dk = kernel - _kernel, du = user - _user;
                if (_kernel != 0 && dk + du > 0) Cpu = Math.Clamp(1.0 - (double)di / (dk + du), 0, 1);
                _idle = idle; _kernel = kernel; _user = user;
            }

            var m = new Native.MEMORYSTATUSEX { dwLength = (uint)System.Runtime.InteropServices.Marshal.SizeOf<Native.MEMORYSTATUSEX>() };
            if (Native.GlobalMemoryStatusEx(ref m) && m.ullTotalPhys > 0)
                Memory = 1.0 - (double)m.ullAvailPhys / m.ullTotalPhys;

            try
            {
                long rx = 0, tx = 0;
                foreach (var nic in NetworkInterface.GetAllNetworkInterfaces())
                {
                    if (nic.OperationalStatus != OperationalStatus.Up) continue;
                    if (nic.NetworkInterfaceType == NetworkInterfaceType.Loopback || nic.NetworkInterfaceType == NetworkInterfaceType.Tunnel) continue;
                    var st = nic.GetIPStatistics();
                    rx += st.BytesReceived; tx += st.BytesSent;
                }
                var now = DateTime.UtcNow;
                if (_netTime != default)
                {
                    double secs = Math.Max(0.2, (now - _netTime).TotalSeconds);
                    Down = Math.Max(0, (rx - _rx) / secs);
                    Up = Math.Max(0, (tx - _tx) / secs);
                }
                _rx = rx; _tx = tx; _netTime = now;
            }
            catch { }

            Push(CpuHistory, Cpu);
            Push(MemoryHistory, Memory);
            Push(NetHistory, Down + Up);
        }

        private static void Push(List<double> list, double v)
        {
            list.Add(v);
            if (list.Count > HistoryLength) list.RemoveAt(0);
        }

        public static string FormatRate(double bytesPerSec)
        {
            if (bytesPerSec >= 1024 * 1024) return (bytesPerSec / (1024 * 1024)).ToString("0.0") + " MB/s";
            return (bytesPerSec / 1024).ToString("0") + " KB/s";
        }
    }
}
