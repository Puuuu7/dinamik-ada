# Dinamik Ada

Windows için ekranın üst ortasında duran küçük bir ada: müzik, ses, zamanlayıcı, pano geçmişi ve dosya rafı tek yerde.

<p align="center"><img src="docs/demo.gif" alt="Dinamik Ada: sekmeler sırayla" width="500"></p>

<p align="center"><img src="docs/sekmeler.png" alt="Müzik, pano, raf, zamanlayıcı, sistem ve ayarlar sekmeleri" width="900"></p>

## Kurulum

[Releases](https://github.com/Puuuu7/dinamik-ada/releases/latest) sayfasından `DinamikAda-Setup.exe` dosyasını indirip çalıştırın ve **Kur**'a basın.

- Yönetici izni istemez. Program `%LOCALAPPDATA%\Programs\DinamikAda` klasörüne kurulur.
- Başlat menüsüne kısayol eklenir. İsterseniz masaüstüne de eklenir.
- "Windows açılırken başlat" seçeneği varsayılan olarak açıktır.
- **Kaldırma:** Ayarlar > Uygulamalar listesinde "Dinamik Ada"yı seçin ya da kurulum dosyasını yeniden açıp **Kaldır**'a basın.
- **Güncelleme:** Yeni kurulum dosyasını açıp **Güncelle**'ye basın. Çalışan ada önce kapatılır.
- Kurulum dosyası tek parçadır ve yaklaşık 0,5 MB'tır; ayrıca bir şey kurmanız gerekmez. Eski (.NET) sürümün yerine kurulur, ayarlar, raf ve pano geçmişi korunur.

## Özellikler

| | |
|---|---|
| **Müzik** | Spotify, tarayıcı, Medya Oynatıcı gibi Windows'a medya bilgisi veren her uygulamayla çalışır. Kapak, başlık, sanatçı ve ilerleme çubuğu gösterir. Çubuğa tıklayıp sarabilirsiniz. Oynat/duraklat, önceki/sonraki ve karıştır düğmeleri vardır. Müzik çalarken adada kapak ve kapağın renginde oynayan çubuklar görünür. |
| **Ses** | Ses düzeyi değişince (ses tuşları vb.) ada düzeyi gösterir. Müzik sayfasında ve sade menüde ses çubuğu ve sessiz düğmesi vardır. |
| **Zamanlayıcı** | 1, 3, 5, 10, 15 ve 30 dakika seçenekleri vardır. Süreye +1 dk eklenebilir, duraklatılabilir, iptal edilebilir. Kalan süre küçük adada görünür. Süre dolunca sesli uyarı verir. |
| **Pano geçmişi** | Son 20 kopyalamayı (metin ve dosya) tutar. Birine tıklayınca yeniden kopyalanır. Geçmiş, yalnızca sizin Windows hesabınızın açabileceği şekilde şifreli saklanır. Parola yöneticilerinin "geçmişe alma" işaretine uyar. |
| **Raf** | Adaya dosya sürükleyip bırakın, sonra oradan istediğiniz yere sürükleyin. Çift tıklayınca dosya açılır. |
| **Sistem** | İşlemci, bellek ve ağ hızını küçük grafiklerle gösterir. |
| **Ayarlar** | Hap ya da çentik görünümü, üzerine gelince açılma, sade açılır menü, kendiliğinden gizleme, tam ekranda gizleme, müzik etkinliği, ses göstergesi, pano geçmişi, taşınabilirlik ve Windows ile başlatma. Windows 10 ve 11'de çalışır. |
| **Sekmeler** | Ayarlar > Sekmeler: simgeye tıklayınca sekme gizlenir/gösterilir, oklarla sırası değişir. |
| **Sade açılır menü** | Açıkken, üzerine gelince yalnızca müzik ve ses denetimi olan küçük bir panel açılır. Tıklayınca tam menü açılır. |
| **Taşınabilir** | Ayarlardan açılır. Açıkken adayı boş bir yerinden (örneğin başlık satırından) sürükleyip ekranda istediğiniz yere koyabilirsiniz; yeri hatırlanır. Çift tıklayınca ya da ekranın üst ortasına sürükleyince yerine döner. Kapalıyken ada hep üst ortadadır. |
| **Kendiliğinden gizle** | Ada ekranın üstüne saklanır, müzik çalarken de. İmleci ekranın en üstüne, ortaya götürünce iner. Şarkı değişince, ses değişince ya da süre dolunca kısa süre görünür. |

Adanın üzerine gelince açılır, imleç çekilince kapanır. Hap görünümünde ada ile ekranın üst kenarı arasındaki boşluk da adaya dahildir: imleci ekranın en üstüne atmanız yeterli. Görev çubuğundaki simgeye sağ tıklayarak ayarlara ulaşabilir ya da adayı kapatabilirsiniz.
Tam ekran oyun, video ve F11 tarayıcı pencerelerinde ada gizlenir.

## Kaynaktan derleme

Rust (stable, MSVC) ve Visual Studio C++ derleme araçları gerekir:

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1
```

Çıktı `dist\DinamikAda-Setup.exe` olur. Geliştirirken adayı kurmadan çalıştırmak için exe'yi `--run` ile başlatın.

## Dosyalar

- `rust\src\island.rs`: adanın kendisi (küçük haller, sade menü, açık menü ve sekmeler, fare, gizleme, tam ekran, tepsi simgesi).
- `rust\src\gfx.rs`: Direct2D/DirectWrite çizimi ve saydam pencere.
- `rust\src\media.rs`: Windows medya oturumları (kendi iş parçacığında, olaylarla).
- `rust\src\volume.rs`: ses düzeyi (Core Audio).
- `rust\src\clip.rs`: pano geçmişi (DPAPI ile şifreli).
- `rust\src\stats.rs`: işlemci, bellek ve ağ ölçümü.
- `rust\src\ole.rs`: rafa sürükle-bırak.
- `rust\src\settings.rs`: ayarlar (güvenli kayıt, yedek: `ayarlar.json.bak`).
- `rust\src\installer.rs`, `rust\src\setup.rs`: kurulum, güncelleme ve kaldırma.
- `eski-csharp\`: önceki C#/WPF sürümü (artık kullanılmıyor).
- `tools\make-icon.ps1`: simgeyi üretir.