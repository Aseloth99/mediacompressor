<div align="center">

[English](README.md) | Türkçe

# MediaCompressor

**Telefon ve kameradan gelen fotoğraf ve videoları, FFmpeg ve isteğe bağlı ekran kartı kodlamasıyla paylaşıma ya da arşive uygun boyuta küçültür.**

![Lisans: MIT](https://img.shields.io/badge/lisans-MIT-green)
![Platform: Windows](https://img.shields.io/badge/platform-Windows-0078D6?logo=windows&logoColor=white)
![Python 3.13](https://img.shields.io/badge/python-3.13-3776AB?logo=python&logoColor=white)
![Arayüz: PyQt6](https://img.shields.io/badge/aray%C3%BCz-PyQt6-41CD52?logo=qt&logoColor=white)
![Motor: FFmpeg](https://img.shields.io/badge/motor-FFmpeg-007808?logo=ffmpeg&logoColor=white)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mediacompressor-dark.webp">
  <img alt="MediaCompressor ana penceresi: tamamlanmış fotoğraf ve video kuyruğu" src="docs/images/mediacompressor-light.webp" width="900">
</picture>

</div>

> Yukarıdaki pencerede uydurma dosya adları ve boyutlar var. Arayüz Türkçe ve İngilizce olarak sunulur; ekran görüntüsü Türkçedir.

## Öne Çıkanlar

- **Fotoğraf ve video tek kuyrukta.** Dosya ya da klasörleri bırakırsınız; her dosyanın kendi durumu ve boyut farkı görünür, iş sonunda toplam kazanç ve geçen süre yazılır.
- **Ayar yerine profil.** Dengeli (Önerilen), Hızlı Paylaşım, Yüksek Kalite ve Özel. Bir değeri elle değiştirdiğinizde profil kendiliğinden Özel'e geçer.
- **Paylaşım için boyut sınırı.** Discord (10 MB), E-posta (20 MB), WhatsApp (64 MB) ya da kendi sınırınız: her fotoğraf ve video sığacak şekilde sıkıştırılır; bit hızı, gerekirse çözünürlük buna göre seçilir.
- **H.264, HEVC ya da AV1 video.** H.264 çıktısı her zaman 8-bit 4:2:0'dır; iPhone HDR gibi 10-bit kaynaklar yaygın cihazlarda açılan dosyalara dönüşür. Video hiçbir zaman büyütülmez.
- **Ekran kartı çalışıyorsa ekran kartı, çalışmıyorsa işlemci.** NVIDIA NVENC, AMD AMF ve Intel QSV kendiliğinden algılanır; donanım denemesi başarısız olursa yeniden denenir, en sonunda işlemci kodlayıcısına geçilir.
- **Canlı önizleme ve karşılaştırma.** Kalite çubuğunu oynatırken sonucu görürsünüz; Boşluk tuşuna basılı tutarak orijinale geçersiniz.
- **Kırpma ve dosyaya özel istisna.** Videonun yalnızca bir bölümünü sıkıştırabilir, seçili dosyalara kendi çözünürlüğünü, kare hızını ya da ses ayarını verebilirsiniz.
- **İsterseniz konum gizli kalır.** Fotoğraf ve videolarda üst verinin tümünü koruyabilir, yalnızca GPS konumunu ya da hepsini silebilirsiniz.
- **Hiçbir şey ezilmez.** Çıktı önce geçici dosyaya yazılır, bitince asıl adına taşınır; çıkış klasöründe zaten var olan dosya atlanır. Orijinallere dokunulmaz, silinmez.

## Özellikler

### Video

| Ayar | Seçenekler |
| --- | --- |
| Girdi kapsayıcıları | `.mp4`, `.mov`, `.mkv`, `.avi`, `.m4v` |
| Kodek | H.264 (her yerde açılır), H.265 / HEVC (aynı kalitede daha küçük), AV1 (en küçük, yalnızca yeni cihazlar açar) |
| Kalite | Kalite değerine (CRF) bağlı otomatik bitrate ya da sabit bitrate (1500k, 2000k, 2500k, 4000k) |
| En Yüksek Çözünürlük | 720p, 1080p, 1440p, Orijinal ya da kendi yazdığınız değer. Yalnızca genişliği sınırlar; daha küçük video olduğu gibi kalır |
| Kare Hızı | Orijinal, 60, 30, 25 ya da 24 fps. Yalnızca düşürür |
| Ses | 96k, 128k ya da 192k; ya da sesi tamamen kaldırma |
| Hız | "Çok hızlı"dan "Daha yavaş"a; varsayılan "Yavaş" (daha iyi sıkıştırma) |
| Kırpma | Videoya sağ tık > **Kırp…**: başlangıç ve bitiş seçilir (iki uçtaki kare görünür), yalnızca o bölüm sıkıştırılır |
| Boyut sınırı | Discord 10 MB, E-posta 20 MB, WhatsApp 64 MB ya da kendi değeriniz (1 MB = 1.000.000 bayt). Sınır yalnızca bir tavandır: her video önce normal sıkıştırılır, sonuç sığıyorsa o kalır. Çıktı sınırı aşacak gibiyse (kodlamanın başında anlaşılır) videoya sığan bir bit hızı verilir; işlemcideki H.264 kodlayıcı iki geçiş yapar, diğerleri tek geçişten sonra boyutu denetler ve sonuç büyük çıkarsa daha düşük hızla yeniden dener. Bit hızı düştükçe çözünürlük basamak basamak iner (1080p, 720p, 480p, ...) ve kare hızı yarıya iner (60'tan 30'a, 50'den 25'e). Seçtiğiniz sabit bit hızı aşılmaz |
| Üst veri | Koru (çekim tarihi ve diğerleri kopyalanır), Konumu Sil (yalnızca GPS) ya da Tümünü Sil |

Kapsayıcı davranışı: uzantı korunur. `.avi` her zaman `.mp4` olur; AV1 seçilince `.mov` da `.mp4` olur, çünkü bu kapsayıcılar sonucu taşıyamaz. Çıktı kaynaktan küçük olmayacaksa orijinal kopyalanır (kırptıysanız, sesi kaldırdıysanız ya da üst verinin silinmesini istediyseniz kopyalanmaz).

### Resim

| Ayar | Seçenekler |
| --- | --- |
| Girdi biçimleri | JPEG, PNG, WebP, HEIC / HEIF, AVIF, JPEG XL |
| Kalite | Otomatik (dosya boyutuna göre seçilir) ya da sabit değer |
| En Büyük Boyut | 1920 px, 2400 px, 3840 px, Orijinal ya da kendi yazdığınız değer; en uzun kenara uygulanır |
| Çıktı biçimi | **Orijinal**: JPEG JPEG kalır, WebP WebP, AVIF AVIF, JPEG XL JPEG XL; HEIC / HEIF ve saydamlığı olmayan PNG dosyaları JPEG olur, saydamlığı olan PNG dosyaları PNG (palet) kalır. Ya da her fotoğrafı **JPEG**, **WebP**, **AVIF** veya **JPEG XL**'e dönüştürün; saydam alanlar JPEG'de beyaz olur, diğerlerinde saydam kalır |
| Boyut sınırı | Videolardaki sınırın aynısı: önce kalite düşürülür, yetmezse resim küçültülür |
| Üst veri | EXIF yönü uygulanır. **Koru**: EXIF ve ICC profili kalır (WebP ve AVIF çıktısında da EXIF yazılır). **Konumu Sil**: yalnızca GPS bilgisi silinir. **Tümünü Sil**: EXIF yazılmaz; renkler kaymasın diye ICC profili kalır. JPEG XL çıktısı EXIF taşımaz |

Canlı önizleme, bir kalite değerine karar vermeden önce aynı resmi JPEG, WebP, AVIF ve JPEG XL olarak karşılaştırabilir.

### Kuyruk ve Çalışma Akışı

| Özellik | Ayrıntı |
| --- | --- |
| Dosya ekleme | Sürükle-bırak, **Dosya** menüsü (**Dosya Seç…**, **Klasör Seç…**); alt klasörler isteğe bağlı. Ya da Dosya Gezgini'nde sağ tık > **Gönder > Medya Sıkıştırıcı** (Ayarlar'dan açılır); iş sürerken gönderilen dosyalar iş bitince eklenir |
| Kuyruk | Sürükleyerek sıralama, kuyruktan çıkarma (orijinal dosya silinmez), **Hatalıları Tekrar Dene**; pencere genişse iki sütun |
| İstisna | Seçili dosyalara sağ tık > **İstisna Uygula**: kendi çözünürlüğü, kare hızı ya da sesi (koru / kaldır). İş sürerken henüz başlamamış dosyalara da verilebilir |
| Kalan Süre | Dosya sayısına değil iş miktarına (bayt) göre tahmin edilir; resim ve video hızı ayrı ölçülür; ilk %1'den sonra gösterilir |
| Çıkış | Seçtiğiniz klasör ya da masaüstündeki `sıkıştırılmış` klasörü (arayüz İngilizceyse `compressed`) |
| Ayarlar | Çözünürlük, kodek, kalite, ses, kare hızı, hız, GPU ve diğer seçimler yeniden açılışta aynı kalır |
| Tepsi | Uygulama sistem tepsisinde yaşar; pencereyi kapatmak gizler. Tepsi menüsü: Göster/Gizle, Ayarlar, Tema, Dil, Çıkış. İş bitince masaüstü bildirimi verilir |
| Görünüm | Sistem, açık ya da koyu tema; birkaç vurgu rengi; Türkçe ve İngilizce |

### Güncelleme ve Duyurular

Otomatik denetim açıkken uygulama günde bir kez `macik.com.tr`'ye yeni sürüm olup olmadığını sorar. Varsa başlık çubuğunda ve tepsi menüsünde **Güncelle · vX** düğmesi çıkar; güncelleme indirilir, sunucunun verdiği SHA-256 sağlama toplamıyla doğrulanır, açılır ve yerinde değiştirilir. **Güncellemeleri Otomatik Kur** açıksa uygulama kullanılmıyorken bu arka planda olur. Yeni sürüm açılışta iki kez ölürse önceki sürüm geri getirilir ve o sürüm bir daha önerilmez. Sunucu ayrıca pencerenin üstünde gösterilen, kapatılabilen tek satırlık bir duyuru da gönderebilir.

İki anahtar da **Ayarlar**'dadır. Kaynaktan çalıştırdığınız ya da kendi derlediğiniz sürüm de aynı adrese bakar; bunu istemiyorsanız `src/core/app_info.py` içindeki `UPDATE_CHECK_URL` ve `UPDATE_ALLOWED_HOSTS` değerlerini değiştirin.

## Kurulum

### Hazır Çalıştırılabilir Dosya

Windows sürümünü **<https://macik.com.tr>** adresinden indirin. Tek bir `.exe`'dir; kurulum gerekmez.

Her [GitHub sürümünde](https://github.com/Aseloth99/mediacompressor/releases/latest) o sürümün etiketindeki kaynaktan derlenmiş bir exe de bulunur. Güncellemelerini resmî sürümle aynı kanaldan alır.

**Katılımsız kurulum:** aynı exe `MediaCompressor-Katılımsız.exe` adıyla kaydedilip (adında "Katılımsız" ya da "Katilimsiz" geçmesi yeter) açılınca programı bu kullanıcıya kurar; soru sormaz, yönetici izni istemez: `%LOCALAPPDATA%\Programs\MediaCompressor` klasörüne kopyalanır, Başlat menüsü ve masaüstü kısayolu ile Ayarlar > Uygulamalar'da bir kaydı olur, oradan kaldırılabilir (ya da `MediaCompressor.exe --kaldir`; sessiz kaldırma için `--sessiz` eklenir). Başka bir adla exe taşınabilir olarak çalışır.

### Kaynaktan

Python 3.13 gerekir (kodun geliştirildiği ve denendiği sürüm).

```powershell
git clone https://github.com/Aseloth99/mediacompressor.git
cd mediacompressor
py -3.13 -m pip install -r requirements.txt
py -3.13 main.py
```

`requirements.txt` yalnızca çalıştırılabilir dosya derlemek için gereken PyInstaller'ı da içerir.

### FFmpeg

FFmpeg bu deponun parçası değildir. Uygulama `ffmpeg` ve `ffprobe`'u önce `PATH`'te, sonra kendi veri klasöründe (`%LOCALAPPDATA%\MediaCompressor\ffmpeg`), uygulamanın yanında (`ffmpeg` ya da `ffmpeg\bin` alt klasörü dahil) ve macOS ile Linux'ta olağan kurulum konumlarında (Homebrew, `/usr/bin`, ...) arar.

- **Windows:** hiçbiri bulunmazsa bir şeritte **FFmpeg İndir** düğmesi çıkar. Düğme [gyan.dev](https://www.gyan.dev/ffmpeg/builds/) üzerinden "release-essentials" derlemesini alır, yanında yayımlanan SHA-256 dosyasıyla doğrular ve uygulamanın veri klasörüne kurar. Düğmeye basmadığınız sürece hiçbir şey indirilmez. Kendi FFmpeg'inizi `PATH`'e koyup **Yeniden Tara**'ya (`F5`) da basabilirsiniz.
- **macOS / Linux:** FFmpeg'i paket yöneticinizle kurun (`brew install ffmpeg`, `sudo apt install ffmpeg`, ...) ve **Yeniden Tara**'ya basın.

Resimler FFmpeg'siz çalışır; video için FFmpeg gerekir. İndirdiğiniz ya da kurduğunuz FFmpeg derlemelerinin kendi lisans koşulları vardır.

## Kullanım

1. Fotoğraf, video ya da klasörleri pencereye bırakın ya da **Dosya Seç** / **Klasör Seç**'i kullanın.
2. Bir profil seçin. Daha ince ayar için **Gelişmiş Ayarlar**'ı (bitrate, kalite, hız, ses, kare hızı, GPU) açın ya da ana ekrandan kodeği ve çözünürlükleri ayarlayın.
3. Çıkış klasörüne bakın, sonra **Sıkıştırmayı Başlat**'a basın. **Durdur** işi bitirir; tamamlanmış dosyalar kalır.
4. İş bitince **Çıktıyı Aç** sonuçları gösterir; **Hatalıları Tekrar Dene** başarısız dosyaları yeniden kuyruğa alır.

Kuyruktaki bir dosyaya sağ tıklayınca **Canlı Önizleme / Karşılaştır**, **Kırp…** (videolar), **İstisna Uygula**, **Klasörde Göster** ve **Dosyayı Aç** çıkar.

Komut satırı: `MediaCompressor.exe --minimized` (ya da `py -3.13 main.py --minimized`) tepside gizli başlatır. **Açılışta Başlat** bunu kullanır. İkinci bir kopya açılırsa çalışan kopya öne gelir. Betikler için [Komut satırı](#komut-satırı-betikler-ve-yapay-zekâ-için) bölümüne bakın.

### Klavye Kısayolları

| Kısayol | İşlev |
| --- | --- |
| `Ctrl+O` | Dosya seç |
| `Ctrl+Shift+O` | Klasör seç |
| `Ctrl+,` | Ayarlar |
| `F1` | Hakkında |
| `F5` | FFmpeg'i yeniden tara |
| `Ctrl+Q` | Çıkış (pencerenin kapatma düğmesi ve `Alt+F4` tepsiye gizler) |
| `Delete` / `Backspace` | Seçili kuyruk girdilerini çıkar |
| `Space` (basılı tutulur, önizlemede) | Sıkıştırılmış sonuç yerine orijinali göster |

### Ayarlar

| Nerede | Seçenek |
| --- | --- |
| Ayarlar | Dil (Otomatik, Türkçe, English), Tema (Sistem, Koyu, Açık), Renk |
| Ayarlar | Açılışta Başlat (varsayılan kapalı), Bildirimleri Göster, Gönder Menüsünde Göster (varsayılan kapalı) |
| Ayarlar | Güncellemeleri Otomatik Kontrol Et, Güncellemeleri Otomatik Kur, Kontrol Et |
| Ana pencere | Profil, Boyut Sınırı, Dosya Türü, Çıkış Klasörü, Video ve Resim sınırları, Video Kodeği, Resim Biçimi, Bitince Klasörü Aç |
| Gelişmiş Ayarlar | Bitrate, Kalite (CRF), İşleme Hızı, Ses, Kare Hızı (FPS), GPU, Üst Veri, Sesi Kaldır (Sessiz Video), Alt Klasörleri İşle (Sıkıştırılmış Hariç), Resim Kalitesi Otomatik |

Ayarlar `%APPDATA%\MediaCompressor\config.json` dosyasındadır; günlükler ve çökme kayıtları `%LOCALAPPDATA%\MediaCompressor\logs` içindedir. macOS ve Linux'ta uygulama `~/Library/Application Support` ile `~/Library/Logs` ya da XDG klasörlerini kullanır.

## Komut satırı (betikler ve yapay zekâ için)

`MediaCompressor.exe --cli <komut> [seçenekler]` aynı sıkıştırma motorunu pencere açmadan çalıştırır: tepsi simgesi, bildirim ve güncelleme denetimi yoktur; pencerede kaydedilen ayarlar ne kullanılır ne değiştirilir. Pencere açıkken de çalışır. Kaynaktan: `py -3.13 main.py --cli <komut>`.

stdout'taki her satır tek bir JSON nesnesidir: ilerleme satırları `{"event":"progress",...}` ve en sonda tek bir sonuç, `{"ok":true,...}` ya da `{"ok":false,"error":{"code":"...","message":"..."}}`. Anahtarlar İngilizcedir. Çıkış kodları: `0` başarılı, `1` iş başarısız, `2` yanlış komut, seçenek ya da değer. `--result DOSYA` sonucu ayrıca bir JSON dosyasına yazar.

| Komut | Ne yapar |
| --- | --- |
| `compress <dosya ya da klasör>...` | Fotoğraf ve videoları sıkıştırır. Seçenekler: `--profile fast\|balanced\|quality`, `--out KLASÖR`, `--codec h264\|hevc\|av1`, `--crf N`, `--res 720p\|1080p\|1440p\|original`, `--image-res 1920\|2400\|3840\|original`, `--image-quality N`, `--gpu auto\|cpu\|nvenc\|amf\|qsv`, `--remove-audio`, `--subfolders`, `--target-size discord\|email\|whatsapp\|25MB\|500KB`, `--image-format original\|jpeg\|webp\|avif\|jxl`, `--metadata keep\|strip-location\|strip-all` |
| `probe <dosya>` | Dosyanın süresi, kodeği, çözünürlüğü, bit hızı ve boyutu |
| `profiles` | Her profilin birebir ayarları |
| `encoders` | Bu bilgisayarda çalışan GPU ve CPU video kodlayıcıları |
| `help [komut]` | Tüm komutlar, seçenekler ve örnekler (JSON) |
| `version` | Uygulama sürümü |

```powershell
PS> $r = .\MediaCompressor.exe --cli compress "D:\Telefon" --subfolders --out "D:\Kucuk" | Select-Object -Last 1 | ConvertFrom-Json
PS> $r.ok, $r.totals.ok, $r.totals.saved_percent
True
12
76.7
```

`files` içindeki her dosya giriş ve çıkış yolunu, boyutları, `ratio` (çıkış / giriş) değerini ve videolarda kullanılan kodlayıcıyı bildirir; iş sürerken `file_progress` satırları yüzdeyi ve kalan süreyi taşır. `--out` verilmezse çıktı Masaüstündeki, sistem dilinde adlandırılan `sıkıştırılmış` (sistem İngilizceyse `compressed`) klasörüne gider (pencere kendi arayüz dilini kullanır); `--out` bir kaynağın klasörü olamaz. Çıktısı zaten olan dosya atlanır, üzerine yazılmaz; iki girdi aynı çıktı adını paylaşmaz (ikincisi `a (png).jpg` ya da `x (2).jpg` olur). Videolar FFmpeg ister, fotoğraflar istemez. stdout'taki ASCII dışı karakterler `\uXXXX` kaçışıyla yazılır; Windows PowerShell 5.1 de doğru okur. `cmd.exe`'de kabuğun sonucu beklemesi için `start /wait` kullanın ya da çıktıyı bir boruya verin. İşi durdurmak için süreci sonlandırın ya da terminalde `Ctrl+C`'ye basın: yarım yazılan dosya silinir ve sonuç `cancelled` bildirir.

## Mimari

```
mediacompressor/
├── main.py                  giriş noktası: tek kopya kilidi, tema, tepsi, güncelleme denetçisi
├── MediaCompressor.spec     PyInstaller tanımı (Windows, tek dosya, pencereli)
├── pack_dist.py             dist\MediaCompressor.exe dosyasını dist\MediaCompressor.zip içine paketler
├── version_info.txt         Windows sürüm kaynağı (bir test app_info.VERSION ile eşitliğini denetler)
├── requirements.txt
├── assets/icons/            uygulama simgesi
├── docs/images/             README ekran görüntüleri
├── src/
│   ├── cli.py               komut satırı (--cli): compress, probe, profiles, encoders
│   ├── core/                sıkıştırma motoru
│   │   ├── app_info.py          ad, sürüm, güncelleme adresi, klasör adları
│   │   ├── ffmpeg_manager.py    FFmpeg'i bul / indir (SHA-256 denetimli)
│   │   ├── gpu_detector.py      NVENC, AMF, QSV, VAAPI, VideoToolbox sondajı ve yedek yollar
│   │   ├── video_compressor.py  FFmpeg komutu kurma, ilerleme ayrıştırma, GPU'dan CPU'ya düşme
│   │   ├── image_compressor.py  Pillow / piexif hattı (JPEG, PNG, WebP, HEIC, AVIF, JPEG XL)
│   │   ├── job_manager.py       JobWorker: kuyruğu çalıştırır, paralel resim, dosyaya özel istisna
│   │   ├── profiles.py          profil ve çözünürlük tabloları (pencere ve komut satırı)
│   │   ├── target_size.py       boyut sınırları: hazır değerler, hedef boyut için bit hızı / çözünürlük / kare hızı planı
│   │   ├── atomic_output.py     geçici dosya + yeniden adlandırma ile yazma
│   │   ├── eta.py               iş miktarına göre kalan süre tahmini
│   │   └── workers.py           arka plan işçisi tabanı ve güvenli kapanış
│   ├── gui/                 PyQt6 arayüzü
│   │   ├── main_window.py       ana pencere, profiller, ayar toplama, güncelleme akışı
│   │   ├── queue_panel.py       kuyruk listesi ve sağ tık menüsü
│   │   ├── preview_dialog.py    canlı önizleme ve karşılaştırma
│   │   ├── trim_dialog.py       video kırpma
│   │   ├── advanced_dialog.py, settings_dialog.py, update_dialog.py, about_dialog.py
│   │   ├── title_bar.py, chrome_dialog.py, message_box.py   çerçevesiz pencereler ve özel mesaj kutuları
│   │   ├── tray.py, notice_bar.py, drop_zone.py, icons.py, path_label.py, res_combo.py
│   └── utils/               ortak yardımcılar
│       ├── cli_io.py            --cli altyapısı: JSON Lines çıktı, argüman ayrıştırma, konsola bağlanma
│       ├── config.py            ayar dosyası (atomik kayıt, bozuk dosya karantinaya alınır)
│       ├── locales.py           Türkçe / İngilizce metinler
│       ├── theme_manager.py     açık / koyu temalar ve vurgu renkleri
│       ├── updater.py, update_installer.py, self_update.py, remote_notice.py   güncelleme akışı ve duyurular
│       ├── startup.py, autostart_unix.py   açılışta başlatma (Windows Run anahtarı, LaunchAgent, XDG autostart)
│       ├── send_to.py           Dosya Gezgini Gönder kısayolu (oluşturma, silme, taşınan exe'yi izleme)
│       ├── instance_message.py, instance_link.py   ikinci başlatma: kullanıcıya özel kanal, yollar çalışan kopyaya iletilir ve onaylanır
│       ├── process.py, notify.py, helpers.py, logger.py, crashlog.py, platform_utils.py, timecode.py
└── tests/                   unittest paketi (ekransız Qt)
```

```mermaid
flowchart LR
    M[main.py] --> W[MainWindow]
    W --> Q[QueuePanel]
    W -->|ayar sözlüğü| J[JobWorker]
    C["cli.py (--cli)"] -->|ayar sözlüğü| J
    J --> I[ImageCompressor<br/>Pillow]
    J --> V[VideoCompressor]
    V --> G[GpuDetector]
    V --> F[(ffmpeg süreci)]
    W --> U[UpdateChecker / UpdateInstaller]
    U --> S[self_update]
```

## Çalıştırılabilir Dosyayı Derleme

Tanım dosyası Windows'u hedefler. Deponun kök klasöründen:

```powershell
py -3.13 -m pip install -r requirements.txt
py -3.13 -m PyInstaller MediaCompressor.spec --noconfirm --clean
py -3.13 pack_dist.py
```

PyInstaller komutu `dist\MediaCompressor.exe` üretir. `pack_dist.py` isteğe bağlıdır: çalıştırılabilir dosyayı, uygulama içi güncelleyicinin açtığı paket düzeniyle `dist\MediaCompressor.zip` içine koyar. Sürümü `src/core/app_info.py` ve `version_info.txt` içinde birlikte değiştirin; bir test ikisinin eşit olduğunu denetler.

## Testler

```powershell
$env:QT_QPA_PLATFORM = "offscreen"
py -3.13 -X utf8 -m unittest discover -s tests
```

Testler gerçek ayarlarınıza dokunmaz: `tests/_support.py` profil klasörlerini geçici bir dizine yönlendirir. Birkaç test, kuruluysa gerçek bir FFmpeg kullanır, değilse atlanır. Yalnızca Windows'ta çalışan bir test, mesaj kutusu yerleşimini denetlemek için ekranın çok dışında gerçek pencereler açar; atlamak için `MB_SKIP_REAL=1` verin. `tests/test_cli_exe.py`, `MC_CLI_EXE` derlenmiş bir exe'yi gösterdiğinde onu uçtan uca dener, yoksa atlanır.

## Platform Desteği

Windows birincil ve düzenli kullanılan tek platformdur. macOS ve Linux kod yolları (VideoToolbox ve VAAPI kodlayıcıları, LaunchAgent ve XDG ile açılışta başlatma, yerel bildirimler, FFmpeg arama) birim testleriyle kapsanır ama o sistemlerde hiç çalıştırılmamıştır; deneysel sayın.

## Lisans

Kaynak kod [MIT Lisansı](LICENSE) ile yayımlanmıştır.

Arayüz, GPL-3.0 ya da ticari lisansla sunulan PyQt6'yı kullanır. Buradaki kaynak kod MIT'tir; PyQt6 içeren ikililer dağıtırken bu ikililer için PyQt6'nın lisans koşulları geçerlidir. Pillow, piexif, pillow-heif, pillow-avif-plugin, imagecodecs ve NumPy kendi lisanslarını korur. FFmpeg ayrı bir programdır, kendi lisansı vardır ve pakete dahil değildir.
