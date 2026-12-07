using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;

namespace DinamikAda
{
    public sealed class AppSettings
    {
        /// <summary>"pill" (hap, ekranin ustunde yuzer) ya da "notch" (centik, ekranin kenarina yapisik).</summary>
        public string Style { get; set; } = "pill";
        public bool ExpandOnHover { get; set; } = true;
        public bool VolumeHud { get; set; } = true;
        public bool MediaActivity { get; set; } = true;
        public bool HideInFullscreen { get; set; } = true;
        public bool ClipboardHistory { get; set; } = true;
        public bool AutoHide { get; set; } = false;
        public bool MinimalHover { get; set; } = false;
        public List<string> Shelf { get; set; } = new List<string>();

        /// <summary>Sekmelerin sirasi (hepsi) ve gizlenenler.</summary>
        public List<string> TabOrder { get; set; } = new List<string>(AllTabs);
        public List<string> HiddenTabs { get; set; } = new List<string>();

        public static readonly string[] AllTabs = { "home", "timer", "clip", "shelf", "stats" };

        /// <summary>Eski ya da bozuk kayitlarda eksik sekmeleri tamamlar, bilinmeyenleri atar.</summary>
        public void Normalize()
        {
            TabOrder ??= new List<string>();
            HiddenTabs ??= new List<string>();
            Shelf ??= new List<string>();
            Style ??= "pill";
            TabOrder = TabOrder.Where(t => AllTabs.Contains(t)).Distinct().ToList();
            foreach (var t in AllTabs) if (!TabOrder.Contains(t)) TabOrder.Add(t);
            HiddenTabs = HiddenTabs.Where(t => AllTabs.Contains(t)).Distinct().ToList();
        }

        public static string DataDir =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "DinamikAda");

        private static string FilePath => Path.Combine(DataDir, "ayarlar.json");
        private static string BackupPath => FilePath + ".bak";
        private static readonly object Gate = new object();

        private static AppSettings TryRead(string path)
        {
            try
            {
                if (!File.Exists(path)) return null;
                string text = File.ReadAllText(path);
                if (string.IsNullOrWhiteSpace(text)) return null;
                return JsonSerializer.Deserialize<AppSettings>(text);
            }
            catch { return null; }
        }

        /// <summary>
        /// Ayarlari okur. Ana dosya bozuksa yedekten okur; ikisi de bozuksa varsayilanlarla baslar
        /// ama bozuk dosyayi ezmeden once bir kopyasini saklar.
        /// </summary>
        public static AppSettings Load()
        {
            lock (Gate)
            {
                var s = TryRead(FilePath) ?? TryRead(BackupPath);
                if (s == null)
                {
                    if (File.Exists(FilePath))
                    {
                        try { File.Copy(FilePath, FilePath + ".bozuk-" + DateTime.Now.ToString("yyyyMMdd-HHmmss"), true); } catch { }
                    }
                    s = new AppSettings();
                }
                s.Normalize();
                return s;
            }
        }

        /// <summary>Once gecici dosyaya yazar, sonra yerine koyar: yarim kalan yazma ayarlari silemez.</summary>
        public void Save()
        {
            lock (Gate)
            {
                try
                {
                    Directory.CreateDirectory(DataDir);
                    string json = JsonSerializer.Serialize(this, new JsonSerializerOptions { WriteIndented = true });
                    string tmp = FilePath + ".tmp";
                    File.WriteAllText(tmp, json);
                    if (File.Exists(FilePath))
                        File.Replace(tmp, FilePath, BackupPath, true);
                    else
                        File.Move(tmp, FilePath);
                }
                catch (Exception ex)
                {
                    try { File.AppendAllText(Path.Combine(DataDir, "hata.log"), $"[{DateTime.Now:yyyy-MM-dd HH:mm:ss}] Ayar kaydi: {ex.Message}\r\n"); } catch { }
                }
            }
        }
    }
}
