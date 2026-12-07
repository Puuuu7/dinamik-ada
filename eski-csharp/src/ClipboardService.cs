using System;
using System.Collections.Generic;
using System.Collections.Specialized;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Windows;

namespace DinamikAda
{
    public sealed class ClipItem
    {
        public string Text { get; set; }
        public List<string> Files { get; set; }
        public DateTime Time { get; set; }

        public bool IsFiles => Files != null && Files.Count > 0;

        public bool SameAs(ClipItem o)
        {
            if (IsFiles != o.IsFiles) return false;
            return IsFiles ? Files.SequenceEqual(o.Files, StringComparer.OrdinalIgnoreCase) : Text == o.Text;
        }
    }

    /// <summary>Son 20 kopyalamayi (metin ve dosya) tutar; diskte bu Windows kullanicisina sifreli saklar.</summary>
    internal sealed class ClipboardService
    {
        public const int MaxItems = 20;
        private const int MaxTextLength = 20000;

        public List<ClipItem> Items { get; private set; } = new List<ClipItem>();
        public bool Enabled { get; set; } = true;
        public event Action Changed;

        private static string FilePath => Path.Combine(AppSettings.DataDir, "pano.dat");

        public void Load()
        {
            try
            {
                if (!File.Exists(FilePath)) return;
                var plain = Native.Dpapi(File.ReadAllBytes(FilePath), protect: false);
                if (plain == null) return;
                Items = JsonSerializer.Deserialize<List<ClipItem>>(Encoding.UTF8.GetString(plain)) ?? new List<ClipItem>();
            }
            catch
            {
                Items = new List<ClipItem>();
            }
        }

        private void Save()
        {
            try
            {
                Directory.CreateDirectory(AppSettings.DataDir);
                if (Items.Count == 0) { File.Delete(FilePath); return; }
                var cipher = Native.Dpapi(Encoding.UTF8.GetBytes(JsonSerializer.Serialize(Items)), protect: true);
                if (cipher != null) File.WriteAllBytes(FilePath, cipher);
            }
            catch { }
        }

        public void OnClipboardUpdate()
        {
            if (!Enabled) return;
            IDataObject data = null;
            for (int i = 0; i < 6 && data == null; i++)
            {
                try { data = Clipboard.GetDataObject(); }
                catch { Thread.Sleep(25); }
            }
            if (data == null) return;

            try
            {
                // Parola yoneticileri gibi uygulamalarin "gecmise alma" isaretlerine uy.
                if (data.GetDataPresent("ExcludeClipboardContentFromMonitorProcessing")) return;
                if (data.GetDataPresent("CanIncludeInClipboardHistory") &&
                    data.GetData("CanIncludeInClipboardHistory") is MemoryStream ms && ms.Length >= 4)
                {
                    var b = new byte[4];
                    ms.Read(b, 0, 4);
                    if (BitConverter.ToInt32(b, 0) == 0) return;
                }

                ClipItem item = null;
                if (data.GetDataPresent(DataFormats.FileDrop) && data.GetData(DataFormats.FileDrop) is string[] files && files.Length > 0)
                {
                    item = new ClipItem { Files = files.ToList() };
                }
                else if (data.GetDataPresent(DataFormats.UnicodeText) && data.GetData(DataFormats.UnicodeText) is string text &&
                         !string.IsNullOrWhiteSpace(text))
                {
                    item = new ClipItem { Text = text.Length > MaxTextLength ? text.Substring(0, MaxTextLength) : text };
                }
                if (item == null) return;

                item.Time = DateTime.Now;
                Items.RemoveAll(x => x.SameAs(item));
                Items.Insert(0, item);
                if (Items.Count > MaxItems) Items.RemoveRange(MaxItems, Items.Count - MaxItems);
                Save();
                Changed?.Invoke();
            }
            catch { }
        }

        public bool CopyBack(ClipItem item)
        {
            for (int i = 0; i < 6; i++)
            {
                try
                {
                    if (item.IsFiles)
                    {
                        var sc = new StringCollection();
                        sc.AddRange(item.Files.ToArray());
                        Clipboard.SetFileDropList(sc);
                    }
                    else
                    {
                        Clipboard.SetText(item.Text);
                    }
                    return true;
                }
                catch { Thread.Sleep(30); }
            }
            return false;
        }

        public void Remove(ClipItem item)
        {
            Items.Remove(item);
            Save();
            Changed?.Invoke();
        }

        public void Clear()
        {
            Items.Clear();
            Save();
            Changed?.Invoke();
        }
    }
}
