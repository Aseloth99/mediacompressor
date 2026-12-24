<div align="center">

# MediaSlim

**Fotoğraf, video ve sesler, kötü görünmeden olabildiğince küçük. Kendi bilgisayarınızda, hesapsız, sınırsız.**

![License: MIT](https://img.shields.io/badge/license-MIT-blue)
![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-B7410E?logo=rust&logoColor=white)
![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![Svelte 5](https://img.shields.io/badge/Svelte-5-FF3E00?logo=svelte&logoColor=white)

[English](README.md) | Türkçe

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mediacompressor-dark.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/mediacompressor-light.webp">
  <img src="docs/images/mediacompressor-dark.webp" alt="Her dosyanın ne kadar küçüleceğini gösteren liste ve yanında ayarlar" width="860">
</picture>

</div>

MediaSlim (2.0 sürümüne kadar adı Medya Sıkıştırıcı'ydı; dosyanın adı hâlâ `MediaCompressor.exe`) bir Windows masaüstü uygulamasıdır. Pencereye dosya ya da klasör bırakın; her satır, dosyanın ne kadar
küçüleceğini hemen söyler. **Başlat** deyin, bitsin. Asıl dosyalara dokunulmaz.

2. sürüm Rust ile baştan yazıldı (Tauri 2 ve Svelte 5 arayüzü). 1. sürümün ayarları olduğu gibi kalır.

> Bu sayfadaki görüntülerde uydurma dosya adları ve boyutlar var. Arayüz Türkçe ve İngilizcedir.

## Öne çıkanlar

- **Akıllı Kalite.** Tahmin edilecek bir sayı yok. Her fotoğraf, algısal bir puan
  ([SSIMULACRA 2](https://github.com/cloudinary/ssimulacra2)) farkın normal boyutta görülmediğini söyleyene kadar denenir;
  her videonun birkaç kısa parçası denenip puanlanır ve kalite o videoya göre seçilir. Üç düzey: Küçük, Dengeli, Kayıpsıza
  Yakın.
- **Başlamadan bilirsiniz.** Liste her dosyanın alacağı boyutu gösterir. Küçülmeyecek dosya işaretlenir ve olduğu gibi kalır.
- **Önce karşılaştırın.** Aslı ve sonucu tek çizginin iki yanında; fotoğraflar için de, oynayan bir video parçası için de,
  yakınlaştırarak. Öbür fotoğraf biçimlerinin boyutları yanda yazar; seçiminizi tek tıkla hepsine ya da yalnızca o dosyaya
  uygularsınız.
- **Hazır ayarlar**: WhatsApp, e-posta, Discord, Instagram, web, arşiv ve sizin kendi ayarlarınız.
- **Tutan boyut sınırı.** 10 MB, 20 MB, 64 MB ya da kendi sayınız: bit hızı, çözünürlük ve kare hızı buna göre seçilir.
- **Hızlı.** Videoları NVIDIA, AMD ya da Intel ekran kartı kodlar, kart yetiyorsa birkaçını aynı anda; fotoğraflar bütün
  işlemci çekirdeklerini kullanır. Kart yapamazsa işlemci kendiliğinden devralır.
  Bu sırada bilgisayarı kullanıyorsanız öteki programlara yol verir.
- **Küçültmekten fazlası.** Kırpın; videoyu GIF'e, hareketli WebP'ye ya da yalnızca sesine çevirin; HEIC'i JPEG'e, her şeyi
  WebP, AVIF ya da JPEG XL'e çevirin; konumu silin; HDR videoları sıradan ekranlarda doğru oynar hâle getirin.
- **İsterseniz kendiliğinden.** İzlenen klasör, Gezgin'in sağ tık menüsü ve *Bitince*: uyku ya da kapatma.
- **İki tasarım**, Neumorfik ve Cam; ikisi de açık, koyu ya da sistem temasında, on vurgu rengiyle.
- **Komut satırı**: betikler ve yapay zekâ araçları için (`--cli`, JSON Lines).

<div align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mediacompressor-dark-karsilastir.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/mediacompressor-light-karsilastir.webp">
  <img src="docs/images/mediacompressor-dark-karsilastir.webp" alt="Öncesi ve sonrası tek çizginin iki yanında; sağda öbür biçimler ve boyutları" width="860">
</picture>
</div>

## Özellikler

### Fotoğraf

| | |
|---|---|
| Okur | JPEG, PNG, WebP, HEIC / HEIF, AVIF, JPEG XL, BMP, TIFF |
| Yazar | Aynı biçim ya da JPEG, PNG, WebP, AVIF, JPEG XL. "Aynı biçim" seçiliyken HEIC, BMP ve TIFF JPEG olur. Ekran görüntüleri ve çizimler keskin kalır: JPEG'den iyiyse küçük bir PNG olurlar. |
| Kalite | Akıllı (üç düzey) ya da 1-100 arası bir sayı. Yeniden kodlayarak küçülmeyen JPEG, tek pikseline dokunulmadan daha sıkı paketlenir. |
| Boyut | En uzun kenar: 1080p'den 4K'ya, kendi sayınız ya da aslınınki. Hiçbir şey büyütülmez. |
| Üst veri | Hepsi kalsın, yalnızca konum silinsin ya da hepsi silinsin. Renk profili her zaman kalır, yön uygulanır. |

### Video

| | |
|---|---|
| Okur | MP4, MOV, MKV, AVI, M4V, WebM, WMV, FLV, MPEG, MTS / M2TS / TS, 3GP ve hareketli GIF |
| Kodek | H.264 (her yerde oynar), HEVC (daha küçük), AV1 (en küçük) |
| Kalite | Akıllı (üç düzey), bir kalite sayısı ya da sabit bit hızı |
| Boyut | 480p'den 4K'ya, kendi sayınız ya da aslınınki. En uzun kenarı sınırlar; dik çekilmiş telefon videosu biçimini korur |
| Kare hızı | En çok 60, 30, 25, 24 ya da kendi sayınız |
| Ses | Zaten küçükse aynen alınır; değilse seçtiğiniz bit hızında AAC; ya da kaldırılır |
| Sonuç | Video, yalnızca ses, GIF ya da hareketli WebP. Her dosyanınki ayrı olabilir |
| HDR | HEVC ve AV1'de korunur; H.264 için sıradan renklere doğru biçimde çevrilir |

### Ses

MP3, M4A, AAC, WAV, FLAC, OGG, Opus, WMA ve AIFF dosyaları AAC, MP3 ya da Opus olur, ya da aynı biçimde daha düşük bit
hızıyla kalır.

### Liste

| | |
|---|---|
| Ekleme | Sürükleyip bırakma, **Dosya Ekle**, **Klasör Ekle**, kopyalanan dosya ve görüntüler için Ctrl+V, ya da Gezgin'in sağ tık menüsü (başta kapalı) |
| Büyük listeler | Binlerce dosya sorun değil; arama, süzgeçler ve dört sıralama |
| Ayrı ayarlar | Boyut, biçim, kalite, ses ve kırpma tek tek dosyalar için verilebilir. *Yalnızca Bunları Başlat* dediğini yapar |
| Çalışırken | Duraklatın, sürdürün, bir dosyayı ya da hepsini durdurun, yeni dosya ekleyin. Kalan süre ölçülen hızdan hesaplanır |
| Bitince | Klasörü açın, sonuçları kopyalayın ya da pencereden dışarı sürükleyin, olmayanları yeniden deneyin |
| Nereye | Masaüstünde bir klasör, seçtiğiniz bir klasör, aslının yanına adına ek yapılarak ya da aslının yerine (aslı Geri Dönüşüm Kutusu'na gider) |

Sonuç, kendi adını ancak tamamlanınca alır. Aynı adda dosya varsa atlanır ya da numara verilir; nasıl isterseniz. Dosya
tarihleri korunabilir.

<div align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mediacompressor-dark-calisiyor.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/mediacompressor-light-calisiyor.webp">
  <img src="docs/images/mediacompressor-dark-calisiyor.webp" alt="Süren bir iş" width="860">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mediacompressor-dark-cam.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/mediacompressor-light-cam.webp">
  <img src="docs/images/mediacompressor-dark-cam.webp" alt="Cam tasarımı" width="860">
</picture>
</div>

## Kurulum

**Resmî sürüm.** `MediaCompressor.exe` dosyasını [macik.com.tr](https://macik.com.tr) adresinden indirin. Tek dosyadır,
kurulum istemez. Güncellemelerin yerine geçebilmesi için yazabildiğiniz bir klasöre koyun (örneğin Masaüstü). Microsoft Edge
WebView2 Çalışma Zamanı gerekir; Windows 11'de ve güncel Windows 10'da zaten vardır.

Her [GitHub sürümünde](https://github.com/Aseloth99/mediacompressor/releases/latest) bu deponun o etiketteki kaynağından
derlenmiş bir exe de bulunur. Güncellemelerini resmî sürümle aynı yerden alır.

**Katılımsız kurulum:** aynı exe `MediaCompressor-Katılımsız.exe` adıyla kaydedilirse (adında "Katılımsız" ya da
"Katilimsiz" geçmesi yeter) açılınca soru sormadan ve yönetici izni istemeden kendini geçerli kullanıcıya kurar:
`%LOCALAPPDATA%\Programs\MediaCompressor` klasörüne yerleşir, Başlat menüsü ve masaüstü kısayolu ile Ayarlar > Uygulamalar'da
bir kayıt alır; oradan kaldırılabilir (ya da `MediaCompressor.exe --kaldir`, sessiz kaldırma için `--sessiz`). Başka bir adla
taşınabilir uygulama olarak çalışır.

### ffmpeg

Fotoğraflar için başka bir şey gerekmez. Video ve sesleri [ffmpeg](https://ffmpeg.org) işler; bu depoda bulunmaz. Uygulama
`ffmpeg.exe` ve `ffprobe.exe` dosyalarını önce `PATH` üzerinde, sonra kendi klasöründe
(`%LOCALAPPDATA%\MediaCompressor\ffmpeg`) ve exe'nin yanında arar. Yoksa [gyan.dev](https://www.gyan.dev/ffmpeg/builds/)
adresindeki "release-essentials" derlemesini indirmeyi önerir ve yanında yayımlanan SHA-256 değeriyle doğrular. Siz
istemeden hiçbir şey inmez. O derlemelerin kendi lisans koşulları vardır.

Nerede ne durur:

| Ne | Nerede |
|---|---|
| Ayarlar | `%APPDATA%\MediaCompressor\config.json` (1. sürümle aynı dosya) |
| Günlük, yapıştırılan görüntüler, ffmpeg | `%LOCALAPPDATA%\MediaCompressor\` |
| Sonuçlar | Başka yer seçmezseniz Masaüstü'nde `sıkıştırılmış` (arayüz İngilizceyse `compressed`) |

### Klavye kısayolları

| Tuşlar | İş |
|---|---|
| `Ctrl+O`, `Ctrl+Shift+O` | Dosya ekle, klasör ekle |
| `Ctrl+V` | Kopyalananı ekle |
| `Ctrl+A`, `Delete` | Hepsini seç, seçilenleri listeden kaldır |
| `Ctrl+F` | Listede ara |
| `Ctrl+Enter` | Başlat |
| `Ctrl+,` | Ayarlar |
| `Ctrl+Q` | Çık (pencereyi kapatmak yalnızca gizler) |

## Güncellemeler ve duyurular

MediaSlim günde bir kez `https://macik.com.tr/api/updates/check` adresine yeni sürüm olup olmadığını sorar (Ayarlar →
Güncellemeler'den kapatabilir ya da **Güncellemeleri Denetle** ile kendiniz sorabilirsiniz). İstekte uygulamanın adı ve
sürümü bulunur, başka bir şey değil.

- İndirme adresi `https` olmalı ve `macik.com.tr`'ye ait olmalıdır; dosya bu işlemciye uygun bir Windows programı olmalı ve
  sunucunun gönderdiği SHA-256 değeriyle eşleşmelidir.
- Çalışan exe yerinde değiştirilir ve uygulama yeniden açılır. Yeni sürüm iki kez açılamazsa önceki geri gelir ve o sürüm bir
  daha önerilmez.
- **Güncellemeleri Otomatik Kur** açıkken güncelleme, hiçbir dosya küçültülmüyorken ve pencere kapalıyken kendiliğinden
  kurulur. Siz istemedikçe hiçbir güncelleme süren bir işi kesmez.

Sunucu bir duyuru da gönderebilir: pencerenin üstünde tek satır düz yazı; kapatınca bir daha gelmez.

## Komut satırı (betikler ve yapay zekâ için)

`MediaCompressor.exe --cli <komut> [seçenekler]` pencere açmadan çalışır: tepsi simgesi, bildirim ve güncelleme denetimi
yoktur. Standart çıktıdaki her satır bir JSON nesnesidir: ilerleme satırları `{"event":"progress",...}` ve en sonda tek bir
sonuç, `{"ok":true,...}` ya da `{"ok":false,"error":{"code":"...","message":"..."}}`. Anahtarlar İngilizcedir. Çıkış kodları:
`0` başarılı, `1` iş olmadı, `2` yanlış komut, seçenek ya da değer. `--result DOSYA` sonucu bir JSON dosyasına da yazar.

| Komut | Ne yapar |
| --- | --- |
| `compress <dosya veya klasör>... [seçenekler]` | Pencereyle aynı motor. `--profile`, `--level`, `--codec`, `--crf`, `--res`, `--fps`, `--image-format`, `--image-res`, `--image-quality`, `--audio-format`, `--make video\|audio\|gif\|webp`, `--trim BAŞ-SON`, `--target-size`, `--metadata`, `--gpu`, `--remove-audio`, `--subfolders`; nereye: `--out KLASÖR` ya da `--beside`, `--on-exists skip\|rename` |
| `estimate <dosya veya klasör>...` | Dosyalar bu seçeneklerle ne kadar küçülürdü; hiçbir şey yazılmaz |
| `probe <dosya>` | Süre, kodek, çözünürlük, bit hızı, HDR, ses kanalları |
| `profiles` | Hazır ayarlar ve tam değerleri |
| `encoders` | Bu bilgisayarda çalışan video kodlayıcıları |
| `install-ffmpeg` | ffmpeg yoksa indirir |
| `help [komut]` | Bütün komutlar, seçenekler ve örnekler, JSON olarak |
| `version` | Uygulamanın sürümü |

```powershell
PS> $r = .\MediaCompressor.exe --cli compress "D:\Tatil" --out D:\Kucuk --profile web | Select-Object -Last 1 | ConvertFrom-Json
PS> $r.ok
True
```

`cmd.exe` içinde sonucu beklemek için `start /wait` kullanın ya da çıktıyı yönlendirin. `Ctrl+C` işi temiz bitirir: yarım
dosyalar silinir ve sonuç `cancelled` der.

## Kaynaktan derleme

Gerekenler: Windows 10 ya da 11, [Rust](https://rustup.rs) (sürüm `rust-toolchain.toml` içinde yazar, rustup kendisi kurar;
Windows'taki her Rust programı gibi Visual Studio'nun C++ derleme araçlarını ister) ve [Node.js](https://nodejs.org) 22 ya da
yenisi. Görüntü kodlayıcıları C kaynaklarından derlenir; `PATH` üzerinde [NASM](https://www.nasm.us) varsa daha hızlı olan
yolları kullanırlar.

```powershell
git clone https://github.com/Aseloth99/mediacompressor.git
cd mediacompressor
npm ci
npm run build
cargo build --release -p mediacompressor --features custom-protocol
```

Program `target\release\mediacompressor.exe` olur. Geliştirirken `npm run tauri dev` arayüzü canlı yenilemeyle açar; tek başına
`npm run dev` arayüzü örnek verilerle tarayıcıda gösterir. Geliştirme derlemesi ayarlarını ve verilerini ayrı bir klasörde tutar ve
kendini hiç güncellemez.

Sınamalar:

```powershell
cargo test --workspace
npm run check
npm test
```

| Klasör | İçinde ne var |
|---|---|
| `crates/mc-core` | Ayarlar, hazır ayarlar, boyut sınırları, kalan süre, dosya adları |
| `crates/mc-image` | Fotoğraf okuma, puanlama ve yazma, üst veri |
| `crates/mc-video` | ffmpeg: inceleme, kodlayıcı seçenekleri, örnek parçalar ve puanları, HDR, GIF, sesler |
| `crates/mc-engine` | Liste ve çalışma |
| `src-tauri` | Uygulama: pencere, tepsi, bildirimler, Gezgin menüsü, güncellemeler, komut satırı |
| `src` | Arayüz (Svelte 5) |

## Lisans

[MIT](LICENSE)
