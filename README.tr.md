# PoB Redux

[English](README.md) · **Türkçe**

[![Latest release](https://img.shields.io/github/v/release/pobredux/pob-redux?style=flat-square&label=release)](../../releases/latest)
[![Downloads](https://img.shields.io/github/downloads/pobredux/pob-redux/total?style=flat-square&label=downloads)](../../releases)
[![AUR](https://img.shields.io/aur/version/pob-redux-bin?style=flat-square&label=AUR)](https://aur.archlinux.org/packages/pob-redux-bin)
[![License: MIT](https://img.shields.io/badge/license-MIT-2a2a30?style=flat-square)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-2a2a30?style=flat-square)

Path of Exile 1 ve 2 build'lerini planlamak için bir masaüstü uygulaması. Path of Building Community'nin
kendi hesaplama kodunu çalıştırır; bu yüzden her sayı Path of Building ile aynıdır ve aynı build
dosyalarını açar.

[![PoB Redux: Path of Exile 1 ve 2 için Path of Building'e yeni bir arayüz](https://pobredux.com/assets/og.png)](https://pobredux.com)

## İndirme

[pobredux.com](https://pobredux.com) sisteminize uygun dosyayı seçer. Tüm dosyalar
[Releases](../../releases/latest) sayfasında da bulunur.

| Sistem | Dosya | Kurulum |
|---|---|---|
| Windows 10 veya 11 | `PoB.Redux_<version>_x64-setup.exe` | Çalıştırın. Yalnızca sizin kullanıcınız için kurulur; Windows'ta WebView2 yoksa onu da indirir. |
| macOS, Apple Silicon | `PoB.Redux_<version>_aarch64.dmg` | Uygulamayı Applications klasörüne sürükleyin. Bkz. [macOS uygulamayı açmıyor](#macos-uygulamayı-açmıyor). |
| Arch Linux | AUR'da [`pob-redux-bin`](https://aur.archlinux.org/packages/pob-redux-bin) | `yay -S pob-redux-bin` veya `paru -S pob-redux-bin` |
| Fedora, openSUSE | `PoB.Redux-<version>-1.x86_64.rpm` | Paket yöneticinizle kurun. |
| Debian, Ubuntu | `PoB.Redux_<version>_amd64.deb` | Paket yöneticinizle kurun. |
| Diğer Linux dağıtımları | `PoB.Redux_<version>_amd64.AppImage` | Dosyaya `chmod +x` verip çalıştırın. |
| ARM64 Linux | `PoB.Redux-<version>-1.aarch64.rpm`, `PoB.Redux_<version>_arm64.deb` veya `PoB.Redux_<version>_aarch64.AppImage` | Yukarıdaki x86_64 dosyalarıyla aynı. |
| Chromebook | `PoB.Redux_<version>_amd64.deb`, ARM Chromebook'ta `_arm64.deb` | ChromeOS Ayarları'ndan Linux'u açın, ardından dosyayı Dosyalar uygulamasında açıp **Linux ile yükle**'yi seçin. |

Intel Mac'ler için sürüm yoktur.

## Başlarken

1. İlk açılışta Path of Exile 1 veya 2'yi seçin. Daha sonra başlık çubuğundaki düğmeyle oyun değiştirebilirsiniz.
2. **Build'ler** sekmesini açın. Kaydettiğiniz build'ler orada listelenir; **Yeni build** boş bir build başlatır.
3. Başka birinin build'ini almak için onu **İçe aktar** kutusuna yapıştırıp **İçe aktar**'a basın.

İçe aktarma şunları kabul eder:

- Path of Building paylaşım kodu veya build XML'i
- pobb.in, Maxroll, Mobalytics, poe.ninja, poe2db, poedb, Pastebin veya Rentry bağlantısı
- rehberin yazarı bir PoB kodu eklediyse Maxroll build rehberi bağlantısı

**Dosya aç…** kayıtlı bir `.xml` build'ini, Path of Exile 2'de ise GGG Build Planner dosyasını (`.build`) açar.

Diğer oyuna ait bir build açılırsa uygulama önce o oyuna geçer.

Build'ler Path of Building'in kullandığı klasörlere kaydedilir, yani iki uygulama da aynı dosyaları açabilir:

- Path of Exile 2: `Documents/Path of Building (PoE2)/Builds`
- Path of Exile 1: `Documents/Path of Building/Builds`

## Güncelleme

Yeni sürüm çıktığında pencerenin üstünde bir bildirim çubuğu görünür.

- **Windows, macOS ve AppImage:** **Güncelle**'ye, uygulama isterse ardından **Yeniden başlat**'a basın.
- **AUR:** `pob-redux-bin` paketini AUR yardımcınızla güncelleyin, örneğin `yay -Syu`.
- **.deb ve .rpm:** **İndir**'e basıp yeni paketi kurun.

Elle denetlemek için Ayarlar'ı açın (başlık çubuğundaki dişli simgesi veya Ctrl+,) ve **Güncellemeleri denetle**'ye basın.

## Özellikler

### Path of Building'in tüm sekmeleri

Ağaç, yetenekler, eşyalar, hesaplar, koşullar, notlar, grup ve build'ler sekmelerinin hepsi burada; PoB'un
ipuçları ve dökümleriyle birlikte. Hesaplar sekmesi PoB'un bölümlerini saldırı, savunma ve diğer olarak
gruplar; en üstte DPS, EHP ve dayanabileceğiniz en büyük vuruş yer alır. Takviyeleriniz ve düşmana
uygulanan lanetler oyun simgeleriyle gösterilir.

Ctrl+K (macOS'ta Cmd+K) komutlar, sekmeler, kayıtlı build'ler ve açık build'deki her şey için bir arama
açar: önemli pasifler ve kilit taşları, eşyalar, yetenekler, koşul seçenekleri ve hesap satırları.
Birini seçtiğinizde doğrudan oraya gidersiniz.

### İyileştir

Build'i inceler ve sorunları en kötüsünden başlayarak, her biri için bir çözümle listeler. Gerçek mod
havuzundan herhangi bir yuva için nadir eşya tasarlayabilir ve pasif düğümleri puan başına kattıklarına
göre sıralar. Her değer PoB'un kendi hesaplamasından gelir; hesap veya anahtar gerekmez. Arama kesin
sonuç vermez ve hâlâ geliştiriliyor, bu yüzden her öneriyi kabul etmeden önce build'inizde kontrol edin.

### Karşılaştır

Sizinkinin yanına ikinci bir build yükler ve istatistik, ağaç, eşya, yetenek ve koşul farklarını gösterir.

### Asistan

Açık build hakkındaki soruları yanıtlayan ve build'i değiştirebilen isteğe bağlı bir sohbet paneli. İki
oyunda da çalışır; Path of Exile 1 desteği yenidir ve beta olarak işaretlidir. Durum çubuğundaki sohbet
simgesinden veya Ctrl+L ile açılır. Bilgisayarınızdaki, kendi hesabınızla oturum açtığınız bir kodlama
ajanı üzerinden çalışır: Claude Code, Codex, GitHub Copilot, Cursor, Grok, Kimi Code, OpenCode veya
Google Antigravity CLI. Ollama veya llama.cpp ile çalıştırdığınız bir modeli ya da LiteLLM, llama-swap veya LM Studio
gibi OpenAI uyumlu herhangi bir sunucuyu da isteğe bağlı API anahtarıyla kullanabilir.

Ajanın kendi komutuyla bir kez oturum açın (örneğin `claude auth login`, `codex login` veya
`agy acp --login`). Uygulama oturum bilgilerinizi hiçbir zaman görmez: ajanı başlatır, ajan da kendi
oturumunu kullanır. Planınızın kullanım limitleri geçerlidir. Ajan boş bir klasörde çalışır; kabuk ve
dosya düzenleme araçları kapalıdır veya reddedilir, ve yalnızca build araçlarını kullanması söylenir.

Soru sorarsanız yanıtlar; değişiklik isterseniz yapar. Build'i değiştiren her yanıtın sonunda Koru ve
Geri al çıkar; tek tıkla her şey eski hâline döner. Her değişikliği önce onaylamak için Ayarlar > Asistan
altında "Her değişiklikten önce sor"u açın.

### MCP sunucusu

Claude Code, Claude Desktop veya Cursor gibi bir yapay zekâ istemcisinin açık build'i iki oyunda da
okuyup düzenlemesini sağlar (Path of Exile 1 desteği beta). Ayarlar'dan açana kadar kapalıdır; açınca
Ayarlar adresi, bir erişim belirtecini ve hazır istemci ayarlarını gösterir. Yalnızca `127.0.0.1`
üzerinde dinler, uygulama kapanınca durur ve belirteç içermeyen her isteği reddeder.

## Sorun giderme

### macOS uygulamayı açmıyor

Uygulama henüz bir Apple Developer ID ile imzalanmadı ve noter onayından geçmedi, bu yüzden macOS ilk
açılışı engeller. macOS 15 ve sonrasında Sistem Ayarları → Gizlilik ve Güvenlik'i açıp **Yine de Aç**'a
tıklayın. macOS 14 ve öncesinde uygulamaya sağ tıklayıp **Aç**'ı seçin. Ayrıntılar
[MACOS.md](MACOS.md) dosyasında (İngilizce).

### Linux'ta pencere siyah görünüyor

AppImage ve NVIDIA'nın kendi sürücüsünü kullanan kurulumlar, orada siyah pencere sorununa yol açtığı
için WebKit'in DMA-BUF oluşturucusu kapalı olarak başlar. Diğer kurulumlar GPU ile çizer. Pencereniz
siyahsa uygulamayı `WEBKIT_DISABLE_DMABUF_RENDERER=1` ile ve `POB_REDUX_GPU=1` olmadan başlatın. Pencere
hâlâ siyahsa dağıtımınızı ve ekran kartınızı belirterek [bir issue açın](../../issues).

`POB_REDUX_GPU=1`, uygulamanın kapattığı yerlerde GPU oluşturucusunu yeniden açar. Ağaçta yakınlaştırma
daha keskin olur, ancak siyah pencere sorunu çıkabilir.

### Linux'ta API anahtarı kaydedilmiyor

Anahtarlar için oturum veri yolunda gnome-keyring veya KWallet gibi bir Secret Service gerekir. Birini
kurup kilidini açın, sonra anahtarı yeniden ekleyin.

### Windows'ta API anahtarı kaydedilmiyor

Kimlik Bilgileri Yöneticisi bir anahtarı reddettiğinde uygulama onu, Windows hesabınız için şifrelenmiş
bir dosyada saklar. Kaydetme yine başarısız olursa Kimlik Bilgileri Yöneticisi → Windows Kimlik
Bilgileri → Genel Kimlik Bilgileri altında artık ihtiyacınız olmayan kayıtları silip yeniden deneyin.

### Bir sayı Path of Building'den farklı

İki uygulama da aynı hesaplama kodunu çalıştırır, bu yüzden her fark bir hatadır.
[Bir issue açın](../../issues); build'in paylaşım kodunu, kontrol ettiğiniz istatistiği ve her
uygulamanın gösterdiği değeri ekleyin.

## Katkıda bulunma

Issue'lar ve pull request'ler memnuniyetle karşılanır. Rust stable, Bun ve bu deponun yanına klonlanmış
[PathOfBuilding-PoE2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2) ile
[PathOfBuilding](https://github.com/PathOfBuildingCommunity/PathOfBuilding) depoları gerekir.

```sh
bun install
bun run sync          # iki oyunun PoB Lua kodunu ve verisini src-tauri/resources içine kopyalar. Önce bunu çalıştırın.
bun run tauri dev     # uygulamayı anında yeniden yükleme ile çalıştırır
```

Gerisi [CONTRIBUTING.md](CONTRIBUTING.md) dosyasında (İngilizce):
gereksinimler, proje yapısı, paketlenen PoB verisinin güncellenmesi, `pobctl` komut satırı ve ortam
değişkenleri. Hesaplamaları PoB'un Lua kodunda tutun; Rust veya TypeScript'te yeniden yazmayın.

## Teşekkürler

PoB Redux'un gösterdiği her sayı
[Path of Building Community](https://github.com/PathOfBuildingCommunity)'den gelir. Bu uygulama onların
[Path of Exile 1](https://github.com/PathOfBuildingCommunity/PathOfBuilding) ve
[Path of Exile 2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2) projelerinin Lua
kodunu ve oyun verisini çalıştırır ve paketler.

[mlua](https://github.com/mlua-rs/mlua) üzerinden [LuaJIT](https://luajit.org),
[Tauri](https://tauri.app), [Svelte](https://svelte.dev), [Rust](https://www.rust-lang.org), MCP
sunucusu için [rmcp](https://github.com/modelcontextprotocol/rust-sdk) ve asistan için
[AI SDK](https://ai-sdk.dev) ile geliştirildi.

Bu ürün hiçbir şekilde Grinding Gear Games ile bağlantılı değildir ve onun tarafından desteklenmez.

## Kod imzalama politikası

Ücretsiz kod imzalama [SignPath.io](https://about.signpath.io/), sertifika
[SignPath Foundation](https://signpath.org/) tarafından sağlanır.

- Commit atanlar ve inceleyenler: [pobredux ekibinin üyeleri](https://github.com/orgs/pobredux/people)
- Onaylayanlar: [pobredux ekibinin sahipleri](https://github.com/orgs/pobredux/people?query=role%3Aowner)

Sürümler henüz imzalı değil. SignPath Foundation projeyi kabul etti ve kurulumun bize düşen kısmı
tamamlandı. Son incelemesini ve sürüm sertifikasını bekliyoruz. O zamana kadar yükleyiciyi
çalıştırdığınızda Windows SmartScreen bir uyarı gösterebilir.

İmzalama etkin olduğunda Windows yükleyicisini ve kurduğu programı imzalayacağız; yalnızca bu depodan
derlenen dosyaları.
[Yayın iş akışı](.github/workflows/windows.yml) bunları GitHub'ın barındırdığı çalıştırıcılarda derler ve
bir onaylayıcı her imzalama isteğini elle kontrol eder. Politikanın tamamı
[pobredux.com/code-signing](https://pobredux.com/code-signing) adresinde.

## Gizlilik

PoB Redux analiz verisi, telemetri veya çökme raporu göndermez.
[Gizlilik politikası](https://pobredux.com/privacy), uygulamanın hangi hizmetlere ne zaman bağlandığını
tek tek listeler.

## Lisans

MIT. Bkz. [LICENSE](LICENSE). Path of Building Community de MIT lisanslıdır ve lisans dosyası uygulamayla
birlikte gelir.
