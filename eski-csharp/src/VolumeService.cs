using System;
using System.Runtime.InteropServices;

namespace DinamikAda
{
    /// <summary>Varsayilan hoparlorun ses duzeyini Core Audio ile okur/yazar; degisince Changed olayini verir.</summary>
    internal sealed class VolumeService
    {
        private IAudioEndpointVolume _endpoint;
        private string _deviceId;
        private DateTime _lastAcquire = DateTime.MinValue;
        private float _lastLevel = -1;
        private bool _lastMute;
        private bool _resetBaseline = true;

        public float Level { get; private set; }
        public bool Muted { get; private set; }
        public event Action Changed;

        public void Poll()
        {
            try
            {
                if (_endpoint == null || (DateTime.UtcNow - _lastAcquire).TotalSeconds > 3) Acquire();
                if (_endpoint == null) return;
                if (_endpoint.GetMasterVolumeLevelScalar(out float level) != 0) { _endpoint = null; return; }
                _endpoint.GetMute(out bool mute);
                bool changed = Math.Abs(level - _lastLevel) > 0.004f || mute != _lastMute;
                _lastLevel = level; _lastMute = mute;
                Level = level; Muted = mute;
                if (_resetBaseline) { _resetBaseline = false; return; }
                if (changed) Changed?.Invoke();
            }
            catch
            {
                _endpoint = null;
            }
        }

        private void Acquire()
        {
            _lastAcquire = DateTime.UtcNow;
            var enumerator = (IMMDeviceEnumerator)new MMDeviceEnumeratorCom();
            try
            {
                if (enumerator.GetDefaultAudioEndpoint(0 /*eRender*/, 1 /*eMultimedia*/, out IMMDevice device) != 0 || device == null)
                {
                    _endpoint = null;
                    return;
                }
                device.GetId(out string id);
                if (_endpoint != null && id == _deviceId)
                {
                    Marshal.ReleaseComObject(device);
                    return;
                }
                Guid iid = typeof(IAudioEndpointVolume).GUID;
                if (device.Activate(ref iid, 23 /*CLSCTX_ALL*/, IntPtr.Zero, out object o) != 0) { _endpoint = null; return; }
                if (_endpoint != null) Marshal.ReleaseComObject(_endpoint);
                _endpoint = (IAudioEndpointVolume)o;
                if (id != _deviceId) _resetBaseline = true; // cihaz degisti: yeni duzeyi "degisiklik" sayma
                _deviceId = id;
                Marshal.ReleaseComObject(device);
            }
            finally
            {
                Marshal.ReleaseComObject(enumerator);
            }
        }

        public void Step(float delta)
        {
            if (_endpoint == null) Poll();
            if (_endpoint == null) return;
            var ctx = Guid.Empty;
            float v = Math.Clamp(Level + delta, 0f, 1f);
            if (Muted && delta > 0) _endpoint.SetMute(false, ref ctx);
            _endpoint.SetMasterVolumeLevelScalar(v, ref ctx);
        }

        public void Set(float level)
        {
            if (_endpoint == null) Poll();
            if (_endpoint == null) return;
            var ctx = Guid.Empty;
            level = Math.Clamp(level, 0f, 1f);
            if (Muted && level > 0) _endpoint.SetMute(false, ref ctx);
            _endpoint.SetMasterVolumeLevelScalar(level, ref ctx);
        }

        public void ToggleMute()
        {
            if (_endpoint == null) Poll();
            if (_endpoint == null) return;
            var ctx = Guid.Empty;
            _endpoint.SetMute(!Muted, ref ctx);
        }

        [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
        private class MMDeviceEnumeratorCom { }

        [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        private interface IMMDeviceEnumerator
        {
            [PreserveSig] int EnumAudioEndpoints(int dataFlow, int stateMask, out IntPtr devices);
            [PreserveSig] int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice endpoint);
        }

        [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        private interface IMMDevice
        {
            [PreserveSig] int Activate(ref Guid iid, int clsCtx, IntPtr activationParams, [MarshalAs(UnmanagedType.IUnknown)] out object iface);
            [PreserveSig] int OpenPropertyStore(int access, out IntPtr store);
            [PreserveSig] int GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
            [PreserveSig] int GetState(out int state);
        }

        [ComImport, Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        private interface IAudioEndpointVolume
        {
            [PreserveSig] int RegisterControlChangeNotify(IntPtr notify);
            [PreserveSig] int UnregisterControlChangeNotify(IntPtr notify);
            [PreserveSig] int GetChannelCount(out uint count);
            [PreserveSig] int SetMasterVolumeLevel(float levelDb, ref Guid ctx);
            [PreserveSig] int SetMasterVolumeLevelScalar(float level, ref Guid ctx);
            [PreserveSig] int GetMasterVolumeLevel(out float levelDb);
            [PreserveSig] int GetMasterVolumeLevelScalar(out float level);
            [PreserveSig] int SetChannelVolumeLevel(uint channel, float levelDb, ref Guid ctx);
            [PreserveSig] int SetChannelVolumeLevelScalar(uint channel, float level, ref Guid ctx);
            [PreserveSig] int GetChannelVolumeLevel(uint channel, out float levelDb);
            [PreserveSig] int GetChannelVolumeLevelScalar(uint channel, out float level);
            [PreserveSig] int SetMute([MarshalAs(UnmanagedType.Bool)] bool mute, ref Guid ctx);
            [PreserveSig] int GetMute([MarshalAs(UnmanagedType.Bool)] out bool mute);
        }
    }
}
