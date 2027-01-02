# Huddlemux kullanım kılavuzu

**Huddlemux** terminalde (Windows, macOS, Linux), **Huddlemux Desktop** Windows’ta kendi penceresinde çalışır. İki uygulama aynı Rust çekirdeğini, bağlantıları, oturum kimliklerini, izin kurallarını ve kullanım kayıtlarını paylaşır. Proje seçimi ve arşiv okuma çevrimdışı çalışır.

[Kısa kurulum](README.md) · [Etkileşimli rehber](#rehber-ve-çalışma-alanı) · [Windows](#windows-x64-kurulumu) · [Terminal](#terminal-kurulumu) · [Masaüstü](#masaüstü-kurulumu) · [Bağlantılar](#yerel-cli-ve-acp) · [SSH](#uzak-erişim)

[Mesaj sırası ve asistan değişimi](#mesaj-sırası-geçiş-ve-ikinci-görüş) · [Alt ajanlar](#asistanın-alt-ajanlarını-izleme) · [Git](#git-farkı-geri-alma-ve-inceleme) · [Kullanım ve kota](#kullanım-ve-kota) · [Veri ve sınırlar](#veri-ve-sınırlar) · [Değişiklikler](https://github.com/deadfellow34/huddlemux/releases)

**[Son kararlı sürümü indir](https://github.com/deadfellow34/huddlemux/releases/latest)**

| Sistem | Kurulum | Diğer seçenekler |
| --- | --- | --- |
| Windows x64 | [Kurulum dosyasını sürüm sayfasından seç](https://github.com/deadfellow34/huddlemux/releases/latest) | [Taşınabilir ZIP](https://github.com/deadfellow34/huddlemux/releases/latest/download/Huddlemux-Windows-x64.zip) · [CLI](https://github.com/deadfellow34/huddlemux/releases/latest/download/huddlemux.exe) · [Desktop](https://github.com/deadfellow34/huddlemux/releases/latest/download/huddlemux-desktop.exe) |
| macOS Apple Silicon ve Linux x86-64 | [Terminal uygulamasını kaynaktan derle](#terminal-kurulumu) | [Windows’tan SSH ile kur](#ssh-kurulum-sihirbazı) |

[Kaynak kodu](https://github.com/deadfellow34/huddlemux) · [SHA-256](https://github.com/deadfellow34/huddlemux/releases/latest/download/SHA256SUMS). Windows kurucusu imzasızdır. Gerçek Windows kurulumu ve fiziksel cihazla Tailscale deneyi bizim tarafımızda doğrulanmadı.

Bu kılavuz geliştirme dalını anlatır. Yayımlanan sürümün özelliklerini sürüm notlarından kontrol edebilirsin. Kurulum paketi terminale `huddlemux` komutunu ve `hmux` kısayolunu ekler. Yükseltme sırasında önceden kurulmuş `ortak` komutu uyumluluk için korunabilir. Yeni SSH özellikleri için Desktop ve uzak bilgisayardaki CLI aynı güncel sürümde olmalı.

![Huddlemux Desktop sohbet ekranı](assets/chat.png)

```sh
huddlemux                       # Doğrudan sohbet aç
huddlemux panel                 # Bu klasördeki konuşmalar
huddlemux --all                 # Bu makinedeki tüm konuşmalar
huddlemux usage --quota         # Desteklenen abonelik kotaları
huddlemux usage --all --today   # Bugünkü toplam
huddlemux check                 # Mesaj göndermeden bağlantı kontrolü
huddlemux git                   # Dal ve çalışma ağacı
huddlemux diff --staged         # Hazırlık alanındaki fark
huddlemux review                # Yerel ön kontrol
```

## Rehber ve çalışma alanı

Masaüstünü açtıktan sonra **Yardım → Etkileşimli rehber**’i seç veya mesaj kutusuna `/guide` yaz. Bu bölümdeki komutları Huddlemux Desktop içinde kullanabilirsin.

### Bir senaryoyu dene

1. Rehberde `SSH` ara ve **SSH kesintisi** konusunu aç.
2. Örnekte mesajını gönderirken bağlantı kesiliyor. **Tekrar gönder** ve **Teslimi incele** seçeneklerini sırayla dene. Seçiminin sonucunu pencerenin içinde görürsün. Örnekler asistana mesaj göndermez.
3. Kendi sohbetlerini kontrol etmek için rehberden `/recovery` aracını aç. Teslim durumu belirsizse yeniden göndermeden önce uzak geçmişe bak.

İlk sohbet, asistan değişimi, çalışan yanıta müdahale, bağlam bütçesi ve seçici geri alma için de örnekler var. `/whatsnew` son yenilikleri ve ilgili araçların kısayollarını gösterir.

### Görünüm ve düzen

**Ayarlar → Görünüm → Sade arayüz** veya `/simple` ile daha az düğme gör. Çaba, dikte, plan ve alt ajan düğmeleri ile **Araçlar** satırı gizlenir. Bunlara `/effort`, `/voice`, `/plan` ve `/tools` ile ulaşabilirsin. Etkin izinler görünür kalır. `/expert` ile tüm denetimleri geri getir.

`/` yazınca her gün kullanılan komutlar listelenir. Diğerleri bir harf ya da adından bir kelime yazınca çıkar. **Araçlar merkezi** (`/tools`) bütün araçları tek pencerede toplar: solda konular ve araçlar, sağda seçtiğin araç durur. Araç değiştirince pencere yerinde kalır. Arama eski adları da bulur, `Enter` ilkini açar. Yıldızladığın araçlar solda en üstte durur, **Düzenle** ile kullanmadıklarını gizlersin. Proje dosyaları, terminal ve yan sohbet sağ panelde, değişiklikler Git sayfasındadır. `/files`, `/term`, `/split` ve `/hunks` oraya götürür.

`/layout` ile bir çalışma düzeni seç. Seçim hemen uygulanır ve sonraki açılış için saklanır. Dar pencerelerde panelleri elle açabilirsin. Proje seçilmemişse dosyaların yerinde ayrıntılar görünür.

| Düzen | Görünüm |
| --- | --- |
| Kodlama | Solda sohbetler, sağda proje dosyaları |
| İnceleme | Sohbet listesi kapanır ve değişikliklere yer açılır |
| SSH | Geniş sohbet listesi ve tam boy sohbet |
| Birkaç asistan | Sağda alt ajanlar ve ayrıntılar, altta arka plan işleri |

### Kesintiden sonra

- `/recovery` açık ve geri yüklenen sekmelerde yarım kalan yanıtları, bağlantı ve teslim sorunlarını, izin isteklerini, taslakları ve bekleyen sırayı gösterir. **Sohbete git** ile kaydı incele. **Gelen kutusu**, **Asistan zinciri** ve **Cihazlar arası devam** bağlantılarından diğer işlerini açabilirsin.
- `/health` yerleşik motorun sürümünü ve etkin SSH bağlantısının bildirdiği uzak CLI sürümünü karşılaştırır. Terminalde kurulu ayrı sürümü de görmek için yenile düğmesine bas. Bu işlem yalnızca yerel Huddlemux programına `--version` komutunu verir. Yanıt süresini, yazma iznini ve uzak bilgisayarın desteklediği özellikleri de gösterir. Çevrimdışı bilgiler son bağlantıdan kalır. Araç yeni SSH oturumu başlatmaz.

### Göndermeden önce bağlam bütçesi

`/xray` ile taslağı incele. **Mesajda gidecekler** mesajın, alıntıların ve aktarılan geçmişin yaklaşık token sayısını ve toplamdaki payını gösterir. Tahmin her token için 2–4 bayt varsayar. Son bağlam ölçümü ve kapasite biliniyorsa taslağın sınıra yaklaşıp yaklaşmadığını da görürsün. Tekrarlanan uzun satırları, aynı dosya yolunu ve gizli bilgi içerebilecek satırları kontrol et.

Aynı liste SSH ile eklediğin metin dosyalarını ve yerel projedeki `@src/main.rs` gibi en fazla 64 farklı dosya başvurusunu, dosyanın tamamı okunursa ne kadar yer kaplayacağıyla gösterir. Yerel projede mutlak yolların, proje dışındaki dosyaların ve sembolik bağlantıların boyutları okunmaz. İnceleme dosyaların içeriğini açmaz veya yüklemez. Görseller ve sağlayıcının eklediği bağlam bu sayıların dışındadır. Gereksiz bir parçayı **Çıkar** ile mesajdan silebilir, uzun olanı **Kısalt…** ile yalnızca seçtiğin satırlara indirebilirsin.

## Uzak erişim

### Bağlantı kesilirse

SSH sohbetindeki yanıt, bağlantı kesilse veya pencere kapansa da uzak bilgisayar çalıştığı sürece devam eder. Uzak bilgisayar macOS veya Linux olmalı ve oradaki Huddlemux bunu desteklemeli. **Ayarlar → Uzak erişim → Bağlantı kesilse de yanıt sürsün** ile kapatabilirsin, seçim sonraki mesajda geçerli olur. Claude Code ve Codex her yanıtta böyle çalışır. Diğer asistanların ilk yanıtı, sohbeti yeniden açamayanların ise her yanıtı bağlantıya bağlı kalır. Bu sürümün çalıştığı uzak bilgisayar, izin isteğini oluşturulduğu andan itibaren 30 dakika bekletir. Süre dolunca yalnızca o istek reddedilir. Bağlantıyı yenilemek süreyi uzatmaz. Sıradaki mesajlar ancak bağlıyken gider. Uzak bilgisayar çalışırken uykuya geçmez, bunu **Ayarlar → Genel**’den kapatabilirsin. Kapağı kapanan ya da kapatılan bilgisayarda yanıt durur.

Sekmeyi açık bırakırsan Huddlemux bağlantı ve önceki yazma izni doğrulandığında görev kimliğiyle aynı sekmeye bağlanmayı dener. Görevi yeniden başlatmaz. Alt ajanlar, komut adımları, kullanım ve bekleyen sorular uzak görevden tekrar okunur. **Son görülen durum** etiketi önceki bağlantıdan kalan bilgileri gösterir. Canlı veriler henüz doğrulanmamıştır. Sıran kopmadan önce ilerliyorsa ve orada değişmediyse kendiliğinden devam eder, yoksa duraklar.

Uygulamayı kapattıysan sohbeti yeniden aç. Yazma izni açılınca süren yanıta kendiliğinden bağlanır. **Uzak görevler** listesinden de çalışan bir göreve **Bağlan** ile geçebilirsin. Ayarı kapalıyken başlatılan bir iş bağlantıyla birlikte durabilir. Tekrar göndermeden önce geçmişi kontrol et.

### SSH kurulum sihirbazı

**Uzak bilgisayara Huddlemux’u buradan kur** · Oraya SSH ile girebiliyorsan orada bir şey hazırlaman gerekmez. Bağlandığında Huddlemux orada yoksa **Kur**, bu pencereyle konuşamayacak kadar eskiyse **Güncelle** düğmesi çıkar. Bastığında paketin içindeki terminal uygulaması aynı SSH bağlantısıyla oradaki hesabın kendi klasörüne kopyalanır, sürümü denetlenir ve bağlantı sürer. Yeri macOS ve Linux’ta `~/.local/bin/huddlemux`, Windows’ta `%LOCALAPPDATA%\Programs\Huddlemux CLI\bin` olur. macOS ve Linux’ta PATH’te önce gelen `huddlemux` hesabın kendi klasöründe başka bir yerdeyse o dosya yenilenir. Yönetici izni istenmez; kabuk profili, PATH, anahtarlar ve güven kayıtları değişmez. Sen basmadan hiçbir şey kurulmaz, yarım kalan kopya kullanılmaz. Daha yeni bir Huddlemux’un, adı `huddlemux` olan başka bir programın ya da yanıt vermeyen bozuk bir kopyanın üzerine yazılmaz. Bağlantı çalışıyor ama oradaki Huddlemux daha eskiyse **Güncelle** proje adımında, sol listenin altında ve bilgisayarın **Diğer işlemler** satırında durur. O an süren bir iş varsa eski bağlantı iş bitene kadar kalır. Hazır dosyalar Apple Silicon Mac, Linux x64 ve Windows x64 içindir. Oradaki sistem ancak düğmeye basınca sorulur, uygun dosya yoksa bir şey kopyalanmaz ve bu söylenir. Hesabın klasörü dışında PATH’te önce gelen başka bir `huddlemux` varsa ona dokunulmaz ve yeri söylenir. Anahtarın orada tek bir komutla kısıtlıysa kurulum yapılamaz. Orada açık proje yoksa sohbeti olan klasörler kendiliğinden listelenir, birine **Aç** deyip onaylaman yeter. Aşağıdaki adımlar elle kurmak içindir.

**Yalnızca PATH sorunu yaşıyorsan** yeni Desktop ile kayıtlı cihazını tekrar dene. İstemci önce `huddlemux remote stdio` komutunu sınar. Komut ilk protokol yanıtından önce hatayla biterse kurulumların kullandığı sabit yerlere de bakar: macOS ve Linux’ta `~/.local/bin/huddlemux`, Windows’ta (CMD, PowerShell veya Git Bash) `%LOCALAPPDATA%\Programs\Huddlemux CLI\bin\huddlemux.exe`. Kabuğun hangi dilde yanıt verdiği önemli değildir. Bunun için hedefte 0.9.2 veya daha yeni CLI yeterli olabilir. Sunucu anahtarı değiştiğinde veya giriş reddedildiğinde alternatif komut denenmez. Gönderilmiş bir mesaj otomatik tekrarlanmaz.

**Yeni sürüm** · **Ayarlar → Hakkında → Güncellemeyi denetle** en yeni sürümün numarasını GitHub’a sorar. Aynı sayfadaki **Güncellemeleri kendiliğinden denetle** açıksa Huddlemux bunu açılışta ve açık kaldığı sürece iki saatte bir kendisi sorar. Yeni bir sürüm varsa bir kez haber verir; bu haber sen basana ya da kapatana kadar durur. Denetim çalışan işlere dokunmaz, hiçbir şey indirmez. Bilgisayarın hakkında bir şey göndermez.

**İndir ve kur** (Windows) · Yeni sürüm varken Hakkında sayfasında ve haberde bu düğme çıkar. Sen basmadan bir şey inmez. O sürümün kurulum dosyası projenin GitHub sayfasından iner; SHA-256 özeti hem GitHub’ın söylediğiyle hem de sürümün `SHA256SUMS` dosyasıyla karşılaştırılır ve kurulum başlamadan önce bir kez daha denetlenir. Biri tutmazsa dosya silinir. Çalışan bir iş, paylaşım ya da kaybolacak bir yazı varsa önce sorulur. Sonra Huddlemux kapanır, kurulum biter ve Huddlemux yeniden açılır. Daha eski bir sürüm kurulmaz. Özetler dosyanın GitHub’dakiyle aynı olduğunu gösterir; kurulum dosyası imzasızdır. Kurucuyla kurulmamış bir kopyada, macOS ve Linux’ta düğme sürüm sayfasını açar.

**Bağlı bilgisayardaki Huddlemux** · Bu pencere oradakinden yeniyse sohbet listesinin altında **Huddlemux’u güncelle**, oranın eski olduğunu söyleyen mesajlarda **Güncelle** çıkar. Bir basış yeni programı aynı SSH bağlantısıyla kopyalar, sürümünü denetler ve yeniden bağlanır. Orada bir iş sürerken güncellenmez.

**Asistanların sürümü** · **Ayarlar → Bağlantılar** Claude Code, Codex ve Antigravity’nin bu bilgisayardaki ve bağlı bilgisayarlardaki sürümünü gösterir. **Güncelle** programın kendi güncelleme komutunu çalıştırır (`claude update`, `codex update`, `agy update`). Asistan bir sohbette çalışıyorsa beklemen gerekir. Güncelleme olmazsa programın yazdığı görünür. Yeni bir sürüm çıktığını önceden yalnızca Codex bildirir, ötekiler bunu güncellerken söyler. Salt okunur bağlantıda güncelleme yapılamaz.

**Mac’e kurma ve güncelleme** · CLI ve `Huddlemux-SSH.command` içeren paketi tamamen çıkar. Başlatıcıyı çift tıkla ve projeyi seç. `~/.local/bin/huddlemux` farklıysa yedekleyip değiştirmek için `G` yaz. Enter iptal eder. Aynı sürüm numaralı iki farklı derleme bulunabilir. Eski dosya `~/.local/bin/huddlemux-yedek.*/huddlemux` altında kalır. Başlatıcı kabuk profilini değiştirmez. İlk kurulumda sihirbazdan `A` ile CLI ve seçilen projeyi hazırla. Windows’ta yalnızca CLI kurulumu için ayıklanan klasörde `.\Kur.cmd -CliOnly` çalıştırılabilir.

1. **Hedefte** aynı işletim sistemi hesabında [Mac Uzaktan Oturum Açma](https://support.apple.com/guide/mac-help/allow-a-remote-computer-to-access-your-mac-mchlp1066/mac) veya [Windows OpenSSH Server](https://learn.microsoft.com/en-us/windows-server/administration/openssh/openssh_install_firstuse) ayarını kontrol et. Sihirbazda `4` ile ilgili ayarları açabilirsin. Özel ağ kullan. İnternete port açma.
2. Yeni CLI ile proje klasöründe `huddlemux ssh` veya Huddlemux sohbetinde `/ssh` aç. CLI henüz PATH üzerinde değilse çalıştırılabilir dosyanın tam yolunu kullan. `A` seçeneği eksikse çalışan CLI’ı kullanıcı dizinine kopyalar ve yalnızca bu projeyi listeye ekler. Değişiklikleri inceleyip onayla. Mevcut dosya korunur. `1` proje erişimini açar veya geri alır. `huddlemux ssh --check` yalnızca yerel durumu gösterir ve bağlantı kurmaz.
3. **İstemcide** Ayarlar → Uzak erişim → Bilgisayarlar → **Bilgisayar ekle**’yi aç. Adrese `kullanıcı@cihaz` yapıştır veya Tailscale’in zaten gördüğü cihazlardan birini seç. Tailscale kurulu değilse özel ağ adresini elle girebilirsin. O bilgisayara SSH ile zaten bağlanabiliyorsan **Doğrudan bağlan** yeterlidir, sıradaki iki adıma gerek kalmaz.
4. Mevcut anahtarınla bağlanabiliyorsan bu adımı atla. Anahtar adımında yalnızca ED25519 **açık** anahtarını kopyala. Hedefte `/ssh` → `3` ile eklemeden önce istemcideki parmak iziyle karşılaştır. Bu izin ilgili kullanıcıya **tam SSH erişimi** verir. Huddlemux proje listesi SSH kabuğunu kısıtlamaz. Windows yönetici hesabı için sistem yöneticinle yetkili anahtar konumunu ve ACL’leri denetle. Yetkiyi geri almak için yalnızca ilgili anahtarı yetkili anahtar dosyasından kaldır.
5. Kimlik adımındaki komutu istemcinin terminalinde çalıştır. Sunucu parmak izini hedefteki `/ssh` ekranıyla veya bağımsız güvenilir bir kanalla karşılaştır. Eşleşme yoksa dur. **Bağlan** ile devam et ve projeyi seç. Sihirbaz sistem hizmetini açmaz, kabuk profilini ve güven kayıtlarını değiştirmez. Daha önce tanıdığın bir bilgisayarın kimliği değiştiyse bağlantı durur. Nedenini bilmiyorsan bağlanma. Sistemi sen yeniden kurduysan **Sistemi ben yeniden kurdum** satırı, eski kaydı terminalde kendin silmen ve yeni parmak izini baştan karşılaştırman için gereken adımları gösterir.

### Huddlemux Desktop ile SSH üzerinden ofis bilgisayarında çalışma

Ofis bilgisayarının açık olması, **aynı uzak kullanıcı** için kullanacağın asistanın kurulmuş olması yeterli. Huddlemux CLI orada yoksa bağlanırken pencereden kurarsın. Evde Huddlemux Desktop ve sistem OpenSSH istemcisi gerekir. Uzak tarafta Desktop, tarayıcı, Serve veya ek Huddlemux hizmeti çalıştırılmaz. Proje ve asistan kimlik bilgileri uzak hesapta kalır. Sohbet içeriği, araç onayları ve seçtiğin farklar bağlantı üzerinden görüntülenir. Yanıtta adı geçen bir dosyaya basınca o dosyanın bir kopyası gelir ve açılır. Uzak Huddlemux yalnızca projedeki dosyaları ve o sohbette tam yoluyla geçen dosyaları verir.

1. İki cihazı özel ağa bağla. Özel ağın erişim kurallarında yalnızca ilgili kullanıcı ve hedef SSH portuna izin ver. Modemden internete port açma. Windows hedefte [OpenSSH Server ve sshd](https://learn.microsoft.com/en-us/windows-server/administration/openssh/openssh_install_firstuse), Linux hedefte OpenSSH sunucusu ve ilgili kullanıcıya ait yetkili anahtar gerekir. Tailscale burada ağ erişimini sağlar. [Tailscale SSH](https://tailscale.com/docs/features/tailscale-ssh) ayrı bir sunucu özelliğidir.
2. Windows istemcide OpenSSH Client özelliği ve kullanıcı anahtarın veya ssh-agent hazır olsun. İlk bağlantıda aşağıdaki örnek adı, portu ve kullanıcıyı kendi bilgilerinle değiştir. Parmak izini ofis bilgisayarında veya ayrı, güvenilir bir kanalda doğrula. Yalnızca eşleşirse aynı kullanıcı hesabının sistem `known_hosts` dosyasına kaydet. Anahtar değişirse bağlantıyı durdur ve değişikliği doğrula. Huddlemux bu kaydı silmez veya güveni otomatik vermez.
3. Orada sohbeti olan klasörleri 4. adımda pencereden açabilirsin, bu adım yeni klasörler içindir. Uzak bilgisayarda paylaşılacak her **tam proje dizinine** gir ve `huddlemux remote allow` çalıştır. Alternatif olarak PowerShell’de `huddlemux remote allow "D:\Projeler\Örnek"` veya Linux’ta `huddlemux remote allow "$HOME/Projeler/Örnek"` kullan. Üst klasörün eklenmesi başka proje dizinlerini listeye eklemez. Klasörleri tek tek gezmek istemezsen uzak bilgisayarda `huddlemux remote folders` sohbeti olan klasörleri kimlikleriyle gösterir, `huddlemux remote allow --id KİMLİK` seçtiklerini açar.
4. Evde **Ayarlar → Uzak erişim → Bilgisayarlar → Bilgisayar ekle** üzerinden bilgisayar adını, MagicDNS adını veya IP’yi, kullanıcıyı ve portu gir. **Doğrudan bağlan** ardından uzak projeyi seç. Bilgisayar kendi penceresinde açılır, sol üstünde verdiğin ad ve yanında **SSH** yazar. Adresini görmek için adın üzerine gel. Eski penceren olduğu gibi kalır ve ikisini ayrı ayrı kapatabilirsin. Kayıtlı cihaza bu listeden, soldaki klasör satırından veya komut paletinden yeniden bağlanırsın; penceresi zaten açıksa öne gelir. Yeni pencere açılamazsa bağlantı bu pencerede kurulur ve **Bu bilgisayara dön** ile geri dönersin. Adresini ve adını bağlanmadan da değiştirebilirsin. Bilgisayar uykudaysa veya kapalıysa sayfa bunu söyler, aralığı uzatarak kendiliğinden yeniden dener. **Yeniden dene** hemen dener, **Adresi düzenle** formu açar. Sol listede uzak bilgisayarda açık olan bütün klasörlerin sohbetleri görünür. En üstteki **Etkin** grubunda önce seni bekleyenler, sonra hata alanlar, yanıtı hazır olanlar ve çalışanlar durur. Projeler adına basınca katlanır, yanındaki **+** orada yeni sohbet açar. Sıra yalnızca sen ya da asistan yazınca değişir, sohbet açmak onu başa taşımaz. Liste birkaç saniyede bir yenilenir: orada çalışan ve yeni yanıtı olan sohbetler açmadan da belli olur. Projeyi değiştirmek için listenin üstündeki proje adına bas: o bilgisayarın projeleri, arama alanı ve sohbeti olan kapalı klasörler açılır. Alana `~/projeler/site` gibi tam bir yol yazarsan **Bu klasörü aç** önce sorar, sonra onu açar. Klasörleri proje adımındaki **Klasörleri göster** ile de açabilirsin, **Hepsini aç** hepsini birden açar. Açtığın klasörü bu hesaba SSH ile Huddlemux’tan giren her cihaz görür. Bunun için uzak bilgisayardaki Huddlemux’un da güncel olması gerekir.
5. Önizleme salt okunur açılır. Sohbetleri ve Git değişikliklerini okumak için yazmayı açman gerekmez. Verdiğin yazma izni o klasör için pencere açık kaldıkça geçerlidir, bağlantı yenilenince yeniden sorulmaz. **Bu projede hep açık tut** izni sonraki açılışlarda da korur. Bu seçim yalnızca o bilgisayarın o klasörü içindir ve bilgisayarın kimlik anahtarına bağlıdır, anahtar değişirse yeniden sorulur. Hangi klasörlerde açık kaldığı **Ayarlar → Uzak erişim**’de bilgisayarın altında yazar. **⋯ → Yazmayı kapat**, **Bağlantıyı kes** ya da **Unut** izni kaldırır. Yazmayı açtığında yeni mesajlar ofisteki asistanın araçlarını ve proje hook’larını tetikleyebilir. Asistanın önceden izinli araçları onay sormadan çalışabilir. **Bir kez izin ver** yalnızca gösterilen işlem içindir. **Bu sohbette izin ver** kartta yazan kapsamda kalır ve iki uçtaki Huddlemux da bunu destekliyorsa görünür. Bağlantıyı kesmek ve etkin işi durdurmak farklı eylemlerdir. Kesinti sonrası sonucu doğrulamadan mesajı tekrar gönderme. 
6. Projeyi listeden kaldırmak için uzak klasörde `huddlemux remote remove` çalıştır. Açık işi önce durdur ve bağlantıyı kapat. İstemcide **Unut** önce sorar ve yalnızca cihaz profilini kaldırır. Bu liste Huddlemux protokolüne aittir. Normal SSH hesabının işletim sistemi yetkileri ayrıca yönetilir.

```sh
ssh -F none -o StrictHostKeyChecking=ask -p 22 -l kullanici cihaz
# Uzak kabuktan çıktıktan sonra, aynı istemci ve kullanıcıyla
ssh -T -F none -o BatchMode=yes -o StrictHostKeyChecking=yes -p 22 -l kullanici cihaz huddlemux --version
```

**SSH çalışıyor ama Huddlemux bulunamıyor** · Eski istemcide ikinci komut başarısızsa uzak kullanıcının etkileşimsiz PATH’ini ve `HUDDLEMUX_HOME` değerini kontrol et. Windows’ta yeni PATH için SSH hizmetinin ortamını sistem yöneticinle kontrol et. Masaüstü [OpenSSH](https://man.openbsd.org/ssh.1) üzerinden sabit `huddlemux remote stdio` komutunu başlatır. Sen basınca, orada hiç açık proje yoksa da bağlanınca, ikinci bir bağlantıyla `huddlemux remote folders` komutunu çalıştırır. `huddlemux remote allow --id KİMLİK` ve yolunu yazdığın klasör için `huddlemux remote allow --path` yalnızca sen basıp onaylayınca çalışır; yol komut satırına yazılmaz, komutun girdisinden gider. **Kur** ve **Güncelle** iki sabit komut daha çalıştırır: biri sistemi sorar, öbürü programı alıp yerine koyar. Bu satırlara oradan gelen hiçbir yazı girmez. **Terminalde aç**, **Terminalde sürdür** ve **Komut satırı**’ndan terminale giden satırlar aynı anahtarla ayrı bir bağlantı açar ve orada senin kabuğunu başlatır. Anahtarı uzakta `huddlemux remote stdio` ile kısıtladıysan bu komutlar çalışmaz ve yalnızca açık klasörler görünür. [Yapılandırma](https://man.openbsd.org/ssh_config.5) dosyası takma adlarını, ProxyCommand, yönlendirme, parola ekranı veya kullanıcı kabuğundan üretilen ek stdout satırlarını kullanmaz. Ana makineyi doğrudan yaz. Boş proje listesinde uzak kullanıcının `ssh-projects.json` kaydını ve dizin erişimini kontrol et. İstemcide `ssh-devices.json` yalnızca ad, adres, kullanıcı, port, son proje kimliğini ve düzelttiğin son dört eski adresi içerir. Her iki dosya ilgili cihazın Huddlemux veri dizinindedir.

**Terminali izle** · Uzak makinede bir Huddlemux terminalinde canlı yayını isteğe bağlı aç. Linux/macOS için `HUDDLEMUX_LIVE=1 huddlemux resume KİMLİK`, PowerShell için aşağıdaki gibi yalnızca işlem süresince etkinleştir. Huddlemux aynı işletim sistemi kullanıcısına yerel soket veya adlandırılmış kanal üzerinden geçerli turu sunar. Terminal açıkken masaüstü izler. Orada yanıt sürmüyorken **Burada devam et** ile sohbeti terminali kapatmadan buraya alırsın; terminalden yazınca geri döner. Terminalde doğrudan `claude` veya `codex` ile yürüttüğün sohbet de açıkken yaklaşık bir saniyede yenilenir. Mesajlar ve bu sohbete bağlı [alt ajanlar](#asistanın-alt-ajanlarını-izleme) görünür. Yeni izleme özellikleri için uzak makinedeki CLI’yi de güncelle. Eski sürümlerde yalnızca kayıtlı geçmiş görünebilir.

```powershell
$env:HUDDLEMUX_LIVE = "1"
try { huddlemux resume KİMLİK } finally { Remove-Item Env:HUDDLEMUX_LIVE }
```

### Telefondan fotoğraf ve metin dosyası gönderme

Yazabildiğin bir sohbette mesaj kutusunun yanındaki **+** düğmesine dokun. **Fotoğraf seç** ile galeriyi, **Fotoğraf çek** ile telefonun desteklediği kamera seçicisini aç. **Metin dosyası** seçersen dosyanın adı ve içeriği mesaja eklenir. Bir mesaja toplam dört ek koyabilirsin. Önizlemek için eke, kaldırmak için üzerindeki **×** düğmesine dokun. Fotoğrafı tek başına da gönderebilirsin.

Bu seçenekler terminalde `huddlemux remote serve --write` ile ve masaüstü paylaşımında **Mesaj göndersin** hakkı verilen doğrudan API sohbetlerinde görünür. Asistanın görsel kabul etmesi gerekir. Bekleyen ekler sohbet değiştirince o sohbetin taslağında kalır. Sayfayı yenilersen kaybolur.

Telefon fotoğrafı göndermeden önce yeniden kodlar. Uzun kenar en fazla 2048 piksel, görsellerin toplamı en fazla 3 MiB olur. Metin dosyası UTF-8 ve en fazla 64 KiB olmalı. Dosya içerikleri de mesajın 96 KiB sınırına dahildir. Bilgisayar gelen fotoğrafları Huddlemux veri klasöründeki `phone-files` altında saklar. Buraya 512 MiB ayrılır. Yeni bir görsel geldiğinde 14 günü geçmiş kopyalar temizlenir. Doğrudan API sohbetinde fotoğraflar yalnızca o mesajla modele gider, sonraki mesajlara tekrar eklenmez.

### Masaüstünü telefon veya bilgisayardan kullanma

1. Ana bilgisayarda Huddlemux Desktop’ı aç. Paylaşmak istediğin sohbetleri sekmelerde aç. Her iki cihazda aynı kişisel Tailscale hesabını kullan. Oturum açılmamış ve etiketli cihazlar, beklenen kullanıcı kimliği olmadan bağlanamaz.
2. **Ayarlar → Uzak erişim → Bu bilgisayarı paylaş → Paylaşımı hazırla** ile programı, hesabı, Serve desteğini ve portları denetle. Bu adım yalnızca döngü adresinde geçici bir port ayırır. Başlangıçta hiçbir sohbet seçili değildir. Paylaşılacak sohbetleri seç, hesabı ve gösterilen HTTPS adresini kontrol et. **Paylaşımı başlat** ile aç.
3. Telefondan gösterilen adresin tamamına git veya QR’ı tara. QR yalnızca adresi içerir. **Eşleştirme iste** ile iki ekranda gördüğün altı haneyi karşılaştır. Bu sayfa açık değilken gelen istek ekranda haber verilir ve üst şeritte **Eşleşme isteği** yazar. Bilgisayarda beklediğin istek, hesap ve kapsam eşleşiyorsa **Eşleştir**’e bas. Cihaz yalnızca izler, daha fazlası için sayının üstündeki **Yalnızca izler** satırını açıp izinleri seç. Kod iki dakika sonra geçersiz olur.
4. Varsayılan hak izleme. **Mesaj göndersin** yalnızca seçili doğrudan OpenAI ve Anthropic API sohbetlerinde, o profil ve modelle yazmaya ve aynı projede yeni sohbet açmaya izin verir. API ücreti doğabilir. Yeni sohbeti ilk aşamada onu açan tarayıcı ve ana bilgisayar görür. Yerel ajanların araç izinleri güvenilir biçimde sınırlandırılamadığından bu profillerde uzaktan gönderim kapalıdır.
5. **Yanıtı durdursun** ve **Belge okumaya izin versin** ayrı haklar. Hakları eşleştirdikten sonra da bağlı cihazın altından değiştirebilirsin. Telefonda açık duran sayfa bunu hemen öğrenir. İzin hakkı olan cihaz bekleyen işlemi reddedebilir. Onay, Claude Code’un göreli `README.md`, `CHANGELOG.md`, `Cargo.toml` veya `LICENSE` için tek seferlik `Read` isteğiyle sınırlıdır. Geri kalan istekleri telefondan yanıtlamak için **İzinleri onaylasın** gerekir. Ajanın kendiliğinden izin verdiği işlemler Huddlemux’a sorulmadan çalışabilir.
6. Telefon kapanırsa ana bilgisayarda çalışan tur devam eder. Geri dönünce aynı sekmeyi aç. Bağlantı koparsa sayfa bunu birkaç saniyede söyler. Gönderdiğin mesaj kutuda durur; bilgisayarına ulaşmadıysa ve bağlantı on dakika içinde gelirse bir kez gönderilir, o sırada sohbetten çıkmış olsan da. Daha geç gelirse ya da mesaj üç denemede ulaşmazsa gönderilmez, sayfa bunu söyler. Ulaştıysa yeniden gönderilmez. Arada metni değiştirirsen eskisi gitmez. **Erişimi kes** cihazı çıkarır. **Sohbetleri değiştir** paylaşılan sohbetleri eşleşmeleri bozmadan ekler veya çıkarır. **Paylaşımı durdur** tüm web erişimini kapatır, sohbeti açık duran sayfa bunu hemen söyler. Durdurmazsan 8 saat dolunca kendiliğinden kapanır, kalan süre sayfada yazar. Paylaşım açıkken Huddlemux’u kapatırsan önce sorulur. **Paylaşımı durdur ve çık** uygulamayı ve yerel işçileri de kapatır. Uyku sırasında erişim kesilebilir, açık sayfa bunu kısa sürede fark edip söyler. Yeniden açılışta paylaşımı tekrar başlatıp eşleş.

**Telefondan izin verme** · **İzinleri onaylasın** hakkı baştan kapalıdır, her cihaz için ayrı açılır. Açıkken telefon isteği tam gösterir: komut ve klasörü, dosya farkı, site, asistanın gerekçesi, hangi bilgisayar ve sohbet. Dosya yolları ve komutlar bu yüzden maskelenmez. **Bir kez izin ver** yalnızca o isteğe izin verir, **Nedeniyle reddet** gerekçeni asistana iletir. **Her zaman** ve **Bu sohbette** izinleri bilgisayarda kalır. Uzun ya da silebilen, yayımlayabilen, başka bilgisayara ulaşabilen bir istekte önce sonuna kadar kaydırır, sonra ikinci kez onaylarsın. Soruda bir seçeneğe ya da **Kendi yanıtın**’a dokunup yazarsın; yanıt bekleyen asistana hemen gider. Şifre gibi gizli yanıtlar yalnızca bilgisayarda yazılır.

Onay, ekranda gördüğün isteğe ve o cihaza bağlıdır, bir kez geçer ve beş dakikada eskir; sayfa açıksa istek kendiliğinden yenilenir. İstek değiştiyse, bilgisayarda yanıtlandıysa ya da hakkı geri aldıysan geçmez. Her yanıt sohbete **Telefondan izin verildi** diye, ayrıca paylaşım sayfasına ve Huddlemux klasöründeki `share-log.txt` dosyasına yazılır. Bu haktaki cihaz 30 dakika sonra düşmez, paylaşım bitene ya da **Erişimi kes**’e kadar bağlı kalır: telefonunu kilitsiz bırakma.

**Bildirimler** · Sayfada **Bildirimler** açıkken ve sayfa arka plandayken bir asistan izin ister, soru sorar, bitirir ya da yanıtını tamamlayamazsa telefon haber verir. Kilit ekranında yalnızca sohbetin adı ve türü yazar. iPhone’da sayfayı önce Ana Ekran’a ekle ve oradan aç. Telefon arka plandaki sayfayı bir süre sonra uyutabilir, kapalı sayfa haber vermez. Kesin haber için **Araçlar**’daki Telegram, Discord ya da webhook bildirimini aç: paylaşılan bir sohbetin mesajında onu telefonda açan bağlantı da bulunur. Bağlantı gizli bilgi taşımaz, yalnızca eşleşmiş cihazda açılır.

Sayfa masaüstünün renklerini, işaretlerini ve adlarını kullanır, telefonun açık ya da koyu temasına uyar. Telefonda sohbet listesi ile açık sohbet ayrı ekranlardır, geniş pencerede yan yana durur. Çalışan asistan kendi renginde, seni bekleyen iş altın renginde görünür. Yanıt gelirken yukarıyı okuyorsan sayfa yerinde kalır, alttaki düğme seni sona götürür. Kod parçasının üstünde dili ve kopyalama düğmesi bulunur. Bilgisayarda Enter gönderir, Shift+Enter yeni satır açar. Telefonda Enter yeni satırdır, göndermek için düğmeye dokun. Altta bağlamın doluluğu, kalan kota ve sohbetin harcaması durur; dokununca tokenlar, API fiyatı, araçlar ve alt ajanlar açılır.

**Gizlilik ve sınırlar** · Her cihaz aynı açıkça seçilmiş sekmeleri görür. İçerik hassas bilgi taşıyabilir. Dosya yolları ve anahtarlar için maskeleme tüm olası mesaj içeriklerini tanıyamaz. Gizli içerikli sohbeti paylaşma. Ana bilgisayar özeti kapattığında web’de de gizlenir. Tarayıcı yalnızca özet ve bildirim tercihini kalıcı saklar. Taslaklar sayfa belleğindedir. Yenileme taslağı silebilir. Paylaşım 8 saat, etkinlik süresi 30 dakika. İzin onaylayan cihaz paylaşımın sonuna kadar, bildirimleri dinleyen sayfa açık kaldığı sürece bağlı kalır. Akış kalp atışları süreyi yenilemez. En çok 6 cihaz ve 12 sohbet açılır. Web’de açık sekmenin son 128 mesajına kadar, toplam 768 KiB ham metin, mesaj başına 128 KiB önizleme ve sayfa başına 24 mesaj vardır. Daha eski kayıtları önce bilgisayarda aç. 96 KiB üzerindeki iletiler ve `/` komutları gönderilemez.

[Tailscale Serve](https://tailscale.com/docs/features/tailscale-serve) ve [Serve CLI](https://tailscale.com/docs/reference/tailscale-cli/serve) için MagicDNS, HTTPS ve ilgili yetkileri ağ yöneticisiyle kontrol et. Tailnet erişim politikasında yalnızca kendi kullanıcı kimliğinden ana bilgisayarın belirtilen TCP portuna izin ver. Daha geniş eski izinleri de kontrol et. [Tailscale güvenlik önerilerini](https://tailscale.com/docs/reference/best-practices/security) uygula. Huddlemux önce 8743, doluysa 8751’e kadar başka bir boş port önerir. HTTPS açılamazsa paylaşım durur. `tailscale status` ve `tailscale serve status` ile hesabı ve çakışmaları denetle. Huddlemux Serve’i ön planda çalıştırır, Funnel veya kalıcı hizmet kurmaz. Kapanış doğrulanamıyorsa önce Serve hedeflerini incele. Diğer yayınları sıfırlama.

Masaüstü aynı HTTPS kökeni, kullanıcı izin listesi, ayrı tarayıcı sırrı ve iptal edilebilir oturum kontrolü kullanır. Yerel programların başlık taklit edebilmesi nedeniyle cihaz isteğini bilgisayarda kod karşılaştırmadan onaylama. Çerez `Secure`, `HttpOnly` ve `SameSite=Strict` taşır. Yazma isteklerinde köken ve CSRF değeri doğrulanır. [OWASP oturum yönetimi](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html) ve [CSRF rehberi](https://cheatsheetseries.owasp.org/cheatsheets/Cross-Site_Request_Forgery_Prevention_Cheat_Sheet.html) tasarımda esas alındı.

### Terminalden açılan ayrı arşiv paylaşımı

`remote serve` komutuyla başlatılan arşiv paylaşımı kendine ait 6 haneli geçici kodu ve kendi kapsamını kullanır. Masaüstünün açık sekmelerini izlemek için üstteki cihaz eşleştirme akışını kullan. CLI paylaşımında `--write` gerçek ajanı ve proje hook’larını, paylaşılan her projede başlatabilir. Güvenmediğin bir proje varsa bu seçeneği açma veya paylaşımı `--here` ile tek klasörde tut.

CLI’da aşağıdaki komutlardan birini çalıştır. Paylaşım, komutu hangi klasörde verirsen ver bu bilgisayardaki bütün projelerin sohbetlerini gösterir. Yalnızca bulunduğun klasörün sohbetleri görünsün istersen `--here` ekle. Enter veya Ctrl+C ile paylaşımı kapat.

```sh
huddlemux remote serve                 # Bütün projeler, salt okunur
huddlemux remote serve --write         # Bütün projeler, mesaj gönderebilir
huddlemux remote serve --write --approve  # İzin isteklerini de sayfada yanıtla
huddlemux remote serve --here          # Yalnızca bu klasör, salt okunur
huddlemux remote serve --hours 2       # 2 saat sonra kendiliğinden kapanır
```

Eski sürümlerdeki `--all` yazılırsa da kabul edilir ve varsayılanla aynıdır. `--all` ile `--here` birlikte verilemez.

Süre verilmezse paylaşım 8 saat sonra kapanır. `--hours` en çok 168 alır, `0` süreyi kaldırır. Bilgisayarın uykuda geçirdiği zaman da sayılır.

Telefonda açılan sayfa bağlamı, kalan kotayı, tokenları, API fiyatını, süren adımları ve alt ajanları gösterir. `--write` ile açıldıysa modeli ve çabayı mesaj kutusunun içinden, yeni sohbetin asistanını listedeki **+** ile seçersin. Yeni sohbet, açık olanın klasöründe başlar. Doğrudan API ile yeni sohbet ve izin modu buradan seçilmez. Yeni izin istekleri reddedilir, paylaşımı `--write --approve` ile açtıysan sayfada sorulur.

`--approve` ile istek, yukarıdaki **Telefondan izin verme** kartının aynısıyla gelir ve aynı kurallarla geçer. İzinli ve engelli komutların burada da geçerlidir. 30 dakika yanıtlanmayan istek reddedilir. Verilen her yanıt terminalde bir satır olarak ve `share-log.txt` dosyasında görünür. Kodu bilen her cihaz onaylayabileceği için kodu kimseyle paylaşma, gerekmiyorsa `--here` ekle.

Asistanın yaptıkları yanıtın içinde tek satırla durur: çalıştırdığı komut, okuduğu veya değiştirdiği dosya, aradığı sözcük. Satıra dokununca komutun tamamı ve çıktısının sonu açılır. Okunan dosyaların içeriği ve yapılan değişiklikler gönderilmez, yalnızca bir komutun yazdırdığı görünür. Parola, anahtar ve token gibi görünen değerler `[REDACTED]` olarak gösterilir. `cat .env` veya `openssl rand` gibi bir sır yazdırabilecek komutların çıktısı hiç gönderilmez. Yine de her sır tanınmayabilir.

Mesajlarına eklediğin görseller küçük resim olarak görünür, dokununca büyür. Görsel ancak ekrana gelince, 2 MB’tan büyükse sen dokununca yüklenir. En çok 8 MB ve 40 megapiksel olan PNG, JPEG, GIF ve WebP görselleri açılır. Bilgisayarındaki dosya mesajdan sonra değiştiyse görsel açılmaz. Diğer dosyaların yalnızca adı ve boyutu yazar. Sohbetten çıkınca yüklenen görseller tarayıcının belleğinden silinir.

### Terminal paylaşımına bağlanma

| Cihaz | İşlem |
| --- | --- |
| Telefon | Tailscale bağlıyken ana cihazdaki adresi tarayıcıda aç. Kodu gir, sohbeti seç ve oku. Paylaşım `--write` ile açıldıysa oradan da yazarsın. Bağlantı kısa süre koparsa kod yeniden sorulmaz, sayfayı kapatınca unutulur. |
| PC · Huddlemux Desktop | **Uzak erişim → Kodla bağlan** bölümüne adres ve kodu gir. |
| PC · CLI | `huddlemux remote connect https://cihaz.ornek.ts.net:8743` çalıştır. Örnek adresi ekranda gördüğünle değiştir. Kodu istendiğinde gir. |
| Telefon veya PC · SSH | Ana cihazda önceden yapılandırılmış bir SSH sunucusu varsa Tailscale üzerinden `ssh kullanici@cihaz` ile oturum aç. Orada `huddlemux --all` veya `huddlemux resume KİMLİK` kullan. Bu yol için Huddlemux paylaşımı açmaya gerek yoktur. |

CLI’da `/ara METİN` ile filtrele ve satır numarasını gir. `/önceki` eski mesajları, `/yenile` son durumu, `/liste` arşivi getirir. ACP’de `/yükle` asistandan geçmiş ister ve yazma yetkisi gerektirir. Akışta Ctrl+C turu durdurur. `/çık` istemciden çıkar. SSH erişimi işletim sistemindeki hesabın yetkilerini kullanır. [Tailscale SSH sunucu desteği](https://tailscale.com/docs/features/tailscale-ssh) platforma göre değişir. Windows’ta yapılandırılmış OpenSSH sunucusu kullanılabilir.

### Terminal paylaşımının sınırları

- Huddlemux, [Serve komutunu](https://tailscale.com/docs/reference/tailscale-cli/serve) yalnızca paylaşım süresince ön planda çalıştırır. Dinleyici `127.0.0.1` üzerindedir. Funnel açılmaz. Zaten kullanımda olan 8743 yapılandırması korunur. Sorun varsa `tailscale status` ve `tailscale serve status` ile oturumu, HTTPS yetkisini ve bağlantı noktasını kontrol et. Adresin tamamını, sonundaki `:8743` ile gir.
- HTTPS isteklerinde ana cihazın Tailscale kullanıcı kimliği ve geçici kod birlikte doğrulanır. Kod URL’ye yazılmaz. Altı yanlış denemeden sonra her yeni deneme 30 saniyeden 15 dakikaya kadar bekletir, bu sırada doğru kod da kabul edilmez. 100 yanlış denemede paylaşım kapanır. Anahtarlar ve asistan oturumu ana bilgisayarda kalır. Oturum açıkken kodu bilen aynı hesaptaki diğer cihazlar da seçilen kapsama erişebilir.
- **Yazma** gerçek asistanı ana bilgisayarda başlatabilir. Ücret, proje hook’ları ve asistanın önceden izin verdiği araçlar geçerlidir. Yeni araç izinleri `--approve` yoksa reddedilir. Huddlemux’un yerel komut çalıştırma, Git ve görev yönetimi işlevleri uzak istemciye açılmaz. Güvenmediğin bir proje için yazma açma.
- Kayıtlı oturumun asistanı, dizini ve kimliği korunur. Başka bir terminalin açık ekranı aktarılmaz. Arşivde en güncel 200 eşleşme gösterilir. Daha eski konuşmalar için aramayı daralt. Bir seferde 100 mesaj parçasına veya 256 KiB’a kadar geçmiş getirilir. Gönderim sınırı 96 KiB’tır. ACP geçmişi ancak asistan desteklerse gelir.
- Aynı konuşma meşgulse veya başka cihazdan değişmişse yeniden açıp son yanıtı kontrol et. Bağlantı kopunca mesaj otomatik tekrarlanmaz. Uzak asistan, senin **Bellek tasarrufu** ayarındaki süre kadar boşta kalınca kapanır ve kilidi bırakır. İptal, daha önce yapılmış dosya değişikliklerini geri almaz.

## Windows x64 kurulumu

İndirdiğin sürümün **`Huddlemux-Setup-<sürüm>-x64.exe`** dosyasına çift tıkla. **Kur**’a ya da **Güncelle**’ye bas. Yalnız masaüstünü veya yalnız terminal komutlarını kurmak, onarmak, kaldırmak ve hedef klasörü görmek için **Seçenekler**’i aç. Yönetici izni ve PowerShell gerekmez. Bu paket Authenticode imzası taşımaz. Yalnızca kaynağını doğruladığın dosyayı kullan. SHA-256 özeti aynı dosyayı kontrol etmeye yarar.

- Başlat menüsünde **Huddlemux Desktop**’ı aç. Uygulama `%LOCALAPPDATA%\Programs\Huddlemux Desktop` altındadır. CLI `%LOCALAPPDATA%\Programs\Huddlemux CLI\bin` dizinine kurulur ve kullanıcı PATH’ine eklenir. Yeni bir terminalde `huddlemux --version` çalıştır.
- Güncellemeden önce açık çalışmalarını kaydet. Kurucu, Huddlemux pencerelerini otomatik kapatmayı dener. Çalışan işleri zorla sonlandırmaz. Hata olursa işlem adını, kodu ve günlük konumunu incele. **Günlüğü kopyala**, **Klasörü aç** ve **Yeniden dene** seçenekleri bulunur. Günlük `%LOCALAPPDATA%\Huddlemux\Logs\setup.log` altına, yazılamazsa geçici dizindeki `Huddlemux\Logs` altına yazılır.
- Onarım veya kaldırma için aynı kurucuyu yeniden aç. Kaldırma `.huddlemux` verilerini ve proje klasörlerini korur. Eksik bir bileşeni tekrar eklemek için ilgili kurulum türünü seç.
- Kurulum, Explorer’da klasörlerin sağ tık menüsüne **Huddlemux’ta aç** satırını ekler. İstemiyorsan kurulumda işaretini kaldır; sessiz kurulumda `--quiet` yanına `--no-menu` ekle. Windows 11’de satır **Daha fazla seçenek göster** altındadır. Klasörü boş başlangıç sayfasına bırakmak da onu proje yapar.
- **Ayarlar → Genel → Arka plan** altında pencere kapanınca Huddlemux’un saatin yanında çalışmasını, Windows ile başlamasını ve seçtiğin tuşla her yerden öne gelmesini açarsın. Üçü de başta kapalıdır. Birden çok Huddlemux penceresi açıksa tuş ilk açtığın pencereyi çağırır.
- **Taşınabilir ZIP** için `Huddlemux-Windows-x64.zip` üzerinde **Tümünü ayıkla**’yı seç. `windows-x64` içinden `huddlemux-desktop.exe`’yi doğrudan çalıştır. Kurulum alternatifi `Kur.cmd`, salt okunur tanı `Tani.cmd`. Kişisel yolları paylaşmadan önce gizle. `Kur.cmd -CliOnly` ve `Kur.cmd -DesktopOnly` ayrı seçeneklerdir. Otomasyonda `-NoWait` ekle. `install-windows.ps1` aynı parametreleri destekler.
- [PowerShell ilkesi](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_execution_policies) betiği başlamadan engelleyebilir. Betik başlatılamazsa normal kurucuyu veya taşınabilir EXE’yi kullan. Güvenlik ilkesini değiştirme. Arşiv içinden yalnızca betiği çalıştırdıysan paketin tümünü yeniden ayıkla.

Windows Terminal önerilir. Görüntü sürücüsüyle sorun yaşarsan PowerShell'de `$env:ICED_BACKEND = "tiny-skia"` ayarlayıp `.\huddlemux-desktop.exe` çalıştır. Abonelik veya ACP için kullanacağın asistanın Windows `.exe` programını ayrıca kur ve hesabına giriş yap. Gerekirse **Ayarlar → Bağlantılar**’da programı aç ve **Program seç** ile tam yolunu göster. Yerel CLI oturumları ve doğrudan API çağrıları farklı ücretlendirme kullanabilir. Git özellikleri için Git gerekir.

**Program bulma** · **Ayarlar → Bağlantılar** kurulu programları üstte, eksikleri kurulum adımlarıyla altta gösterir. Dosyalar açılışta ve pencereye döndüğünde arka planda taranır, bu sırada hiçbir program çalıştırılmaz. Sayfayı açınca üç asistana yalnızca sürümü sorulur (`--version`). **Denetle** seçtiğin programı açıp girişini sorar, mesaj göndermez. `huddlemux doctor --json` yolları ve anahtarları yayımlamadan tanı kodları verir. Geçerli elle seçilmiş program önceliklidir. Windows kayıt defteri, süreç PATH’i, kullanıcı dizinleri ve paket kurulumları sırayla denenir. Geçersiz seçim aramayı kesmez. **Otomatik seçime dön** önceki seçimi kaldırır. Bulunmuş bir programın hesabı ve modelleri ayrıca denetlenir. [Codex kurulum yolları](https://github.com/openai/codex/blob/main/scripts/install/install.ps1), [Claude Code kurulumu](https://code.claude.com/docs/en/troubleshoot-install), [Antigravity](https://antigravity.google/docs/getting-started/) ve [npm klasörleri](https://docs.npmjs.com/cli/v11/configuring-npm/folders/) asistana göre farklıdır.

**CMD’de çalışan Codex bulunamıyor** ise **Ayarlar → Bağlantılar** sayfasında programı aç ve **Yeniden ara**’ya bas. Huddlemux PATH, kullanıcı kurulumları, npm ve [Codex'in yerel Windows paketini](https://github.com/openai/codex/blob/main/codex-cli/bin/codex.js) denetler. `.cmd` ve `.bat` çalıştırmaz. Geçerli elle seçilmiş yolları korur, kaybolmuş programları bulursa kayıtlı yolu onarır. Ortam değişkenlerini değiştirmez. Özel bir npm dizini kullanıyorsan PowerShell'de aşağıdaki komutla yolu bul ve **Program seç** ile gerçek `codex.exe` dosyasını göster.

```powershell
Get-ChildItem "$(npm prefix -g)\node_modules\@openai" -Filter codex.exe -Recurse
```

**Ayarlar → Görünüm** renk modunu üç önizlemeyle seçtirir: Sistem, Açık ve Koyu. Açık ve koyu için ayrı birer tema tutulur; hazır temaların yanında vurgu, arka plan ve ön plan rengini kendin yazabilirsin. Okunmayan bir renk okunana kadar açılır ya da koyulaşır. Temayı kopyalayıp başka bir Huddlemux’a yapıştırabilirsin. Aynı sayfadaki **Arayüz boyutu** pencerenin tamamını %90 ile %150 arasında büyütür veya küçültür. **Mesaj yazısı** yalnızca sohbet metnini ve mesaj kutusunu değiştirir. Menüler, pencereler, sayfalar, yeni adımlar ve gönderdiğin mesaj kısa bir kayışla belirerek gelir. Çalışan asistanın, adımın ve alt ajanın yazısı üzerinden bir ışık geçer, pencere arkadayken durur. **Geçişler** hepsini kapatır. Sistemde hareketi azalt seçiliyse (macOS, Windows ve GNOME) geçişler zaten kapalıdır. Seçimler kullanıcı ayarlarına kaydedilir. Değiştirdiğin bir sayfayı başlığındaki ok ile ilk haline döndürebilirsin.

**Ayarlar → Genel → Uygulama dili** pencereyi Türkçe ya da İngilizce yapar. Menüler, bildirimler, hata metinleri ve Huddlemux’un asistanlara yazdığı istekler o dilde olur; sohbetlerin ve dosya adların değişmez. Açık bir SSH bağlantısında uzak bilgisayarın yazdığı istekler yeniden bağlanınca döner. Terminaldeki `huddlemux` ve telefon sayfası Türkçedir.

**Ayarlarda ara** · Ayarlar açıkken sol üstteki alana yaz. `Ctrl+F` alana götürür; başka bir alan açık değilken yazmaya başlaman da yeter. Ayarı adıyla, ne yaptığıyla ya da başka bir adıyla (“karanlık”, “font”, “sleep”) bulursun, Türkçe harf ve büyük küçük harf fark etmez. Ok tuşları seçer, Enter sayfasını açar ve satırı bir an işaretler. Esc aramayı temizler. Komut paleti de aynı ayarları bulur.

**Ayarlar → Eşitleme** birden çok bilgisayarda aynı ayarları kullanmanı sağlar. Bilgisayarların birbirini görmesi gerekmez: hepsinin SSH ile bağlandığı bir bilgisayarı seçersin, orada `~/.huddlemux/shared-settings.json` adlı küçük bir dosya tutulur. Her bilgisayarda **Ayarları eşit tut**’u aç ve aynı bilgisayarı seç. İki tarafın ayarları farklıysa hangisinin geçerli olacağını sorar; değişen ayarların bir kopyası kalır ve **Geri getir** ile dönersin. Sonra bir değişiklik öbür pencereye yaklaşık bir dakika içinde gelir, yeniden başlatmak gerekmez. Aynı ayar iki yerde değiştiyse sonraki değişiklik geçerlidir. Bağlantı yoksa değişiklik bekler ve bağlanınca gider. Tema, yazı tipleri, okuma ve sohbet tercihleri, kısayollar, bildirimler, kota ve harcama ayarları, varsayılan asistan ve model, kişiselleştirme, kayıtlı istemler ve seçilen bilgisayardaki sohbetlerin adları ile sabitlemeleri eşitlenir. Anahtarlar, şifreler, SSH kayıtları, izinler, eski sohbetleri silme ayarları, klasörler, pencere düzeni, arayüz ve mesaj boyutu her bilgisayarda ayrı kalır. Şifre ya da anahtar içeriyor gibi görünen bir metin gönderilmez, sayfada adı yazar. Seçilen bilgisayardaki Huddlemux güncel olmalı ve orada en az bir klasör SSH’a açık olmalı.

**Ayarlar → Kişiselleştirme** Claude, Codex ve Antigravity için ortaktır (OpenCode ve Copilot da kullanır): üslup, sıcaklık, coşku, liste ve emoji, yanıt uzunluğu ve dili, özel talimatların, seninle ilgili bilgiler ve hatırlanacak notlar. Yeni sohbetlerde geçerli olur. Seçimler `~/.huddlemux/persona.json` dosyasında durur; `CLAUDE.md`, `AGENTS.md` ve asistanların ayar dosyaları değişmez. Asistana giden metni sayfanın altında okuyabilirsin. SSH sohbetlerinde pencerenin seçimleri mesajla birlikte gider; **Orada da sakla** ile o bilgisayardaki terminal ve telefon da aynısını kullanır. Claude’un ve Codex’in kendi belleğini de buradan açar ya da kapatırsın.

**Claude in Chrome** Claude Code’un Chrome’da sayfa açmasını, okumasını ve tıklamasını sağlar. **Ayarlar → Sohbet → Tarayıcı** ile ya da Claude sohbetinde `/chrome` yazarak açıp kapatırsın, sonraki mesajda geçerli olur. Claude Code’un çalıştığı bilgisayarda Chrome, [Claude in Chrome](https://code.claude.com/docs/en/chrome) eklentisi (1.0.36 veya daha yeni) ve Claude aboneliği gerekir; API anahtarıyla çalışmaz. Eklentide Claude Code’daki hesabınla oturum aç. İlk seferde bağlanmazsa Chrome’u kapatıp aç. Claude, oturum açtığın sitelere senin hesabınla girer: izin kartı hangi sitede ne yapacağını yazar, **Tam yetki** modunda ise çoğu işlem sorulmadan yapılır. **Varsayılan** seçiliyken Huddlemux karışmaz. Bağımsız görevler, telefon sayfası ve uzak bilgisayarın pencere kapalıyken gönderdiği zamanlanmış mesajlar bu izni almaz. SSH sohbetinde pencerenin seçimi geçerlidir ve uzak bilgisayardaki Claude Code’a verilir.

## Terminal kurulumu

Kaynak dizininde Rust 1.89 veya üzeri ve Cargo ile çalıştır.

```sh
cargo install --path . --offline --locked
```

Cargo kurulum dizini `PATH` içinde olmalı. İstersen `cargo build --release --locked --offline` ile derleyip `target/release/huddlemux` dosyasını kullan. CLI ve çekirdek harici Rust paketi kullanmaz. Etkileşimli terminal macOS, Linux x86-64 ve ARM64 (glibc veya musl) ve Windows x64 için hazırlandı. Huddlemux’un kendi arayüzü Rust ile çalışır. Bazı harici asistan sürümleri doğrulanmış Node çalıştırıcısı gerektirir. Panel, arama ve raporlar çevrimdışı çalışır.

## Masaüstü kurulumu

`desktop/Cargo.toml` bağımsız bir paket ve kendi `Cargo.lock` dosyasını kullanır. Rust 1.96+ ve platformun yerel derleyicisi gerekir. İlk indirmeden sonra kilitli derleme için depo kökünde çalıştır.

```sh
cargo fetch --manifest-path desktop/Cargo.toml --locked
cargo build --manifest-path desktop/Cargo.toml --release --locked
cargo run --manifest-path desktop/Cargo.toml --release --locked
```

Paketlendikten sonra uygulama kendi başına açılır. Huddlemux CLI, terminal penceresi, tarayıcı, JavaScript motoru veya arka planda Huddlemux sunucusu gerekmez. Grafik katmanı [Iced 0.14.0](https://docs.rs/crate/iced/0.14.0/features) ile wgpu ve tiny-skia içerir. GPU sürücüsüyle sorun yaşarsan `ICED_BACKEND=tiny-skia` ayarla. Harici CLI kurulumları kendi çalışma ortamlarını ve giriş yöntemlerini kullanır.

**Windows x64 paketi.** MSVC Build Tools ve Windows SDK ile derle. Masaüstünü derledikten sonra kökte `cargo build --release --locked --offline` ile CLI'ı da derle. PowerShell’de `.\desktop\packaging\windows.ps1 -FarDir KLASÖR` (klasör aşağıda anlatılıyor, onsuz denemek için `-NoFar`) ayrı kilit dosyalı `desktop/installer` paketini derler ve `dist` altında EXE ile ZIP’i hazırlar. `-Install` kurucuyu açar. Varsayılan işlem kurulum yapmaz. Hazır paketteki `windows-x64/install-windows.ps1` kullanıcı için Başlat kısayolu oluşturur ve aynı addaki önceki kurulumun dosyalarını günceller.

**Uzak bilgisayarlar için programlar.** Pencere, SSH ile kurduğu terminal uygulamalarını içinde taşır. Derlerken `HUDDLEMUX_FAR_DIR` onların klasörünü gösterir: `huddlemux-macos-arm64`, `huddlemux-linux-x64` ve `huddlemux-windows-x64.exe`. Hepsi pencereyle aynı commit’ten derlenmiş olmalı, yoksa derleme durur. `--release` ile üçü de gerekir, biri eksikse derleme durur. Deneme derlemesinde eksik olan için yalnızca uyarı yazılır. O pencerede **Kur** yine görünür, eksik sisteme rastlayınca bir şey kopyalamadan bunu söyler. Değişken yoksa pencere kurulum önermez, `--release` bunu uyarı olarak yazar. `windows.ps1`, değişken veya `-FarDir` verilince Windows programını o klasöre ekler ve pencereyi kendisi derler. Hazır pencere alan `-Binary` ile birlikte verilemez. Programlarsız paket için `-NoFar` yazılır.

**macOS ve Linux.** Pencere bu sistemler için artık geliştirilmiyor ve paketlenmiyor. Kaynaktan derlenebilir ama denenmez. `sh desktop/packaging/macos.sh` Mac için SSH kurulum paketini de hazırlar.

Windows programlarının simgesi ve **Özellikler → Ayrıntılar** bilgileri derlemede `desktop/packaging/stamp.rs` ile yazılır. Sürümün yanındaki kod, derlenen commit’tir. Git olmadan derlersen yalnız sürüm yazar. Simgenin çizimini değiştirirsen `python3 -B scripts/icon.py` ile `huddlemux.ico` dosyasını yenile.

Windows’ta konsolsuz GUI, HTTPS için rustls kullanır. Windows CLI, [WinHTTP](https://learn.microsoft.com/en-us/windows/win32/api/winhttp/nf-winhttp-winhttpopenrequest) ve [Windows konsolunu](https://learn.microsoft.com/en-us/windows/console/setconsolemode) kullanır. Unix’te doğrudan API bağlantısı sistem libcurl kütüphanesini gerektirir. Git paneli ve yerel inceleme için Git gerekir.

### İlk açılış

Pencere bu bilgisayarda ilk kez açılınca karşılama ekranı gelir. Sırayla görünümü, asistanları, yeni sohbetin modelini ve yetkisini, alt ajanları, eski sohbetleri ve günlük alışkanlıkları sorar. Her seçim hemen geçerli olur ve kaydedilir. Pencereyi ortada kapatırsan sonraki açılış aynı adımdan sürer.

- **Hepsini varsayılan bırak** hiçbir ayarı değiştirmeden ekranı kapatır.
- **Şimdilik geç** seçtiklerini korur. Sonraki açılışta devam etmek isteyip istemediğin bir kez sorulur.
- Enter sonraki adıma, Esc öncekine geçer. Üstteki adımlardan birine basınca doğrudan oraya gidersin.

Güncellemeden sonra ekran kendiliğinden açılmaz, yalnızca bir kez haber verilir. **Ayarlar → Genel → Karşılama ekranı** onu şimdiki ayarlarınla yeniden açar.

### Pencereyi kullanma

**Yeni sohbet** ekranında doğrudan yaz. Başlıktaki proje adına basınca başka bir proje seçersin; yazdıkların, model ve çaba seçimin yeni projeye geçer. Yalnızca o sohbet için seçtiğin Otomatik ve Tam yetki geçmez. Altındaki düğmeler kurulu asistanlar arasında değiştirir. Yeni sohbet, o asistan için en son seçtiğin model ve çabayla başlar. Kotayı hızlı tüketen `max` ve üstü çaba düzeyleri ile izinler yeni sohbete geçmez. Hep aynı asistan, model, çaba veya yetkiyle başlamak istersen bunları **Ayarlar → Sohbet → Yeni sohbetler** bölümünde seç. SSH ile açtığın sohbetlerde de geçerlidir. Uzak bilgisayarda olmayan bir model veya çaba kullanılmaz, mesaj kutusunun altında bu yazar. Kutunun altındaki satırlar projedeki son sohbeti açar ya da bir ilk mesajı kutuya yazar; mesaj sen göndermeden gitmez. Sol sütun açık sohbetleri ve bütün projelerin geçmişini listeler. Çalışan, izin bekleyen ve yanıtı hazır olan sohbetler bunu satırında yazar. Yanıtı bitip alt ajanları süren bir sohbet “10 ajan çalışıyor” der, çalışıyor sayılır. **Tüm projeler** menüsü listeyi tek projeye indirir. Ayarlar ve Kullanım sol alttadır.

Ctrl/Cmd+K ile her şeyi tek alandan bul: komutlar, sohbetler, projeler, temalar, ayar sayfaları ve tek tek ayarlar. Bir ayarı seçince sayfası açılır ve satırı kısa süre işaretlenir. Sohbetler başlık, proje, asistan ve oturum kimliğinin başıyla bulunur; “claude ödeme” yazmak ikisini birden arar. Türkçe harfleri yazmadan da arayabilirsin. **Mesajlarım** bu sohbette yazdıklarını listeler; uzun bir sohbette son satırdaki **Önceki mesajları yükle** listeyi tamamlar. `>` ile başlayan metin yalnızca komutları gösterir. Şu an yapılamayan komutun yanında nedeni yazar. Ctrl/Cmd+Shift+F doğrudan sohbet listesini açar.

Bir satırın **…** menüsünden sohbeti yeniden adlandır, sabitle, arşivle, klasörünü göster veya sonraya bırakmak için **Okunmadı yap**. Üst çubuktaki başlığa tıklamak da adı değiştirir. Asistanın ad vermediği sohbet, ilk mesajındaki ilk anlamlı sözle anılır. Verdiğin adlar ve arşiv yalnızca bu bilgisayarda tutulur, asistanın kaydı değişmez. Üst çubuğun **…** menüsündeki **Sohbeti dosyaya kaydet…** konuşmayı Markdown olarak yazar. Henüz yüklemediğin eski mesajlar kayıttan okunur, adımlar ve düşünme özeti dosyaya girmez. SSH sohbetinde yalnızca yüklenen bölüm yazılır ve dosya bunu söyler.

**Otomatik çalıştırmalar** · Bir betiğin ya da başka bir asistanın `codex exec` ile başlattığı her Codex sohbeti, çalışırken de sol listedeki bu kapalı klasörde durur. Claude’un bir programla aynı klasörde aynı sözlerle en az üç kez başlattığı sohbetler de oraya girer. Huddlemux’ta sürdürdüğün, adlandırdığın, renklendirdiğin, sabitlediğin ya da klasöre koyduğun sohbet listede kalır. Claude’un bir komutla başlattığı ajan ayrıca [o sohbetin alt ajan listesinde](#betikle-başlatılan-codex-ajanları) görünür.

**Ayrı pencerede aç** sohbeti taslağı, notları ve sıradaki mesajlarıyla ikinci bir Huddlemux penceresine taşır; sıra duraklatılmış gelir. Yanıt sürerken, bir istek beklerken ya da arka planda iş varken yapılamaz. O sohbeti ilk pencerede açmak istersen kendi penceresi öne gelir. Ayrı pencereyi kapatınca göndermediğin yazılar ilk pencereye döner. İzin seçimin ve plan modu da taşınır; **Otomatik** ve **Tam yetki** taşınmaz, yeni pencerede yeniden seçersin. SSH sohbetlerinin zaten kendi penceresi vardır.

**Ayarlar → Talimatlar ve bakım** Claude ve Codex’in bu projede ve kullanıcı klasöründe bulduğu talimat dosyalarını, becerileri, alt ajanları, komutları, MCP sunucularını, eklentileri ve kalıcı izinleri listeler. Her satır geldiği dosyayı gösterir ve onu düzenleyicide açar. Huddlemux bu dosyaları yalnızca okur, gizli olabilecek değerleri göstermez.

Huddlemux’u kapatıp açtığında kaldığın yerden devam edersin: açık sohbetler sırasıyla, göndermediğin yazılar ve görseller, sırada bekleyen mesajlar ve pencerenin boyutu geri gelir. Kapattığın bir sohbet adımlarıyla, planlarıyla ve gönderdiğin görsellerle açılır. Mesajlar sohbetin kendi kaydından okunur, bu yüzden açık bir sohbet ne kadar uzun olursa olsun geri gelir. Göndermediğin yazıların toplamı 2 MiB’ı aşarsa en yenileri saklanır, eksik kalan sohbette bu yazar. Bekleyen mesajlar duraklatılmış gelir, sen sürdürmeden gönderilmez. Kapattığın sohbette kalan yazı, sohbeti yeniden açınca kutuya döner. Hiç gönderilmemiş bir sohbeti kapatırsan çıkan bildirimdeki **Geri al** onu geri getirir. Uzak bilgisayardaki sohbetin yazısı bağlanıp o sohbeti açınca gelir, Huddlemux kendiliğinden bağlanmaz. **Ayarlar → Genel → Kaldığım yerden devam et** kapalıyken hiçbiri saklanmaz.

Çalışan bir sohbeti kapatırken veya sohbetler, arka plan görevleri, bir Git işlemi ya da paylaşım sürerken Huddlemux’tan çıkarken neyin duracağı yazılır ve sorulur. Bağlantısız da süren SSH yanıtları çıkınca durmaz, onlar için sorulmaz. Sohbetini kapatırsan onlar da durur. Esc ve **Vazgeç** her şeyi olduğu gibi bırakır. Soru açıkken yeniden çıkmak istersen Huddlemux beklemeden kapanır.

Üst çubuğun sağında düzenleyici düğmesi, Git değişiklikleri, görevler, ayrıntılar ve sohbet menüsü durur. Düzenleyici düğmesi projeyi VS Code, Cursor, Zed veya JetBrains ürünlerinden kurulu olanda açar; yanındaki ok başka birini seçer ve seçimin hatırlanır. SSH projesi, bunu destekleyen düzenleyicinin kendi uzak bağlantısıyla açılır. Sol sütun kapalıyken izin bekleyen, hata alan ve yanıtı hazır olan sohbetler de burada görünür. **Zil** açık bütün pencerelerdeki ve SSH bilgisayarlarındaki sohbetlerden seni bekleyenleri ve çalışanları listeler, birine basınca kendi penceresi öne gelir. Penceresi açık olmayan bir bilgisayarın sohbetleri listede yer almaz. Mesajın kendi menüsünde kopyalama ve yanıt ayrıntıları vardır. Yazma alanındaki **+** komutları, model adı asistanı ve modelleri, yanındaki düğmeler desteklenen çaba ve modu açar. Yanıt sürerken seçtiğin model ve çaba sonraki mesajda geçerli olur.

**Ayarlar → Sohbet → Ayrıntı düzeyi** yanıtın arkasındaki işin ne kadarını göreceğini belirler. **Kapalı** yalnızca durumu, süreyi ve izin isteklerini, **Orta** düşünme özetini, planı, adımları ve değişen satırları, **Yüksek** ayrıca modelin tam adını ve her adımın saatini gösterir. **Tam** terminaldeki ayrıntılı görünüm gibidir: komutların tamamı ve çıktıları açık durur. Her düzeyde yalnızca süren düşünce açıktır; biten düşünce **Düşündü** ve ilk sözleriyle tek satıra iner, basınca açılır. **Düşünceleri göster** ve **Araç adımlarını göster** ayrı ayrı kapanır. Mesaj kutusunun üstündeki **Bekleme sözcükleri** pencerenin dilindedir, aynı sayfadan başka bir tür seçebilirsin. İçlerinde şifre gibi gizli bir bilgi varsa o da görünür. Adımların yanıt sürerken açık kalması ve bitince daralması aynı sayfadadır. Bu seçim yalnızca görünümü değiştirir, çaba ise modelin çalışma ayarıdır. Özet, asistanın yayımladığı bilgilerle sınırlıdır. Önceki turun özeti sekmede kalır. Tamamlanamayan turun kartı ne olduğunu ve ne yapabileceğini yazar: model reddinde **Model değiştir**, giriş ve kurulum sorununda **Bağlantıları aç**, dolan kotada yenilenme zamanı ve varsa öbür hesabınla, yoksa kurulu başka bir asistanla sürdürme düğmesi. Yanıtsız kalan mesajın orada mesaj kutusunda bekler. **Yeniden dene** aynı mesajı gönderir; yeni taslağın ve ilk hata yerinde kalır. Kısmi yanıtta önce durumu kontrol et. İşlemlerin kendiliğinden yinelenmesi engellenir.

1. Proje seç. Arşiv yüklenirken ve proje seçmeden önce de yazabilirsin. Projeyle ilgisi olmayan bir soru için **Projesiz sohbet**’i seç; sohbet Huddlemux’un kendi boş klasöründe çalışır ve menüsündeki **Projeye taşı…** ile bir projede sürer. Sol üstten tüm projelere geçebilir, listeyi projeye göre gruplayabilir, bir başlığı sabitleyebilir veya konuşma arayabilirsin. Ctrl/Cmd veya Shift ile basınca birkaç sohbeti birden seçer, birlikte arşivlersin. Açık konuşmayı seçmek aynı sekmeye döner.
2. `/connect` veya model menüsünden bir asistan seç. Menüde oklarla ilerle ve Enter ile seç. Bir sohbeti başka asistanla sürdürürken önceki mesajları aynı sekmede okuyabilirsin. Yeni asistana gidecek alıntıları ve varsa bekleyen mesajlarını [göndermeden önce gözden geçir](#mesaj-sırası-geçiş-ve-ikinci-görüş). `/model`, `/effort` ve desteklendiğinde `/mode` asistan seçeneklerini kullanır. `/thinking` ekranda gösterilen ayrıntıyı değiştirir. Ham düşünceler gösterilmez. `//` ile başlayan mesajın ilk eğik çizgisi çıkarılır.
3. Enter gönderir, Shift+Enter yeni satır ekler. Yanıt sürerken Enter mesajı sıraya ekler, Ctrl/Cmd+Enter onu yanıta iletir. Asistan bunu desteklemiyorsa mesaj sıraya girer. Desteklenen sohbetlerde yazarken **Yanıta ilet** düğmesini de kullanabilirsin. İletilen mesaj sohbette kendi baloncuğunda durur. Altındaki satır asistan onu okuyana kadar **İletildi, asistan henüz okumadı** ve geçen süreyi, okuduktan sonra **Yanıt sürerken gönderildi** yazar. İlki okunmadan bir mesaj daha iletirsen sırayla gider. Asistan mesajı okuduğunda çalışan komut devam edebilir. Enter’ın ne yapacağını ve yanıt sürerken yazdığın mesajın nereye gideceğini **Ayarlar → Sohbet**’ten seçersin. Metni doğrudan seçip Ctrl/Cmd+C ile kopyala. Seçince çıkan çubuk seçimi mesajına alıntılar, onun için yan soru sorar veya kopyalar. `Kaynak` ham Markdown metnini açar. `Kopyala` tüm metni alır. Kod blokları dillerinin renkleriyle çizilir; başlığındaki düğmeler kodu kopyalar, uzun satırları böler ya da kaydırır ve bloğu bütün pencerede, satır numaralarıyla açar. Uzun bloklar 160 satırlık sayfalara ayrılır. Yanıtta geçen proje dosyasına tıklamak onu düzenleyicide, belirtilmişse o satırda açar. Yanıttaki tam bir yol (`E:\Raporlar\hafta.md` gibi) da tıklayınca açılır; dosya burada yoksa bunu söyler. SSH sohbetinde dosya bu bilgisayara getirilir ve geçici, salt okunur bir kopyası açılır; projenin dışındaki bir dosya için sohbette tam yolunun geçmiş olması gerekir. Anahtar ve giriş dosyaları ile Windows kısayolları getirilmez. Diğer bağlantılara tıklamak adresi panoya kopyalar; çıkan bildirimdeki `Tarayıcıda aç` yalnızca `http` ve `https` adreslerini açar.

   `@` yazınca projenin dosyaları açılır: adının bir parçasını yaz, Enter veya Tab ile mesaja ekle. `.gitignore` içindeki dosyalar listeye girmez. Dosyaların altında **Sohbetler** durur: adının bir parçasını yazıp eski bir sohbeti seçince kutunun üstünde etiket olarak bekler ve mesajınla alıntı olarak gider. Etikete basınca gidecek metni görürsün. İçlerindeki parola ve anahtarlar `[REDACTED]` olarak gizlenir, bağlantılar ve dosya yolları olduğu gibi gider. Yalnızca gizli bilgi içeren mesajlar alınmaz. Bir mesaja en çok 5 sohbet eklenir. Proje dışındaki dosyayı `+` düğmesiyle seç ya da pencereye bırak. `/` ya da `+` yanındaki **Komutlar** düğmesi hem Huddlemux’un hem de asistanın kendi komutlarını gösterir; asistan komutları oturum başladıktan sonra gelir. Aynı adı taşıyan asistan komutu iki eğik çizgiyle gider (`//review`). Bilinmeyen bir komut gönderilmez, metin kutuda kalır. Kutu boşken ↑ önceki mesajlarını getirir. SSH sohbetinde dosyalar uzak bilgisayardaki projeden gelir. Bunun için oradaki Huddlemux da güncel olmalı.

   8 KiB’tan ya da 120 satırdan uzun bir metin yapıştırınca kutunun üstünde etiket olarak bekler ve mesajınla gider. Etikete basınca metni görür, **Kutuya yaz** ile kutuya alırsın. Tek seferde en fazla 1 MiB yapıştırılır, mesajın tamamı 96 KiB’ı geçemez.

   Mesajın birkaç sözden uzunsa kutunun altında **Toparla** çıkar. Aceleyle yazdığın metni aynı dilde açık bir isteğe çevirir. Dosya adlarını, yolları, kodu ve `@dosya` etiketlerini korur; biri yeni metinde yoksa bunu yazar. Eski ve yeni metni birlikte görür, **Kullan** ya da **Kalsın** dersin. Kendiliğinden göndermez, **Geri al** önceki metnini getirir. Yalnızca basınca çalışır ve kullandığın asistanın en ucuz modeliyle kotandan biraz harcar. ACP asistanlarında bu işi Claude Code yapar.

   Claude Code yanıttan sonra boş kutuda sonraki mesajı soluk yazıyla **önerebilir**. Tab ile kutuya alırsın, yazmaya başlayınca kaybolur. Öneri kotandan çok az harcar. Codex ve Antigravity öneri sunmaz. İkisini de **Ayarlar → Sohbet**’ten kapatabilirsin. SSH sohbetlerinde uzak bilgisayardaki Huddlemux da bunları bilmelidir.

   Sık yazdığın bir metni **istem** olarak kaydet: kendi mesajının menüsünden **İstem olarak kaydet…** seç ya da `/prompts` yaz. Sonra her sohbette `/` yazıp adını seçince metin kutuya gelir, kendiliğinden gönderilmez. `/ad ek sözler` yazıp Enter’a basarsan sözler metnin altına eklenir. Ctrl/Cmd+S yazdığın mesajı görselleriyle kenara koyar, boş kutuda geri getirir. Kenardaki taslakları başka bir sohbette de kullanabilirsin, sayıları kutunun altında yazar. İkisi de bu bilgisayarda, `~/.huddlemux/desktop-shelf.json` içinde durur.

   Mesaja **fotoğraf ve dosya** eklemek için yapıştır, pencereye bırak ya da `+` → **Fotoğraf veya dosya ekle…** ile seç. PNG, JPEG, GIF ve WebP desteklenir. Bir mesaja en fazla 10 görsel ekleyebilirsin. Her biri en fazla 20 MB, toplamı en fazla 50 MB olabilir. Görsele basınca tam ekranda açılır. ← ve → ile aralarında gezebilirsin. Doğrudan API sohbetlerinde fotoğrafı [telefondan](#telefondan-fotoğraf-ve-metin-dosyası-gönderme) ekleyebilirsin. Görsel kabul etmeyen bir ACP asistanına dosyanın yalnızca adı yazılır.

   Göndermeden önce **görselin üzerine çizebilirsin**: küçük resmin köşesindeki kaleme bas. Ok, kutu, serbest kalem, yazı, numaralı işaret, gizleme ve kırpma 1’den 7’ye kadar olan tuşlardadır. **Gizle** seçtiğin yerin üstünü karelerle kapatır, gönderilen görselde altındakinden bir şey kalmaz. Ctrl+Z geri alır, Ctrl+Y yineler, Enter ya da **Bitti** çizimi mesajdaki görselin yerine koyar. Mesaj gidene kadar kaleme yeniden basıp çizdiklerini değiştirebilirsin. Asıl dosyana dokunulmaz.

   Windows’ta `+` → **Ekran görüntüsü al…** ya da Ctrl+Shift+S, Windows’un ekran alıntısı aracını açar. Seçtiğin yer mesaja eklenir. Vazgeçersen hiçbir şey eklenmez.

   **Yanıt sürerken** mesajı ekleriyle sıraya alabilirsin. SSH sohbetinde sıradaki mesajın metni uzak bilgisayarda saklanır. Ekler gönderilene kadar bu cihazda kalır. SSH üzerinden bir mesajda en fazla 10 dosya, dosya başına 32 MB aktarılabilir.

   SSH bağlantısı gönderim sırasında kesilirse mesaj karşı tarafa ulaşmış olabilir. Yeniden açtığında **Teslimi denetle** kartı görürsen önce sohbetin sonunu kontrol et. **Kutuya yaz** mesajı ve eklerini düzenleme alanına alır. Yeniden göndermek için gönder düğmesine basman gerekir. Birden fazla mesaj kurtarıldıysa kartlar sırayla açılır.

   Soruya yanıt yazarken, dosya yüklerken veya uzak bilgisayarın sıraya eklemeyi onaylamasını beklerken karttaki mesaj saklanır. İşlem bittiğinde **Kutuya yaz** yeniden görünür. İki kart arasında uygulamayı kapatıp açsan da mesajların ve eklerinin sırası korunur.

   - **Yanıta ilet** seçtiğin mesajı yanıtı kesmeden iletir. Codex görselleri de alabilir. SSH üzerinden görsel iletmek için uzak bilgisayardaki Huddlemux CLI da bu özelliği desteklemeli. Ajanın sürmekte olan komutu tamamlaması gerekebilir.
   - **Sırayı duraklat** bekleyen mesajları sırada tutar. Çalışan yanıt sürer. **Sırayı sürdür** ile beklemeyi kaldırabilirsin.
   - İlk mesajın yanındaki **Durdur ve gönder** çalışan yanıtı keser. Durduğu doğrulanınca ilk mesajı ekleriyle yeni turda gönderir. Önce başka bir mesaj gitsin istiyorsan onu sırada yukarı taşı. Sıra boşsa aynı işlemi taslağın yanındaki ⚡ düğmesiyle yapabilirsin.

   Bağlantı koptuğu veya asistan sustuğu için yanıt **kesilirse** altında nedeni ve **Devam et** durur: aynı sohbette asistan kaldığı yerden sürdürür. **Baştan dene** mesajını yeniden gönderir. **Bağlantıları aç** yalnızca oturum açman gerektiğinde çıkar.

   Terminalde `claude` veya `codex` ile yürüttüğün sohbet, pencerede açıkken **canlı izlenir**: yazdığın mesaj, adımlar ve biten paragraflar yaklaşık bir saniye içinde görünür. Claude Code ve Codex’in bu sohbete bağlı alt ajanları aynı turda listelenir. Ana yanıt bittikten sonra arka planda sürenler de izlenir. Terminalde açtığın yeni sohbet yaklaşık beş saniyede listeye girer. Yanıt sürerken yazma alanının üstünde bunun terminalde çalıştığı yazar. O sırada gönderdiğin mesaj kutunun üstünde bekler ve yanıt bitince kendiliğinden gider. Beklemek istemezsen **Kopyada hemen gönder** aynı konuşmayı süren yanıttan önceki yerinden yeni bir sohbette sürdürür. Kopya, o anda süren yanıtı bilmez. **Vazgeç** mesajı kutuya geri koyar. Terminaldeki yanıtı durdurursan mesaj gitmez, Huddlemux sana sorar. Süren bir yanıtın içine dışarıdan mesaj sokmanın belgelenmiş bir yolu yoktur. İki program da bir metni ancak bitince diske yazar, bu yüzden yanıt harf harf değil, bölüm bölüm gelir. Uzun bir son yanıt tek parça halinde görünebilir. Terminalin sorduğu izinler burada görünmez. Terminal turun ortasında kapanırsa sohbet yarım saate kadar çalışıyor görünür. Sohbet pencerede açık değilse listede yalnızca zamanı yenilenir.

   `Bu sohbette ara` aranan sözü mesajlarda işaretler ve kaç yerde geçtiğini yazar. Enter daha eski, Shift+Enter daha yeni yere gider; söz katlanmış bir turda, uzun bir mesajın devamında ya da uzun bir kod bloğundaysa orası açılır. Yüklü mesajlar bitince sohbetin diskteki eski kayıtları da taranır. Büyük küçük harf ve Türkçe harf işaretleri fark etmez.

   Yanıttaki **Mermaid şemaları** çizilir: `flowchart` ve `graph`, `sequenceDiagram`, `stateDiagram`, `classDiagram`, `erDiagram`, `pie` ve `gantt`. Yanıt yazılırken kod görünür, blok bitince çizim gelir. **Çizim** ve **Kod** düğmeleri ikisi arasında geçer, kopyalama düğmesi her zaman kodu verir. Çizime basınca bütün pencerede açılır: `+` ve `−` ile ya da Ctrl/Cmd basılıyken tekerlekle yakınlaştır, Esc ile kapat. Başka türler, okunamayan ve çok büyük şemalar kod olarak kalır, altında nedeni yazar.

   **LaTeX formülleri** de çizilir. `$$…$$` ve `\[…\]` ayrı satırda durur; üstüne gelince kodunu görür, büyütür veya kopyalarsın. Satır içindeki `$…$` ve `\(…\)` harflerle yazılır: x², αᵢ, ≤. Böyle yazılamayan formül olduğu gibi kalır. `$5` gibi tutarlar ve `$HOME` gibi adlar formül sayılmaz. Yanıtı kopyalayınca ve dışa aktarınca asıl metin gelir; fareyle seçtiğin parça ekranda göründüğü gibi kopyalanır. Aranan söz bir şemanın ya da formülün içindeyse kodu görünür. Çizim bu bilgisayarda yapılır, internete hiçbir şey gitmez. Terminal ve telefon sayfası kodu gösterir.

   Claude Code’da bağlam dolunca konuşmanın o ana kadarki bölümünün yerini bir özet alır. Sohbette o yerde **Konuşma özetlendi** satırı durur, tıklayınca özet açılır. Bu özet senin mesajın sayılmaz.

   `Tüm sohbetlerde ara` başlıkların yanında bu bilgisayardaki bütün sohbetlerin mesajlarına da bakar. En son kullandığın sohbetten geriye gider ve buldukça sözün geçtiği satırı listeler. Sonuca basınca sohbet açılır, `Sohbette ara` o sözle dolu gelir. Arama sırasında hiçbir şey bilgisayarından çıkmaz. SSH ile bağlandığın bilgisayarın penceresinde aynı arama o bilgisayarda çalışır: orada açık olan bütün klasörlerin sohbetlerine bakar ve buraya yalnızca sözün geçtiği satır gelir. Oradaki Huddlemux eskiyse yalnızca başlıklar ve açık projenin mesajları aranır.
4. Bir asistan izin istediğinde veya soru sorduğunda kart yazma alanının üstünde açılır. Komut, dosya farkı ve gerekçe kartta olduğu gibi görünür. **Bu sohbette izin ver** yalnızca asistan sunduğunda çıkar ve neyin artık sorulmayacağını yazar. İzin sohbetten uzun yaşayabiliyorsa aynı düğme **Her zaman izin ver** olur. Projenin dışındaki bir klasörde çalışacak istek, klasörünü başlığın altında altın renkle gösterir. Claude Code’da **Nedeniyle reddet** gerekçeni ajana iletir. Soruda bir seçeneğe tıkla veya kutu boşken numarasına bas. Son satır her zaman **Kendi yanıtın**: alanı kartın içindedir, tıklayınca, numarasıyla ya da oklarla oraya gelirsin, boş kutuya yazmaya başlayınca da yazdıkların oraya gider. Enter yanıtlar, Shift+Enter yeni satır açar. Birden fazla seçilebilen soruda seçtiklerin ve yazdığın birlikte gider. Yanıtın hemen asistana ulaşır, sırada bekleyen mesajların önüne geçer. Soru gelmeden önce kutuda başladığın mesaj yanıt sayılmaz; istersen **Kutudaki metni yanıt say**’a bas. Sohbeti kart açıkken de okuyabilirsin. Verdiğin yanıt sohbette kalır, gizli yanıtın metni saklanmaz. Yeni açılan kart ilk 0,7 saniyede yanıt almaz; böylece o anda başka yere yaptığın tıklama izne dönüşmez. Yerel istekler, sorular ve planlar sen yanıtlayana kadar bekler. SSH izinlerinde süreyi uzak bilgisayar belirler. Yeni sürümde sınır 30 dakikadır. Eski sürümlerde süre değişebilir.

   **İzin kartını yeniden açmak için** sohbet başlığındaki **İzin bekliyor** düğmesine bas. **Mesaja dön** taslağını geri gösterir. Bir dakika yanıtlanmayan izin için bir kez daha uyarı gelir. Arka planda bildirim tercihlerin geçerlidir. Diğer sohbetlerdeki istekleri `/recovery` → **İsteği göster** ile açabilirsin. SSH’ta kart görünmüyorsa sohbetin **…** menüsünden **İzinleri yenile**’yi seç. Bu işlem mevcut turu denetler, komutu onaylamaz ve mesajı yeniden göndermez.

   Huddlemux arka plandayken bir sohbet izin veya yanıt beklediğinde, hatayla durduğunda ya da yanıtı hazır olduğunda sistem bildirimi gelir. Bildirimde sohbetin başlığı ve kısa bir durum yazar. Tıklayınca o sohbet açılır, sohbeti açınca bildirim kalkar. Windows’ta isteği bildirimden reddedebilir veya hazır yanıta karşılık yazabilirsin. **Ayarlar → Genel → Bildirimler** ile yalnızca gerekince gösterilir, sessize alınır veya kapanır. İçeriği göstermek başta kapalıdır; açarsan kilit ekranında da görünebilir. Açıkken kısa ve tamamı görünen bir komuta bildirimden **İzin ver** diyebilirsin; asistan bir gerekçe yazdıysa isteği sohbette okuyup yanıtlarsın. Pencere başlığı bekleyen sohbetlerin sayısını da gösterir.
   **Çaba düzeyi → Otomatik** satırı asistanın bildirdiği düzeyi gösterir. Yanıt başlamadan önce varsa modelin ayarlardaki varsayılanını görürsün. SSH sohbetlerinde bu bilgi uzak bilgisayardan gelir. Düzeyi belirleyemediğinde Huddlemux “Düzey bildirilmedi” yazar.

   Yazma alanındaki kalkanlı düğme **İzinler** menüsünü açar ve seçtiğin izni gösterir. Bu izin, asistanın ne kadar serbest çalışacağını belirler. Codex ve Claude Code’da beşi de, Antigravity, OpenCode ve Copilot’ta **Kendi ayarların** ile **Tam yetki** vardır; bu üçünün kendi çalışma modları aynı menüde altta durur:

   | İzin | Asistan ne yapar |
   |---|---|
   | Kendi ayarların | Asistanın kendi içindeki ayarların geçerli olur. Başka bir şey seçmediysen her sohbet böyle başlar. |
   | Önce sor | Yalnızca okur ve ayarlarında izin verdiklerini yapar, gerisini önce sana sorar. |
   | Düzenlemeler serbest | Projedeki dosyaları sormadan değiştirir, projeyle sınırlı komutları da sormayabilir, gerisini sorar. |
   | Otomatik | Sana sormadan çalışır, riskli adımlara asistanın otomatik denetimi karar verir. |
   | Tam yetki | Terminaldeki “bypass permissions”. Neredeyse hiçbir adımı sormaz, her dosyayı değiştirebilir ve her komutu çalıştırabilir. |

   Yeni sohbetlerin hangi izinle başlayacağını **Ayarlar → Sohbet → Yeni sohbetin yetkisi** belirler, açık sohbetler değişmez. Orada **Tam yetki** seçersen Huddlemux her açıldığında, her bilgisayarda ilk mesajından önce bir kez onay ister. İzni bilmeyen bir asistan veya eski bir Huddlemux kendi ayarlarıyla çalışır ve bu mesaj kutusunun altında yazar.

   Mesaj kutusundaki seçim yalnızca o sohbet içindir, diske yazılmaz ve Huddlemux kapanınca unutulur. **Tam yetki** her seçildiğinde ayrıca onay ister. **Ayarlar → Sohbet → Tam yetkiyi hatırla** bunu değiştirir: **Program kapanana kadar** ya da **Bu projede hep**. Sonuncusu proje için saklanır, bu ayarı geri alınca silinir. Asistan seçtiğin izni kabul etmezse yazma alanının altında altın renkle yazar ve düğme geçerli olanı gösterir. SSH ile açtığın sohbette de aynı seçimler vardır ve uzak bilgisayarda geçerli olur; oradaki Huddlemux eskiyse seçim görünmez, o bilgisayardaki ayarlar geçerlidir.

   Codex ve Claude Code sohbetlerinde **Tam yetki** ile başlarsan Huddlemux standart komut, dosya ve ağ izinlerini tek tek otomatik onaylar. Buna dosya silme komutları da dahildir. Claude Code’un standart Bash ve PowerShell komutlarına her seferinde yalnız o işlem için izin verilir. Engellenen komutlar listen boş değilse PowerShell komutları yine sana sorulur. Yanıt sürerken **Tam yetki** seçimini onaylarsan aynı işlem bekleyen ve yeni istekler için hemen başlar. Başka bir moda geçince Huddlemux otomatik onayı durdurur. Codex kendi izin modunu sonraki mesajda değiştirir. Çalışan yanıtı hemen durdurmak için **Durdur**’u kullan.

   Plan modunda, kalıcı izinlerde, MCP isteklerinde ve asistanın sana yönelttiği sorularda bu otomatik onay geçerli değildir. Engellediğin komutlar engelli kalır. Kuralların denetlenemediği veya asistanın tam yetkiyi kabul etmediği durumlarda izin kartı görebilirsin. SSH bağlantısı kesikken yaptığın seçim devam eden yanıta uygulanmadıysa sohbetin izin menüsünden **Tam yetki**’yi yeniden seçip o yanıt için onaylayabilirsin.

   Yanındaki **Plan** düğmesi asistandan önce yalnızca plan ister. Mesaj kutusunda Shift+Tab ve `/plan` aynı işi yapar. Hazırlanan plan sohbette bir kartta açılır. **Planı uygula** işi aynı sohbette başlatır. **Yeni sohbette uygula** planı, geçmişi olmayan yeni bir sohbete taşır; Otomatik ve Tam yetki oraya geçmez. Değişiklik istiyorsan planda bir yeri seçip **Mesaja ekle**’ye bas veya doğrudan aşağıya yaz. Karttaki düğmelerle planı kopyalayabilir veya `.md` dosyası olarak kaydedebilirsin.
5. Yanıtın altındaki kartta o tur sırasında değişen dosyalar durur. **Farkı aç** satırları gösterir, **Geri al** dosyaları turdan önceki haline döndürür. Ayrıntısı [Turun değiştirdiği dosyalar](#turun-değiştirdiği-dosyalar) bölümündedir. Projenin bütün değişiklikleri Git sayfasındadır. Yanıtın altında o yanıtta harcanan token ve API fiyatı yazar. Sağdaki **Ayrıntılar** paneli pencerede yer olduğu sürece açık durur; bağlamın ne kadar dolduğunu, kalan kotayı, sohbette harcanan token’ı ve API fiyatını, asistanın çalışma süresini, hangi aracın kaç kez çalıştığını, alt ajanları, son planı, asistanın arkada çalışır bıraktığı komutları ve sohbeti terminalde sürdürme komutunu toplar. Fiyat, aynı token’ların API’den alınınca tutacağı paradır, aboneliğinden kesilmez. Asistanın çalıştırdığı komut mesaj kutusunun üstünde yazar. Beklemeden arkada sürdürdüğü komutlar da orada, süresiyle birlikte durur: yanıt yazılırken, yanıttan sonra ve SSH sohbetlerinde. Antigravity birkaç saniyeden uzun süren her komutu arkaya alıp bitmesini bekler. Arkadaki komutu **Durdur** ile kapatırsın; Antigravity tek bir komutu durdurmayı desteklemez. Bu bilgisayardaki sohbeti kapatınca hepsi durur. Değişen dosyalar yandaki **Değişiklikler** sekmesinde ve Git sayfasındadır. Klasör bir Git deposu değilse o sekme, asistanın adımlarında bildirdiği dosyaları listeler. Bağlam %60’ı geçince, asistan destekliyorsa **Sohbeti özetle** yer açar. Codex sohbetinde `/compact` da aynı işi yapar.

   Panelin üç sekmesi daha var. **Önizleme** çalışan siteni sohbetin yanında açar, ayrıntısı [Önizleme](#önizleme) bölümündedir. **Değişiklikler** projede commit edilmemiş dosyaları ve farklarını, **Dosyalar** projenin ağacını gösterir. Dosyalar salt okunur açılır; Git’in yok saydıkları listede yoktur, 2 MiB’tan büyük metinler ve ikili dosyalar burada açılmaz. Paneli kenarından çekerek genişletir, sağ üstteki düğmeyle bütün sayfaya açarsın. Esc geri döndürür. SSH sohbetinde ağaç, arama ve dosyalar uzak bilgisayardaki projeden gelir. `.npmrc`, `.netrc`, `.ssh` ve asistanların giriş dosyaları gibi anahtar tutan yerlerin içeriği gönderilmez.
6. Alttaki **Görevler** panelinde komut çalıştır, Codex’e veya Claude’a salt okunur bir görev ver ya da projenin ayrı bir kopyasını (Git çalışma ağacı) oluştur. Yeni bir sohbeti doğrudan kopyada başlatmak için [Projenin kopyasında sohbet](#projenin-kopyasında-sohbet) bölümüne bak. Panel; `package.json`, `Makefile`, `justfile`, `Cargo.toml`, `go.mod` ve benzeri dosyalardaki komutları önerir. Raptiyeyle kendi komutunu projenin listesine ekleyebilirsin. Önerilen komut da ilk seferinde onay ister. Çıktıyı **Çıktıyı mesaja ekle** ile taslağına al. Paneli kapatsan da çalışan görevler sürer. Program `PATH`’te yoksa asistanların arandığı klasörlerde de aranır, örneğin Homebrew ve nvm. Böylece Finder’dan açılan Huddlemux da `npm`’i bulur.
7. Kendi mesajının menüsünden **Düzenle ve yeniden gönder** o mesajı, **Buradan yeni sohbet** konuşmanın devamını yeni bir sohbete taşır. Eski sohbet değişmez, projedeki dosyalar da şu anki halinde kalır. Codex ve Claude Code (2.1.354 veya sonrası) konuşmayı o noktaya kadar kendisi bilir. Ötekilerde önceki mesajlar, hangilerinin gideceğini senin seçtiğin alıntılar olarak ilk mesaja eklenir. Asistan eski sohbeti o noktadan açamazsa karttaki **Alıntılarla sürdür** aynısını yapar.

   **Buraya dön…** sohbetle birlikte dosyaları da o mesajdan önceki haline getirir, mesajın kutuya gelir. Önce hangi dosyaya ne olacağını gösterip sorar, istersen yalnız sohbeti döndürürsün. Commit’ler, dallar, proje dışındaki dosyalar ve çalıştırılmış komutların sonuçları geri alınmaz. Sonradan değişmiş dosyaya dokunulmaz ve kaydı kalmayan yanıtlar yazılır. Yeni sohbete ilk mesajını gönderene kadar kutunun üstündeki **Dönüşü geri al** her şeyi eski yerine koyar. Sonrasında eski sohbetteki kartlarda **Yeniden uygula** durur, dönmeden önceki halin anlık görüntüsü de alınmış olur.
8. `Kullanım` bölümünde önce kalan kotalar, altında kullanılan token durur. Sayfa bütün projelerle açılır, istersen tek projeye geçersin. Dönemi, projeyi ve hesabı üstteki satırdan seç. Bir modele tıklayınca yalnızca o model sayılır, bir güne tıklayınca o günün dökümü yazılır. Günler bilgisayarının saatine göredir. Oturum bağlamı ve hesap kotası ayrı göstergelerdir. Tahmini API karşılığı fatura değildir. Fiyatı bilinmeyen modeller bu tahmine katılmaz ve sayfada adlarıyla yazılır.

Kota dolduğu için gitmeyen mesajı **Yenilenince gönder** ile bekletebilirsin. Huddlemux açık kalmalı; bilgisayar o sırada uyuduysa göndermeden önce, o sohbeti kapatırsan kapatmadan önce sorar. Bir yanıt veya görev çalışırken bilgisayar uyumaz, **Ayarlar → Genel**’den kapatabilirsin. SSH’deki bir yanıt da sayılır, çünkü bağlantı kesilince biter; kalıcı oturumlar sayılmaz. Asistanların giriş komutlarını yan paneldeki terminalde tek basışta çalıştırırsın. Windows’ta proje klasörünü ve bir sohbetin devamını ayrı bir terminal penceresinde de açabilirsin.

**Terminal sekmesi** yan panelde, projenin klasöründe gerçek bir terminal açar. SSH sohbetinde uzak bilgisayarda açılır. `vim`, `btop` ve parola sorusu gibi tuş bekleyen programlar da çalışır.

- Her projede en fazla 6 terminal açabilirsin. Paneli kapatınca ya da başka sohbete geçince çalışmayı sürdürürler, Huddlemux kapanınca biterler. Windows’ta terminalden açtığın pencereli programlar (`code .` gibi) açık kalır.
- Terminaldeyken kısayollar programa gider. **Shift+Esc** mesaj kutusuna döner, **Ctrl+Tab** sonraki terminale geçer, **Ctrl+Shift+T** yenisini açar, **Ctrl+Shift+W** kapatır.
- **Ctrl+Shift+C** ya da seçiliyken **Ctrl+C** kopyalar, **Ctrl+V** ya da sağ tık yapıştırır (macOS’ta **Cmd+C** ve **Cmd+V**). **Ctrl+Shift+E** seçileni mesaja alıntı olarak ekler.
- Fareyi kendisi kullanan programlarda yazı seçmek için **Shift**’i basılı tut. Bağlantılar Ctrl (macOS’ta Cmd) ile tıklanınca açılır.
- Kabuğu **Ayarlar → Genel → Terminal kabuğu** belirler.

### Eski sohbetler

Claude Code, 30 gün dokunulmayan sohbetleri kendisi siler. **Ayarlar → Eski sohbetler** bunu bu bilgisayar ve bağlı her uzak bilgisayar için ayrı ayrı değiştirir. Bir bilgisayarda bu hafta silinecek sohbet varsa pencere bunu bir kez haber verir. Uzak bilgisayarın ayarını değiştirmek için orada en az bir klasör SSH’a açık olmalı.

- **Süre sınırı** · **Hiç silme** ya da gün sayısı. Huddlemux yalnızca Claude Code’un `settings.json` dosyasındaki `cleanupPeriodDays` değerini yazar, silen yine Claude Code’dur. Kuruluşunun koyduğu bir ayar varsa o geçerlidir.
- **Boyut sınırı** · Baştan kapalıdır. Klasör sınırı aşınca Huddlemux en eski sohbetleri kaldırır. Açık, çalışan, sabitlenmiş ya da son 7 günde kullanılmış sohbete dokunmaz. Sınırı koymadan önce kaç sohbetin ve kaç GB’ın gideceğini görür, onaylarsın.
- **Silmeden önce sıkıştırıp sakla** · Sohbetler gitmeden önce `$HUDDLEMUX_HOME/old-chats` altında sıkıştırılır. Listede ve aramada kalır. Mesaj yazınca sohbet eski yerine döner ve kaldığı yerden sürer. `claude --resume` sıkıştırılmış bir sohbeti Huddlemux dışında bulamaz. Sıkıştırılmışlar boyut sınırına dahil değildir ve kendiliğinden silinmez.

Terminalde aynı ayarlar, SSH ile açtığın kabukta da:

```sh
huddlemux storage                     # Durum
huddlemux storage --days never        # Hiç silme
huddlemux storage --days 90           # 90 gün
huddlemux storage --limit 20 --archive on
```

### Önizleme

Üzerinde çalıştığın siteyi sohbetin yanında görür ve kullanırsın. Sağ panelde küre işaretli sekmeyi aç ya da Ctrl/Cmd+K ile **Sayfayı önizle**’yi seç. Bu bilgisayarda yanıt veren sunucular listelenir; başka bir adresi yukarı yazabilirsin, `5173` gibi yalnızca port da olur.

- **Öğe seç** ile sayfada bir yere bas, ne değişmesini istediğini yaz ve **Mesaja ekle** de. Öğenin adı, yazısı, ölçüleri, görünümü, HTML’inin başı, sunucu bildiriyorsa kaynak dosyası ve küçük bir resmi mesajına eklenir. Bunlar mesajda sayfanın verisi olarak işaretlenir; etikete basıp gidecek metni okuyabilirsin.
- Sayfayı panelin genişliğinde, telefon (390), tablet (820) ya da masaüstü (1280) genişliğinde gösterebilirsin. Fotoğraf makinesi görünen yeri mesajına ekler.
- Sayfanın konsol hataları üstte sayılır. Sayıya basınca hataları okur, mesajına ekleyebilirsin.
- F5 yeniler, Alt+← ve Alt+→ geri ve ileri gider, F6 klavyeyi mesaj kutusuna geri verir, Esc öğe seçmeyi bırakır.

Bunun için bilgisayarındaki Edge, Chrome, Brave veya Chromium görünmeden çalışır. Kendi tarayıcındaki oturumların, çerezlerin ve geçmişin kullanılmaz; siteye önizlemede ayrıca giriş yaparsın. Tarayıcı bulunamazsa sayfayı **Tarayıcıda aç** ile kendi tarayıcında açarsın.

Bu bilgisayardaki `http` ve `https` adresleri sorulmadan açılır, başka bir siteye geçmeden önce sana sorulur. Dosya indirme, dosya seçme, yeni pencere, başka program açma ve kamera gibi izinler kapalıdır. Açılır listelerin (`select`) seçenekleri önizlemede görünmez; onlar için sayfayı tarayıcıda aç.

Sekme görünmezken sayfa durdurulur, beş dakika sonra tarayıcı kapanır. Geçici dosyaları `~/.huddlemux/preview` içindedir ve önizleme kapanınca silinir. Bilgisayar beklenmedik biçimde kapanırsa Huddlemux bir sonraki açılışında siler.

### Klavye kısayolları

| Kısayol | Eylem |
| --- | --- |
| Enter | Gönder, yanıt sürerken sıraya ekle |
| Ctrl/Cmd+Enter | Yanıta ilet |
| Shift+Enter | Yeni satır |
| @ | Projeden dosya veya eski sohbet ekle |
| / | Komut seç |
| ↑ | Boş kutuda önceki mesajı getir |
| Ctrl/Cmd+. | Yanıtı durdur |
| Ctrl/Cmd+Shift+Y | İsteğe bir kez izin ver |
| 1–9 | Boş kutuda sorunun seçeneğini işaretle |
| Esc | Kapat, vazgeç veya isteği reddet |
| Ctrl/Cmd+P | Model seç |
| Ctrl/Cmd+G | Çaba düzeyi seç |
| Shift+Tab | Mesaj kutusunda plan modu |
| Ctrl/Cmd+Shift+C | Son yanıtı kopyala |
| Ctrl/Cmd+S | Taslağı kenara koy veya geri getir |
| Ctrl/Cmd+Shift+S | Mesaja ekran görüntüsü ekle |
| Ctrl/Cmd+Shift+E | Seçili yazıyı mesaja alıntıla |
| Ctrl/Cmd+Shift+V | Metni olduğu gibi kutuya yapıştır |
| N | Farkta seçili satırlara not yaz |
| Ctrl/Cmd+N | Yeni sohbet |
| Ctrl/Cmd+W | Sohbeti kapat |
| Ctrl/Cmd+1–9 | Listedeki sohbete geç |
| Ctrl+Tab | Sonraki açık sohbet |
| Ctrl+Shift+Tab | Önceki açık sohbet |
| Ctrl/Cmd+D | Bekleyen veya biten sohbete geç |
| F2 | Yeniden adlandır |
| Ctrl/Cmd+F | Bu sohbette ara |
| Alt+↑↓ | Önceki veya sonraki mesajına git |
| PgUp/PgDn | Boş kutuda sohbeti sayfa sayfa kaydır |
| Orta fare tuşu | Basılı tutup çekince sohbeti hızla kaydır |
| Home/End | Boş kutuda sohbetin başına veya sonuna git |
| Ctrl/Cmd+Shift+F | Tüm sohbetlerde ara |
| Ctrl/Cmd+K | Komutlar |
| Ctrl/Cmd+B | Sohbet listesini aç veya kapat |
| Ctrl/Cmd+Shift+B | Ayrıntıları aç veya kapat |
| Ctrl/Cmd+Shift+D | Değişiklikleri sohbetin yanında aç veya kapat |
| Ctrl/Cmd+E | Projeden dosya aç |
| Ctrl/Cmd+J | Görevleri aç veya kapat |
| Ctrl/Cmd+Shift+T | Terminali aç |
| Ctrl/Cmd+Shift+G | Git değişiklikleri |
| Ctrl/Cmd+O | Projeyi düzenleyicide aç |
| Ctrl/Cmd+Shift+A | Alt ajanlar |
| Ctrl/Cmd+Shift+U | Kullanım |
| Ctrl/Cmd+, | Ayarlar |
| Ctrl/Cmd+/ | Klavye kısayolları |
| Ctrl/Cmd+Shift+M | Küçük pencere, hep üstte |
| Ctrl/Cmd++ | Mesaj yazısını büyüt |
| Ctrl/Cmd+- | Mesaj yazısını küçült |
| Ctrl/Cmd+0 | Mesaj yazısını sıfırla |

Ctrl veya Cmd’yi kısa süre basılı tutunca ilk dokuz sohbetin numarası listede görünür.

Tablodakiler varsayılan tuşlardır. **Ayarlar → Kısayollar**’da çerçeveli tuşların üstüne basıp yenisini seçebilirsin; Enter, Esc ve ok tuşları gibi çerçevesiz yazılanlar sabittir. **Tüm kısayollarda varsayılana dön** hepsini geri alır.

### Yerel CLI ve ACP

```sh
huddlemux new agy                 # antigravity aynı profildir
huddlemux doctor --provider agy   # çevrimdışı tanı
huddlemux check agy               # sürüm ve protokol, mesaj göndermez
huddlemux sync agy                # bu proje için asistandan listeyi al
huddlemux sync agy --all
huddlemux list --provider agy --all
huddlemux resume --provider agy KİMLİK --dry-run
huddlemux resume --provider agy KİMLİK
huddlemux new opencode
huddlemux new copilot
```

`agy` yerine `opencode` veya `copilot` kullanılabilir. `--all` olmadan proje dizininin tam eşleşmesi aranır. Aynı kısa kimliğin birden fazla asistanda görünmesi halinde `--provider` kullan. `--subscription` yalnızca abonelik bağlantılarını, `--api` doğrudan API sohbetlerini seçer. `/api agy` desteklenmez.

| Sohbet komutu | Kurulum ve giriş | Bağlantı |
| --- | --- | --- |
| `/acp agy` | [Google Antigravity CLI](https://antigravity.google/docs/cli/acp/) kur. Terminalde `agy` ile giriş yap. | `agy acp` |
| `/acp opencode` | [OpenCode](https://opencode.ai/docs/cli/acp/) kur. `opencode auth login` ile sağlayıcıyı ayarla. | `opencode acp` |
| `/acp copilot` | [GitHub Copilot CLI](https://docs.github.com/en/copilot/reference/copilot-cli-reference/acp-server) kur. `copilot` içinde `/login` kullan. ACP sürüme bağlıdır. | `copilot --acp --stdio` |

Her sohbet kendi sürecini kullanır. `check` yalnızca protokolü sınar. **Ayarlar → Bağlantılar**’da programın altındaki **Sohbet listesini yenile** veya `sync` destekleniyorsa sayfalı liste alır. `/load` ve **Geçmişi asistandan yükle** çevrimiçi açılıştır. Geçmişi getirmek için `session/load`, yalnızca devam için destekleniyorsa `session/resume` kullanılır. Model seçeneklerini açıkça yüklemek yeni konuşmada bir oturum açabilir. CLI’ın bildirmediği IDE konuşmaları görünmez. Listeleme, geçmiş veya ayar desteği olmayan profillerde ilgili işlev kullanılamaz.

**Güven ve ücretler.** Yalnızca güvendiğin klasörlerde yerel asistan başlat. Test ve eşitleme dahil süreç açılması asistanın proje ayarlarını ve hook’larını etkinleştirebilir. Asistan kendi oturumunu, izinlerini ve faturalandırmasını kullanır. Protokolün hazır olması hesabın türünü kanıtlamaz. Yerel sürece doğrudan API anahtarları geçirilmez. Asistan kendi yapılandırması üzerinden ücret doğurabilir. Huddlemux hesabı veya ödeme yolunu otomatik değiştirmez. Bir kez izin verme gerçek `allow_once` seçeneğine bağlanır. Kalıcı izin yalnızca sen seçersen verilir. ACP ajanında bu, ajanın kendi “her zaman” seçeneğidir ve sohbet kapandıktan sonra da geçerli kalabilir; düğme o zaman **Her zaman izin ver** der. Asistanın önceden izin verdiği işlemler kullanıcıya sorulmadan gerçekleşebilir. Durdurma önceki dosya işlemlerini geri almaz. ACP’de bağımsız arka plan ajanları ve uzak inceleme için salt okunur kısıt doğrulanamadığından bu işlemler kapalıdır.

**Yerel veriler ve yükseltme**

Bu dalda Huddlemux ayarları, taslakları, ekleri ve doğrudan API oturumlarını varsayılan olarak `~/.huddlemux` altında tutar. Windows’ta `HOME` yoksa `USERPROFILE` kullanılır. Codex ve Claude kendi konuşma arşivlerini kendi klasörlerinde tutar.

- Yalnızca eski `~/.ortak` klasörü varsa Huddlemux ilk erişimde onu yeni konuma taşır. Eski ek yolları ve istemciler için önceki konumda aynı klasöre yönlendiren bir bağlantı bırakır. Taşımayı engelleyen bir izin veya kilit varsa eski klasör kullanılmaya devam eder.
- İki bağımsız klasör de varsa Huddlemux yeni klasörü kullanır. Dosyaları kendiliğinden birleştirmez veya eskilerin üzerine yazmaz.
- Özel konum için `HUDDLEMUX_HOME` ayarla. Bu değer boşsa eski `ORTAK_HOME` ayarı da tanınır. Açıkça belirtilmiş klasörler otomatik taşınmaz.
- Arşiv dizini ana veri klasöründen ayrı tutulur. Kota ölçümleri ise `$HUDDLEMUX_HOME/quota` altında saklanır. Önceki önbellek klasörü, hedef henüz yoksa `$XDG_CACHE_HOME/huddlemux` veya `~/.cache/huddlemux` konumuna taşınır.

**Yerel kayıtlar.** `acp-v1/registry.jsonl` sürümlü kayıtlarında profil, asistanın opak kimliği, proje, zaman, bildirilen model ve kullanım tutulur. Mesaj gövdeleri ve ham araç girdileri kopyalanmaz. Dosya özel veri sayılmalıdır. `desktop.json` tema, boyut, paneller, sabitlenenler ve son projeyi, `desktop-chats.json` sohbetlere verdiğin adları ve arşivlediklerini içerir. `desktop-keep.json` açık sohbetlerin listesini, **göndermediğin yazıların metnini**, bekleyen mesajları, onlara eklediğin görsellerin yolunu ve pencerenin boyutunu tutar. Ajanın sorularına yazdığın yanıtlar ve gizli alanlar bu dosyaya yazılmaz. Aynı anda açık her pencerenin kendi dosyası olur (`desktop-keep-2.json` gibi). SSH ile bağlandığın bilgisayarın penceresi hep aynı dosyayı kullanır (`desktop-keep-ssh-` ile başlar); orada göndermediğin yazı o bilgisayara yeniden bağlanınca geri gelir. Okunamayan dosya silinmez, `desktop-keep-aside-` ile başlayan bir adla kenara ayrılır. İki pencere açıkken ayarlar, sohbet adları ve bilgisayar listesi birbirini silmez: her pencere yalnızca kendi değiştirdiğini yazar, ötekinin değiştirdiğini öne gelince alır. Aynı ayarı ikisinde de değiştirirsen son değişiklik geçerli olur. Program seçimleri `programs/`, işletim sistemi oturum kilitleri `locks/` altındadır. Bu kilitler diğer Huddlemux istemcileri için geçerlidir. Asistanın kendi istemcisini kilitlemez. Commit mesajını yazan asistan boş `commit-message/` klasöründe çalışır. SSH ile gelen dosyalar uzak bilgisayarda `ssh-files/` altında yalnızca o kullanıcının okuyabileceği biçimde durur; mesajla gidenler 14 gün sonra, gönderilmeyenler bağlantı kapanınca silinir. SSH sohbetinde açtığın dosyaların kopyaları bu bilgisayarda `ssh-opened/` altında, salt okunur olarak 14 gün durur; toplamı 1 GB’ı geçerse en eskiler silinir. Yapıştırdığın görseller ve asistanın kaydından yeniden çıkarılan eski görseller `pictures/` altında 7 gün, göndermediğin bir mesajdaysa mesaj durdukça kalır, diğerleri kopyalanmaz. Masaüstü çalışırken [turların değiştirdiği dosyaların içeriği](#turun-değiştirdiği-dosyalar) `turns/` altında durur.

### İkinci hesap

Claude Code ve Codex’i birden çok hesapla kullanabilirsin. **Ayarlar → Bağlantılar → Hesap ekle** ile hesaba **İş** ya da **Kişisel** gibi bir ad ver, sonra o satırdaki girişi yap. Girişi asistanın kendi programı yapar. Huddlemux parolanı ve anahtarını okumaz, yalnızca bu hesap için `~/.huddlemux/accounts` altında ayrı bir klasör açar. Şimdiki hesabının adı **Varsayılan** olur, klasörüne dokunulmaz.

- **Hesap seçmek** · Yeni sohbette model menüsünün altındaki **Hesap** satırlarından seç. Seçim sonraki yeni sohbetlerde de geçerlidir.
- **Kota dolunca** · Kart **İş hesabıyla devam et** der. Claude Code aynı oturumu öbür hesapta açar, ilk yanıtta sohbetin tamamı yeni hesabın kotasından okunur. Codex oturumları hesaba bağlı olduğu için orada yeni oturum açılır ve önceki mesajlar alıntı olarak gider.
- **Ayarların** · Talimatların, kuralların, becerilerin ve ayarların Varsayılan hesaptan gelir. Anahtar içeren ayarlar ve MCP sunucuları alınmaz, hesabı eklerken adları yazılır. Claude’un proje hafızası her hesapta ayrıdır.
- **Çıkmak ve kaldırmak** · İkisi de önce sorar ve neyin silineceğini yazar. Sohbetler sen seçmezsen silinmez, listede okunur kalır.
- **SSH** · Uzak bilgisayarın hesapları kendisinindir. Orada terminalden eklersin, buradan seçersin.

```sh
huddlemux account                       # Hesaplar
huddlemux account add claude İş         # Ekle ve giriş yap
huddlemux account logout claude İş      # Çıkış yap
huddlemux account remove claude İş      # Kaldır, önce sorar
huddlemux new claude --account İş       # Bu hesapla yeni sohbet
huddlemux resume KİMLİK --account İş    # Sohbeti bu hesapla sürdür
```

### Sorun giderme

- **Program bulunamadı** durumunda **Ayarlar → Bağlantılar**’da programı aç, **Program seç** ile güvenilir mutlak yolu göster. Finder ve Başlat menüsü terminaldeki `PATH` ayarlarını devralmayabilir. Windows’ta `.cmd` ve `.bat` yerine gerçek `.exe` seç. API anahtarlarını kısayola veya dosyaya yazma. Doğrudan API için gereken adımlar, işletim sistemine göre **Ayarlar → Bağlantılar → API anahtarları** altında yazar.
- **ACP desteklenmiyor** durumunda aracın sürümünü ve `agy acp --help` çıktısını kontrol et. **Giriş gerekiyor** için ilgili CLI’da oturum aç. **Oturum bulunamadı** için proje, hesap ve profil eşleşmesini doğrula. Kayıp konuşma yerine yeni oturum oluşturulmaz.
- Sohbet başka bir Huddlemux penceresinde, terminalde ya da telefonda açıksa yazman yeter: boştaki taraf onu bırakır, yanıt süren taraf bitirince mesajın gider. Yine de **Oturum kilitli** yazıyorsa öbür taraftaki Huddlemux eskidir; güncelle ya da oradaki konuşmayı kapat. **Bağlantı kesildi** veya zaman aşımı sonrası isteğin ulaştığını kontrol et. Huddlemux isteği otomatik tekrarlamaz.
- Kayıtlar eksikse `CODEX_HOME`, `CLAUDE_CONFIG_DIR` ve `HUDDLEMUX_HOME` değerlerini iki arayüzde karşılaştır. ACP kaydını açıkça eşitle. `doctor`, `list` ve `--dry-run` asistan başlatmaz.

## Terminalde ilk sohbet

Bir proje dizininde `huddlemux` yaz. Son kullandığın asistan açılır. İlk seferde kurulu olan seçilir, ikisi de kuruluysa Codex. `huddlemux claude` ve `huddlemux codex` doğrudan o asistanla başlar, sohbetin içinde `/claude` ve `/codex` aynı klasörde yeni bir sohbet açar. Bir betik `huddlemux chat` komutunu etkileşimsiz çalıştırırsa varsayılan her zaman Codex’tir. Son üç konuşmayı `/1`, `/2` veya `/3` ile açabilirsin. Geçmiş arka planda taranırken yazmaya başlayabilirsin. İlk mesajına kadar herhangi bir asistan süreci açılmaz. Bağlantıyı değiştirmek yeni bir konuşma başlatır. Önceki konuşmaya `/resume` ile dönebilirsin.

| Huddlemux içinde | Bağlantı | Gereken |
| --- | --- | --- |
| `/codex` veya `/sub codex` | ChatGPT aboneliği | Oturum açılmış `codex` |
| `/claude` veya `/sub claude` | Claude aboneliği | Oturum açılmış `claude` |
| `/api openai` | OpenAI Responses API | `OPENAI_API_KEY` |
| `/api claude` | Anthropic Messages API | `ANTHROPIC_API_KEY` |

Model adını komutun sonuna ekleyebilirsin. Örneğin `/sub claude sonnet`. Abonelikte model seçimini varsayılan olarak asistan yapar. API varsayılanları `gpt-5.4-mini` ve `claude-haiku-5-5`.

**Abonelik** için Huddlemux, [Codex App Server](https://developers.openai.com/codex/app-server/) veya [Claude Code’un etkileşimsiz moduyla](https://code.claude.com/docs/en/headless) arka planda haberleşir. Gerekli program `PATH` üzerinde olmalı. İlk mesajda açılan süreç aynı sohbet boyunca yeniden kullanılır. Huddlemux, asistanın hesap bilgisini doğrulayamazsa gönderimi durdurur. `huddlemux check` bu açılış ve hesap kontrolünü yapar. API anahtarlarının yalnızca tanımlı olup olmadığını gösterir.

**Doğrudan API** metin sohbeti sunar. Huddlemux, [OpenAI](https://developers.openai.com/api/docs/guides/streaming-responses) veya [Anthropic](https://platform.claude.com/docs/en/build-with-claude/streaming) sunucusuna HTTPS ile bağlanır. Sistem `libcurl` kitaplığı yalnızca bu kipte yüklenir. macOS’ta sistem kitaplığı kullanılır. Linux’ta `libcurl.so.4` gerekir. Ayrı bir CLI çalışmaz. Anahtarı ortam değişkeni olarak sağla. API kullanımı [OpenAI](https://help.openai.com/en/articles/9039756-managing-billing-for-chatgpt-and-the-api-platform) ve [Anthropic](https://support.claude.com/en/articles/9876003-why-is-claude-api-usage-billed-separately-from-my-paid-claude-plan) tarafından abonelikten ayrı ücretlendirilebilir.

### Giriş alanı ve seçiciler

`/` yazınca komut listesi imlecin altında açılır. Yazdıkça seçenekler süzülür. `↑` `↓` ile gezin, `Enter` ile seç, `Tab` ile tamamla veya `Esc` ile vazgeç. Mesaj yazarken `Ctrl+P` ile model, `Ctrl+G` ile effort seçebilirsin. Seçimden döndüğünde yazdığın taslak korunur.

- `/model` etkin asistanın modellerini açar. Codex için yerel `models_cache.json` kataloğundaki görünür seçenekleri, desteklenen effort seviyelerini ve varsa etkin pencere boyutlarını kullanır. Diğer bağlantılarda ve katalog yoksa hazır bir liste gösterir. Liste, hesabın her modele erişebildiği anlamına gelmez. `/model AD` ile doğrudan model adı da girebilirsin. Claude Code’da Opus, Sonnet, Haiku ve Fable her zaman en yeni modeldir; Opus 5.6 gibi tek bir modeli de seçebilirsin.
- `/effort` mevcut modelin akıl yürütme düzeyini değiştirir. `/effort high` gibi bir değer yazabilir veya `/effort auto` ile asistan varsayılanına dönebilirsin. Model değiştiğinde desteklenmeyen effort seçimi sıfırlanır. Claude Code’da ultracode düzeyin yanında ayrıca açılır: `/effort ultracode` ve `/effort ultracode off` düzeye dokunmaz, `/effort high+ultracode` ikisini birlikte seçer. Desktop’ta aynı menünün altındaki anahtardır.
- Model ve effort değişiklikleri sonraki iletide uygulanır. Codex desteklediği değişiklikleri açık bağlantıdan alır. Claude Code gerekli olduğunda aynı oturuma yeniden bağlanır. Doğrudan API kipinde seçimi [OpenAI reasoning](https://developers.openai.com/api/docs/guides/reasoning) veya [Anthropic effort](https://platform.claude.com/docs/en/build-with-claude/effort) alanıyla gönderir. Huddlemux abonelik ayar dosyalarını değiştirmez.
- `/connect` abonelikler ve API bağlantıları arasında yeni bir sohbet açar. `/resume` ile eski sohbetine dönebilirsin.

Sohbet terminal genişliğini kullanır. Pencerenin genişliği değişince konuşma, yanıt yazılırken de, yeni genişliğe göre baştan yazılır. Konuşma ekrana sığmıyorsa bunun için terminalin kaydırma geçmişi temizlenir, Huddlemux’tan önceki çıktılar da silinir. Gönderdiğin mesajlar `SEN` etiketi, kalın kenar ve zemin rengiyle gösterilir. Yanıtlar `HUDDLEMUX` etiketi ve ince kenarla ayrılır. Aynı ayrım geçmişte ve renkler kapalıyken de görünür.

Asistan soru sorduğunda seçenekler terminalde de listelenir: ↑↓ veya numarayla seç, birden fazla seçilebiliyorsa boşlukla işaretle, Enter ile yanıtla. Son satıra kendi yanıtını yazarsın; yazmaya başlamak da oraya götürür. Yeni satır için `Alt+Enter` veya `Ctrl+J` kullan. Esc yanıtlamadan geçer, bir şey yazdıysan bunun için Ctrl+C’ye bas. Claude’un planını da burada okuyup onaylayabilirsin.

Giriş alanı normal boyuttaki bir terminalde üç veya dört satırla başlar ve yazdıkça büyür. Çok satırlı metin yapıştırabilir veya destekleyen terminallerde `Alt+Enter` ile satır ekleyebilirsin. Yanıtlarda başlıklar, kalın, eğik ve üstü çizili yazı, iç içe ve numaralı listeler, alıntılar, satır içi kod, bağlantılar ve kod blokları biçimlenir. `diff` bloklarında eklenen satırlar yeşil, silinenler kırmızıdır. Açık renk terminal için `HUDDLEMUX_THEME=light huddlemux`, koyu terminal için `HUDDLEMUX_THEME=dark huddlemux` kullan. `NO_COLOR=1` renkleri kapatır. `TERM=dumb` ve etkileşimsiz kullanım düz metin modunu kullanır.

Yanıt gelirken `TASLAK` alanına sonraki mesajını yazabilirsin. Bu sırada `Enter` satır ekler. Yanıt bittikten sonra göndermek için tekrar `Enter` tuşuna bas. `Ctrl+C` etkin yanıtı durdurur ve taslağını korur. Boş kutuda iki kez, `/usage` gibi bir komut sürerken üç kez basarsan Huddlemux’tan çıkarsın. Başlamış bir araç işleminin etkilerini geri almaz. İzin soruları ayrı açılır.

### Tablolar ve şemalar

Canlı yanıtlarda, `/resume` ile açılan konuşmalarda ve `/history` çıktısında aynı yerleşim kullanılır. Huddlemux, Markdown tablosunun başlıklarını ve satırlarını birlikte ölçer. Uzun açıklamalar kendi hücresinde alt satıra geçer. Sütunlar sığmazsa her kayıt, alan adlarıyla birlikte dikey gösterilir.

```text
╭────────┬───────────┬─────────────────────╮
│ Araç   │     Token │ Durum               │
├────────┼───────────┼─────────────────────┤
│ Codex  │     1.240 │ Yanıt tamamlandı    │
│ Claude │       810 │ Araç çalışıyor      │
╰────────┴───────────┴─────────────────────╯
```

Metin şemalarında girintiler ve bağlantılar korunur. Gerekirse tekrarlanan boşluklar ve yatay çizgiler kısaltılır. Çok geniş şemalar aynı sütunlardan bölünmüş numaralı parçalarla gösterilir. Terminal penceresini yeniden boyutlandırdıktan sonra eski mesajları yeni genişlikle çizdirmek için `/history` yaz. Terminalin kendi kaydırma geçmişindeki satırlar kalıcıdır.

Geçmiş önizlemesi dosyanın son 2 MiB bölümündeki tam kayıtlardan oluşur. Açılışta son dört mesaj, `/history` ile en fazla 12 mesaj gösterilir. Tek bir mesaj için 4.096 karakter sınırı yoktur. Uzun tablolarda bellek kullanımını sınırlamak için en fazla 96 veri satırından sonra başlıklar tekrar edilir.

### Geçmişi tam ekranda oku

Mesaj yazarken `Ctrl+O` ile son kayıtlı mesajı aç. `←` daha eski, `→` daha yeni mesaja gider. `↑` ve `↓` bir satır, `PgUp` ve `PgDn` bir sayfa kaydırır. `Home` ve `End` açık mesajın başına ve sonuna götürür. Pencereyi yeniden boyutlandırdığında tablo ve şemalar kendiliğinden yerleşir. `q`, `Esc` veya `Ctrl+O` ile taslağına dönersin.

`/read ödeme` yazarsan açık konuşmada “ödeme” geçen mesajları görürsün. `←` ve `→` ile eşleşmeler arasında gez. Arama yereldir. Asistana mesaj göndermez. Abonelikte son yanıtın görünmesi için asistanın onu diske yazmış olması gerekir.

Okuyucu dosyayı sondan başlayarak yaklaşık 1 MiB’lık bölümlerle tarar. Üstteki sayaç o bölümdeki mesajları gösterir. Uzun araç kayıtlarının arasından geçmek için gerektiğinde yeniden `←` tuşuna bas. 96 KiB’ı aşan mesajlar parçalara bölünür. Parça sınırını aşan ifadeler aramada bulunamayabilir. 16 MiB’ı aşan JSONL kayıtları atlanır.

### Claude yönetsin, Codex yapsın

Claude Code sohbetinde alt ajan işlerini Codex’e yaptırabilirsin. Claude planı kurar, işi böler, Codex’in getirdiği sonucu okur ve sana tek yanıt verir. Codex’in bu bilgisayarda kurulu ve oturumunun açık olması gerekir. SSH sohbetinde uzak bilgisayardaki Codex çalışır.

| Seçim | Ne olur |
| --- | --- |
| **Claude** | Claude Code kendi alt ajanlarını kullanır. Baştan bu seçilidir. |
| **Codex** | Bütün alt ajanlar Codex olur, Claude Code’un kendi alt ajanları ve iş akışları kapanır. |
| **İkisi de** | Claude her iş için kendi alt ajanını ya da Codex’i seçer. |

- **Pencerede:** mesaj kutusunun altındaki **Alt ajanlar** menüsünden bu sohbet için seç. Bütün sohbetler için **Ayarlar → Sohbet → Alt ajanlar** bölümüne git, orada Codex’in modelini ve çabasını da seçersin. Seçim sonraki mesajda uygulanır.
- **Terminalde:** `/subagents codex` yaz. Model ve çaba eklenebilir: `/subagents codex gpt-6-luna high`. `/subagents ikisi` ikisini de açar, `/subagents claude` geri döner. Seçimin yeni sohbetlerde de geçerlidir.

Codex alt ajanları öbürleriyle aynı listede durur. Her satırda modeli ve çabası yazar, tıklayınca görevi, adımları ve yanıtı açılır, **Durdur** ile tek tek kapatılır. İzin isterse kart **Codex · görevin adı** diye başlar. Eş zamanlı alt ajan sınırı onlar için de geçerlidir.

Bir alt ajan hiçbir zaman sohbetin kendisinden fazla yetki almaz. **Kendi ayarların** seçiliyse Claude Code o an neye izinliyse Codex de ona izinlidir. Plan modunda ve **Önce sor** seçiliyken yalnızca okur, gerisini sana sorar. Sohbetin yetkisini daraltırsan çalışan alt ajanın turu hemen kesilir ve iş yeni sınırlarla sürer. Yalnızca sohbetin klasöründe, onun alt klasörlerinde ve aynı deponun sonradan açılan çalışma kopyalarında (worktree) çalışır. Projende onayladığın yasak kurallar onlar için de geçerlidir.

Codex alt ajanları kendi Codex kotandan harcar. Claude cevabını erken bitirirse biten işlerin haberini Huddlemux ona iletir, Claude kendiliğinden devam eder. Sohbet kapanınca çalışanlar da durur. Kapatıp açtığın sohbette eski Codex alt ajanları listede görünmez, yaptıkları işlem adımlarında kalır. Şimdilik yöneten yalnızca Claude Code olabilir, telefondan başlatılan sohbetler Claude’un kendi alt ajanlarını kullanır.

### Asistanın alt ajanlarını izleme

Mesaj kutusundaki **Alt ajanlar** menüsünden bu sohbet için 1, 3, 5, 10 veya 20 ajan seçebilir, **Özel sayı** ile 1–255 arasında bir sınır girebilirsin. **Varsayılan** seçeneği genel ayara döner. Değişiklik sonraki mesajda uygulanır. Sohbet geri yüklendiğinde ona özel sınır da geri gelir.

**Ayarlar → Sohbet → Eş zamanlı alt ajan sınırı** bölümünde Claude Code, Codex ve Antigravity (agy) için **Bu bilgisayar** ve **SSH** sütunlarına ayrı varsayılanlar girebilirsin. Alanı boş bırakırsan sağlayıcının varsayılanı geçerli olur. SSH sütunu tüm uzak bilgisayarlar içindir. Uzak bilgisayar sınırları desteklemiyorsa oradaki Huddlemux’u güncelle veya sohbeti **Varsayılan** seçeneğine döndürüp ilgili SSH alanını boşalt.

Aynı bölümdeki **Alt ajanlara izin ver** anahtarı kapalıyken asistan işi tek başına yapar. Claude Code ve Codex’te alt ajan başlatan araçlar kapatılır, Antigravity’ye yalnızca söylenir. Bu bilgisayar ve SSH için ayrı ayrı seçilir. Bir sohbette kendin sayı seçersen o sohbette alt ajanlar yine çalışır. Eski bir Huddlemux çalıştıran uzak bilgisayarda kapatılamaz, yeni sohbet ekranı bunu yazar.

Sınır değiştiğinde Huddlemux, Claude Code ve Codex oturumunu sonraki mesaj için yeni bir süreçte sürdürür. [Claude Code](https://code.claude.com/docs/en/sub-agents#concurrent-subagent-limit) standart alt ajanları, [Codex](https://developers.openai.com/codex/subagents/) ana ajan dışındaki açık alt ajanları sayar. [Antigravity](https://antigravity.google/docs/subagents/?tab=cli) için Huddlemux sayıyı normal mesajlara ayrı bir talimat olarak ekler. agy bu sınırı aşabilir. Eğik çizgiyle başlayan komutlara talimat eklenmez. Doğrudan API bağlantıları ve sağlayıcıların kendi ayar dosyaları değişmez.

Alt ajanın satırına tıklayınca görevi, adımları ve yanıtı açılır. Codex, alt ajana verdiği ilk talimatı şifreli saklar ve kimseye göstermez. Bu yüzden Huddlemux yeni alt ajanlardan görevlerini ilk mesajda kendi sözleriyle yazmasını ister (Codex 0.179 ve sonrası). Sayfada **Görev · alt ajanın kendi sözleriyle** başlığıyla görünür, talimatın birebir metni değildir. Codex ayarlarında `features.multi_agent_v2.subagent_developer_instructions` değerini kendin yazdıysan Huddlemux ona dokunmaz.

**Ctrl+B** ile canlı ajan listesini aç. Oklarla bir göreve git, Enter ile ayrıntıyı aç, Esc ile ana ajana ve taslağa dön. **Ctrl+T** işlemleri açıp kapatır. Terminal bu tuşları tüketiyorsa `HUDDLEMUX_AGENTS_KEY=ctrl+g` ve `HUDDLEMUX_ACTIVITY_KEY=ctrl+o` seçilebilir. `/subagents` son turun ajanlarını, `/activity` işlem geçmişini açar. Etkileşimsiz çıktıda bu paneller yazılmaz.

Asistanın arkada bıraktığı komutlar (`npm run dev` gibi) terminalde mesaj kutusunun üstünde süresiyle yazar ve Ctrl+B listesinde alt ajanların altında durur. Orada bir komutu seçip **Ctrl+X** ile durdurabilirsin. `/shells` aynı komutları numarasıyla listeler, `/shells 1` birinin tamamını ve son çıktısını gösterir, `/shells stop 1` durdurur. Ctrl+B listesinde Enter ile ayrıntıyı açınca da komutun tamamı ve son satırları görünür. İkisi de yanıt yazılırken Ctrl+B üzerinden çalışır. Antigravity tek bir komutu durdurmaya izin vermez, onun komutları sohbetle birlikte kapanır.

Masaüstünde yanıttaki alt ajan satırını veya **Ayrıntılar** panelini aç. Satıra basınca kayıtta bulunan görev bilgilerini, adımları ve yanıtı ayrı bir pencerede görebilirsin. Huddlemux’un bu bilgisayarda yönettiği ve tek başına durdurmayı destekleyen ajanlar için **Durdur** kullanılabilir. Arkada çalışan bir alt ajan sen yeni mesaj yazınca da sürer, satırı yeni yanıtın altına geçer. Her satırda ajanın modeli ve çabası yazar; ayrıca seçilmediyse ana ajanınkilerdir. Bitenler tek satırda toplanır.

Satırdaki token sayısının üstüne gelince girdi, önbellekten okunan ve çıktı ayrı ayrı yazar. Claude Code ajan için tek bir sayı bildirir. Huddlemux dağılımı ajanın günlüğündeki adımlardan topladığı için iki sayı farklı olabilir, o zaman ikisi de gösterilir. SSH’ta bu dağılım ve önceki mesajların ajanları için iki bilgisayarda da 0.23.8 ya da yenisi gerekir.

**Ayrıntılar → Arkada çalışanlar** listesinde veya mesaj kutusunun üstündeki **Göster** ile bir komuta bakınca tamamı ve çıktısı açılır. Çıktı saniyede bir yenilenir, uzunsa sonu gösterilir. Claude Code’un arkada başlattığı iş akışlarında (workflow) ajanlar alt ajan listesine tek tek girer; iş akışına basınca çalışan ajanın adımları açılır. Bu ajanlar tek tek durdurulamaz, **Durdur** iş akışının tamamını kapatır. Bir dakikadan uzun süren komutta ve iş akışında önce sorulur. SSH’ta bunun için uzaktaki Huddlemux da güncel olmalı.

Komut yerel bir sunucunun adresini yazarsa (`http://localhost:5173` gibi) satırında, penceresinde ve mesaj kutusunun üstünde **Aç** düğmesi çıkar. SSH’ta Huddlemux bu adrese bir tünel kurar; port bu bilgisayarda doluysa boş bir port seçer. Tünel komut bitince, sohbet veya pencere kapanınca kapanır. Yalnızca o bilgisayarın kendi adresleri (`localhost`, `127.0.0.1`) açılır.

**Ayrıntılar → MCP sunucuları** asistanın bu sohbette hangi sunuculara bağlı olduğunu, kaç araç getirdiklerini ve bağlanamayanın nedenini gösterir. İlk mesajdan sonra dolar. **Yeniden bağla** Claude Code’da hemen, Codex’te sıradaki mesajla çalışır; Codex bütün sunucularını birlikte yeniden okur. Anahtar yalnızca Claude Code’da vardır, Claude Code seçimini o klasördeki sohbetler için hatırlar.

Terminalde doğrudan `claude` veya `codex` ile başlattığın sohbeti masaüstünde açarak alt ajanların ilerleyişini izleyebilirsin. Bu işlem yerelde ve güncel SSH bağlantılarında çalışır. Dışarıda başlayan ajanları kendi terminalinden yönet. Yarım saat boyunca yeni kayıt yoksa **Son durum bilinemiyor** yazabilir.

Codex’te yalnızca oturum kaydındaki üst sohbet kimliğiyle eşleşen alt ajanlar ve aynı zincirden doğrulanabilen alt ajanlar görünür. Aynı proje klasöründe çalışmak tek başına yeterli olmaz. Arama, açık kaydın klasörü ile bugünün ve dünkü oturumların klasörleriyle sınırlıdır. Alt ajan listesine özel görev metni kopyalanmaz.

**Ayarlar → Sohbet** altında ajanlar ve işlem özeti ayrı ayrı kapatılabilir. `/agents` ve **Görevler** üzerinden bağımsız Huddlemux işlerine de ulaşılır. `/stop N` sadece Huddlemux’un verdiği görev numaraları içindir.

[Claude Code görev bildirimleri](https://code.claude.com/docs/en/agent-sdk/subagents), Codex’in doğrulanmış alt oturumları veya destekleyen [ACP](https://agentclientprotocol.com/protocol/v1/prompt-turn) asistanının bildirimleri gerekir. Uygulama, Claude’un verdiği [Codex işleri](#claude-yönetsin-codex-yapsın) dışında ajan başlatmaz ve çocuk metnini ana yanıta katmaz. Asistan ana yanıtı bitirdiğinde açık ajanların durumu bir süre daha değişebilir. Gözlem kesilince son durum bilinmiyor olarak işaretlenir.

#### Betikle başlatılan Codex ajanları

Claude Code bir komutla ya da betikle `codex exec` başlatırsa bu ajanlar onları başlatan sohbetin alt ajan listesinde, klasörlerinin adıyla durur. Satıra basınca görevi, adımları ve yanıtı açılır. Codex bu ajanları kimin başlattığını yazmaz. Huddlemux bu yüzden iki şeye birlikte bakar: ajan, komut sürerken başlamış olmalı ve komutta ajanın klasörü geçmeli. Klasörün tam yolu yeter. Yalnızca adı geçiyorsa klasör sohbetin klasörüne yakın olmalı ya da ad bir betiğe verilmiş olmalı. Biri eksikse ajan yalnızca **Otomatik çalıştırmalar** klasöründe kalır.

- Claude bu ajanları beklemez. Yanıt bitince **Yanıt hazır** haberi gelir, yanında kaç ajanın sürdüğü yazar.
- Betiğin ayrı bir süreç olarak başlattığı ajan, sohbeti ya da Huddlemux’u kapatınca durmaz. Windows’ta Huddlemux çökerse ya da Görev Yöneticisi’nden kapatılırsa onun grubundaki ajanlar da kapanır. Huddlemux onu durduramadığı için satırında **Durdur** yoktur; durdurmasını Claude’dan isteyebilirsin.
- Yarıda kapanan bir ajan bunu kaydına yazmaz. Yarım saat yeni kayıt gelmezse satırında **Son durum bilinemiyor** yazar.
- Claude’un SSH ile başka bir bilgisayarda başlattığı ajanlar listede görünmez, kayıtları o bilgisayarda kalır.
- Çalıştıkları klasörde geri alma ve Git işlemleri, onlar bitene kadar bekler.
- Sohbeti yeniden açınca son iki günde başlayanlar bulunur. Claude’un kendi alt ajanlarının başlattıkları o zaman bulunmaz.
- Aynı adlı klasörde iki sohbet aynı anda ajan başlatırsa ajanlar ikisinin listesinde de görünebilir.

Ajanları tek tek durdurmak, izinlerini Huddlemux’tan vermek ve Claude’un sonuçlarını beklemesi için [Alt ajanlar → Codex](#claude-yönetsin-codex-yapsın) seç.

### İşlem ayrıntıları

`/thinking` yazıp `↑`, `↓` ve `Enter` ile seç. Bu ayar ekranda göreceğin bilgiyi belirler. Modelin akıl yürütme düzeyini ayrıca `/effort` ile seçebilirsin.

| Seçim | İşlem görünümü |
| --- | --- |
| `/thinking low` | O anki işlem ve geçen süre |
| `/thinking medium` | Ek olarak kısa özet ve araç sayısı. Varsayılan görünüm |
| `/thinking high` | Daha geniş özet, son araç sonuçları, süreler ve bildirildiğinde çıkış kodu ve çıktı boyutu |
| `/thinking full` | Düşünceler, ara açıklamalar ve her adımda komutun tamamı, değişen satırlar ve çıktının sonu |

`full` düzeyinde bunlar yanıtın arasına, bittikleri sırayla yazılır ve terminalin geçmişinde kalır:

```text
│  ∴ Önce testleri çalıştıracağım, sonra dosyayı düzelteceğim.
│
│  × Komut  ·  1sn  ·  çıkış 101
│    cargo test --locked --offline
│      … önceki 141 satır gösterilmedi
│      test result: FAILED. 1 passed; 1 failed
```

Süren adım yazdığın kutunun üstünde görünür, bitince yukarı yazılır. Uzun çıktının son 60 satırı, uzun değişikliğin ilk 60 satırı görünür; kaç satırın eksik olduğu da yazar. Kayıtlı bir sohbeti bu düzeyde açınca son iki mesajın adımları da gelir. Komutlar ve çıktılar olduğu gibi göründüğü için içlerindeki parola ve anahtarlar da ekranda görünür.

Sohbette `/thinking` ile seçtiğin düzey hatırlanır, sonraki açılışta da geçerlidir. Tek açılış için `huddlemux --thinking full` veya `HUDDLEMUX_THINKING=full huddlemux` kullanabilirsin; bunlar hatırlanan düzeyden önce gelir ve onu değiştirmez. Komut satırındaki seçim ortam değişkeninden önce gelir.

Özetlerin bulunması modele ve bağlantıya bağlıdır. Huddlemux, [Codex App Server](https://developers.openai.com/codex/app-server/) ve desteklenen [OpenAI API modellerinden](https://developers.openai.com/api/docs/guides/reasoning) gösterilebilir özet ister. [Claude Code](https://code.claude.com/docs/en/agent-sdk/typescript) bağlantısında araç ve görev özetlerini geldikçe gösterir. Özet yoksa yalnızca alınan olaylar ve geçen süre görünür. Ham akıl yürütme hiçbir düzeyde gösterilmez, `full` düzeyindeki düşünceler de asistanın paylaştığı özetlerdir. Terminalde araç girdileri ve komut çıktıları yalnızca `full` düzeyinde ve yalnızca bu terminalde görünür. Paylaşıma ve SSH ile bağlanana gönderilmez. İzin isterken işlemi değerlendirebilmen için komut veya değişiklik ayrıntıları ayrıca gösterilebilir.

Masaüstünde adımlar yanıtın içinde, gerçekleştikleri sırada durur. Tur bitince tek satıra toplanır, o satıra basınca hepsi açılır. Eski bir konuşmada aynı turun ara mesajları da böyle toplanır. **Ayarlar → Sohbet → Yanıt bitince daralt** ikisini de kapatır. Bir adımın satırında dosyanın adı veya komutun ilk satırı yazar. Satır komutu olduğu gibi gösterir, içinde parola varsa o da görünür. Adımı açınca komutun kendisini, çıktısının son 8 KiB bölümünü veya dosya farkını görürsün. Claude Code bir komutun değiştirdiği dosyaları kaydettiyse fark komutla birlikte görünür. Yanıt sürerken terminalde yazdığın mesajlar da sırasında durur. Alt ajanların adımları da aynı şekilde açılır. SSH ile açtığın sohbette de aynısını görürsün: penceren adımların içeriğini ister, karşı bilgisayar da onu senin SSH bağlantın üzerinden şifreli yollar. Ayrıntı düzeyi **Tam** değilse çıktının son 4 KiB bölümü gelir. Bunun için iki bilgisayarda da bu sürüm gerekir, eski sürümde yalnızca mesajlar görünür. Sohbet karşı bilgisayarda izlemeye açık bir Huddlemux terminalinde sürüyorsa o terminal de bu sürümle başlatılmış olmalı, daha eskisinde adımların yalnızca adı görünür. Adımların içeriği telefona, web paylaşımına ve bildirimlere gönderilmez.

**SSH geçmişi ve hızlı açılış.** Aynı uzak makineye bağlı pencereler uzak sohbetleri izler. İki bilgisayardaki bağımsız yerel geçmişler kendiliğinden birleşmez. Sohbet bilgisi bölümünde makineyi ve izleme durumunu görebilirsin. Hızlı açılış için SSH listeleri ve son mesajlar bu cihazda saklanır. Son sayfaların sınırı 50 sohbet ve toplam 25 MiB’tır. Yeni sayfa önbellekleri araç adımlarını, çıktıları, yamaları ve gönderim kuyruğunu içermez. Mesajların kendisi hassas bilgi içerebilir. Önceki sürümlerin bıraktığı dosyalar dahil önbelleği **Ayarlar → Hakkında** bölümünden temizleyebilirsin.

**Arka plandaki asistanlar.** Masaüstünde **Ayarlar → Genel → Bilgisayar** bölümünden kota sorgularını ve bellek kullanımını yönetebilirsin. Varsayılan olarak ek kota sorguları yalnızca **Kullanım** sayfasında yapılır. Yerel sorgular sırayla çalışır. **Elle** seçeneğiyle otomatik sorguları kapatabilirsin. Sohbetten gelen bilgiler her durumda gösterilir.

**Bellek tasarrufu** bir dakika boşta kalan ve güvenle sürdürülebilen asistanları kapatır. Bekleme süresini değiştirebilir, özelliği kapatabilir veya **Şimdi kapat** ile uygun asistanları hemen durdurabilirsin. Sohbetler ve taslaklar korunur. Sonraki mesajı göndermek birkaç saniye daha sürebilir. Bu ayar çalışan işleri ve onay bekleyen işlemleri durdurmaz. Bir SSH sohbetinde yeni süre sonraki mesajla geçerli olur. Uzak bilgisayarda bu özelliği tanımayan bir Huddlemux varsa süre orada beş dakikadır.

Her sohbet kendi Codex veya Claude programını çalıştırır ve konuşma uzadıkça bu program daha çok bellek kullanır. Aynı anda birkaç sohbet açıyorsan **Tasarruf** profilini seç. Kullanmadığın MCP sunucularını kapat, çünkü her sohbet onları ayrıca başlatır. En çok bellek kullanan programları **Kaynaklar ve süreçler** (`/resources`) gösterir.

**Göndermeden önce.** Bağlam kartındaki taslak tahmini yalnız yazdığın metni, yapıştırılan metinleri, eklenen eski sohbetleri ve satır notlarını sayar. Ayrıntılar için değerin üstüne gel. Hesaplama yereldir. Gerçek token sayısı modele göre değişir. **Ajan çağrısı** yazan araçlar ek kullanım oluşturabilir.

`/activity` son yanıtın işlem kaydını açar. Geniş özetin son yaklaşık 4 KiB bölümü ve son 32 araç sonucu bellekte tutulur. Küçük pencerelerde sohbet için yer açmak üzere özet kısalır. İşlem kaydı yeni istekle sıfırlanır ve Huddlemux API sohbet dosyasına yazılmaz.

### Canlı durum göstergesi

`/hud` ile açıp kapatabilirsin. Gösterge açık konuşmayı izler. `/usage` seçilen klasör ve dönemin raporunu gösterir.

| Alan | Anlamı |
| --- | --- |
| Context | En son bildirilen istek boyutu ve biliniyorsa modelin bağlam kapasitesi. Kayıtlı toplamdan bağımsızdır. |
| Haftalık | Asistandan alınan son yedi günlük kota yüzdesi ve sıfırlamaya kalan süre. Varsa beş saatlik kullanım da görünür. |
| Cache | Önbellekten okunan token sayısı ve toplam girdi içindeki payı. |
| IN · OUT · Σ | Konuşmanın girdi, çıktı ve toplam token sayıları. Girdi cache okumalarını da içerir. |
| API | Bilinen modellerde isteğe göre hesaplanan tahmini standart API karşılığı. Aboneliğe ilişkin mali bir işlem oluşturmaz. |

Fiyatlar 20 Aralık 2026 tarihinde [OpenAI](https://developers.openai.com/api/docs/pricing) ve [Anthropic](https://platform.claude.com/docs/en/about-claude/pricing) tablolarıyla karşılaştırıldı. Hesaplama standart metin tarifesi ve beş dakikalık cache yazımı varsayar. Hız katmanı, indirim, ek araç ücretleri, vergi ve bazı uzun bağlam farkları sonucu değiştirebilir. Gerçek fatura için asistan hesabına bak. Yeterli veri yoksa `—` gösterilir. Doğrudan API sohbetinde abonelik kotası gösterilmez. Claude haftalık kotası için aşağıdaki isteğe bağlı durum çubuğu bağlantısı gerekir.

### Sohbet komutları

| Komut | İşlem |
| --- | --- |
| `/model` veya `Ctrl+P` | Model seç |
| `/effort` veya `Ctrl+G` | Akıl yürütme düzeyi seç |
| `/thinking` | İşlem ayrıntısını seç: `low`, `medium`, `high` veya `full` |
| `/activity` | Son yanıtın işlem kaydını göster |
| `/connect` | Asistan veya API seç |
| `/claude`, `/codex` | Bu asistanla yeni sohbet |
| `/remember NOT` | Notu bütün asistanlar her yeni sohbette bilsin |
| `/chrome` | Claude Code’un Chrome’u kullanmasını aç veya kapat |
| `/context` | Bağlam boyutunu gör veya değiştir |
| `/hud` | Kullanım göstergesini aç veya kapat |
| `/resume` veya `/resume KİMLİK` | Etkin klasörden bir konuşma aç |
| `/all` veya `/all KİMLİK` | Tüm proje klasörlerine bak |
| `/new` | Aynı bağlantı ve modelle boş sohbet başlat |
| `/history` | Son 12 mesajı mevcut pencere genişliğine göre göster |
| `/read` veya `Ctrl+O` | Geçmişi tam ekran aç, `/read METİN` ile ara |
| `/status` | Bağlantı, seçilen model, dizin ve kimliği göster |
| `/usage` | Bu klasörün son yedi günlük kullanımını göster |
| `/usage --all --api` | Tüm klasörlerdeki Huddlemux API kullanımını göster |
| `/agent codex GÖREV`, `/agent claude GÖREV` | Bağımsız arka plan ajanı başlat |
| `/agents` | Canlı görev panelini aç |
| `/subagents codex`, `ikisi`, `claude` | Claude’un alt ajan işlerini kimin yapacağını seç |
| `/shells`, `/shells N`, `/shells stop N` | Asistanın arkada çalıştırdığı komutları göster, birinin çıktısına bak veya birini durdur |
| `/run cargo test` | Komutu incele, onaylarsan arka planda çalıştır |
| `/wait`, `/stop N`, `/output N` | Bekle, numaralı görevi durdur veya çıktısını aç |
| `/git`, `/git log`, `/git stat` | Çalışma ağacı, son 25 commit ve değişiklik özeti |
| `/diff`, `/diff --staged` | Çalışma ağacının veya hazırlık alanının farkını göster |
| `/undo -h 2 src/lib.rs`, `/redo` | İkinci değişiklik bloğunu geri al veya son geri almayı yeniden uygula |
| `/review`, `/review auto on` | Yerel kontrolü çalıştır veya otomatikleştir |
| `/review codex`, `/review claude` | Onaydan sonra seçili asistanla kod incelet |
| `/doctor` | Etkin bağlantının ayarlarını kontrol et |
| `/help` veya `/exit` | Yardım al veya çık |

Yukarı ve aşağı oklar geçerli sohbetteki önceki girdileri getirir. Başı `/` olan mesajlar için `//` kullan. `/back` seçim panelini açar. Panelde `q`, açık sohbete geri döner.

## Bağlam boyutu, alıntılar ve asistan soruları

Bağlam, asistanın konuşmadan aklında tuttuğu kısımdır. Masaüstünde ve terminalde `/context` yaz. Masaüstünde bağlam doluluk halkası ve **+ → Bağlam boyutu ve alıntılar** da aynı pencereyi açar.

| Komut | Sonuç |
| --- | --- |
| `/context` | Doluluğu ve bu model için seçenekleri göster |
| `/context 800k`, `/context 1.000.000` | Boyutu doğrudan ayarla |
| `/context en büyük` veya `max` | Bu modelin en büyüğünü kullan |
| `/context otomatik` | Seçimi asistana bırak |
| `/context kaydet` | Bu sohbetin boyutunu yeni sohbetlerde de kullan |

- Boyut bu sohbete aittir. Uygulamayı kapatıp açsan da kalır ve sıradaki mesajla geçerli olur. Asistan gerekirse aynı sohbetle kendiliğinden yeniden başlar. Yanıt sürerken seçersen yanıt bitince kullanılır. Çalışan alt ajanlar varsa önce onların bitmesi beklenir.
- Modelin en büyüğünden fazlasını yazarsan en büyüğü seçilir ve bu söylenir. Yeni boyut sohbette olandan küçükse sıradaki mesajdan önce konuşma özetlenir. Bunun için önce sana sorulur, terminalde komutun sonuna `evet` yaz.
- Bağlam büyüdükçe her mesaj kotandan daha çok harcar. Alt ajanlar da aynı boyutla çalışır.
- **Codex:** Sayılar konuşmaya kalan yeri gösterir. Modelin sınırı Codex’in kendi model listesinden okunur.
- **Claude Code:** Otomatikte 1M’lik modeller 400K’ya yaklaşınca özetlenir. Seçtiğin boyut yalnızca bu sohbete verilir, Claude ayarların değişmez. Doluluk modelin tamamına göre gösterilir.
- **Antigravity** ve diğer bağlantılar boyutu kendileri belirler, Huddlemux bunu değiştiremez.
- Yeni sohbetlerin boyutu masaüstünde **Ayarlar → Sohbet → Yeni sohbetlerde bağlam boyutu** altındadır. Terminal kendi varsayılanını `/context kaydet` ile tutar. Eski sohbetler bundan etkilenmez.
- SSH sohbetlerinde uzak bilgisayardaki modellerin sınırları geçerlidir ve seçim orada saklanır. Oradaki Huddlemux eskiyse Codex için en yakın bilinen boyut seçilir, Claude için güncellemen gerekir.

Aynı pencerede **Mesaja dosya veya alıntı ekle** bölümünü açıp yüklenmiş mesajları işaretle ve **Taslağa ekle** düğmesine bas. Alıntılar konuşma sırasıyla eklenir. Alıntı bütçesi yalnızca eklediğin metnin yaklaşık boyutunu sınırlar. Var olan geçmiş korunur. **Dosya seç**, **Sembol** ve **Web** ile de içerik ekleyebilirsin. Göndermeden önce **Bağlamda ne var** ile taslağı inceleyebilirsin.

Asistan soru sorduğunda kart mesaj kutusunun üzerinde açılır ve yanıtın doğrudan ona gider. Codex’ten soru sorunca durup beklemesi istenir (0.180 veya daha yeni). Yine de beklemeden çalışırsa ya da Antigravity yanıtını soruyla bitirirse sohbet **Sana soruyor** durumunda kalır; yanıtın süren yanıta iletilir, yanıt bittiyse sonraki mesaj olarak gider. Yanıtlamak komutlara izin vermez. Yanıttaki soru işaretli bir başlık veya liste kart açmaz.

## Mesaj sırası, geçiş ve ikinci görüş

Yeni uzak işlemler için iki uçta da güncel derlemeyi kullan.

**Kota dönemleri** için terminalde `/status` veya `/usage --quota`, masaüstünde `Ctrl/Cmd+Shift+U` kullan. Sohbet, geçerli genel haftalık kotayla etkin grubun kısa dönemine öncelik verir. Terminali izlerken güncel CLI bağlamı, kotaları ve açık işlem özetini aynı SSH kanalından iletir. Eski bir CLI bu alanları bildirmeyebilir.

**Sıraya al** sonraki mesajı bekletir. Terminalde akış sırasında `Ctrl+Y` ile ekle. `Ctrl+P` sırayı duraklatır. ↑/↓ ile seç, `e` ile düzenle, Enter ile kaydet veya `d` ile sil. `Ctrl+P` taslağa döner ve sırayı duraklatılmış tutar. Devam için sıra açıkken boşluğa bas. Masaüstünde mesaj kutusundan sırayı açıp düzenle, kaldır, yukarı taşı veya duraklat. Gönderilmiş veya sıradaki bir mesajı düzenlerken fotoğraf seçebilir, yapıştırabilir ya da sürükleyip bırakabilirsin. Terminalde `/queue` listeyi açar. `/queue pause`, `/queue resume`, `/queue up N`, `/queue remove N` ve `/queue edit N METİN` aynı işlemlere karşılık gelir. Huddlemux komutlarını sıraya alamazsın. `/tmp/a.txt oku` gibi bir yolla başlayan metinleri hem masaüstünde hem terminalde sıraya alabilirsin. İptal, hata ve belirsiz teslimde mesajları kontrol et. Terminaldeki `Ctrl+R` ve masaüstündeki Ctrl/Cmd+Enter, mesajı çalışan yanıta iletir. Bu, süren yanıta mesaj alabildiğini bildiren Codex ile çalışır. Huddlemux, sunucunun yöntem bildirimini ya da seçili programın yerel JSON şemasını denetler. Claude Code sohbetleri de mesajı iki adım arasında alabilir. ACP bağlantılarında uygulama çalışan aracın bitmesini bekler ve aynı oturumda yeni bir istem açar. Destek doğrulanamazsa **Yanıta ilet** kapanır, mesaj sıraya girer. Teslimi doğrulanmayan mesaj taslağa döner veya duraklatılan sırada kalır.

Yerel sıra o sohbetin belleğinde yaşar. Masaüstü onu kapanırken saklar ve sonraki açılışta duraklatılmış olarak geri getirir. SSH sırası için izinli proje ve kalıcı oturum kimliği gerekir. Uzak bilgisayardaki `ssh-queues` dizininde mesaj metni, beklenen ek sayısı ve değişiklikleri ayırt eden kimlikler saklanır. Dosya adı, yolu ve içeriği sıraya eklenmez. Ekler gönderilene kadar bu bilgisayarda kalır. Yeniden açılışta kurtarma için **Kaldığım yerden devam et** ayarını aç. Masaüstü eklerin dosya yollarını yerelde kaydeder. Teslim doğrulanana kadar asıl dosyaları taşıma, silme veya değiştirme.

Başka cihazda **Eksik ekler var** uyarısı görürsen o mesaj otomatik gönderilmez. Sıradaki mesajı düzenleyip ekleri yeniden seç veya **Yalnız metni kaydet** ile ek beklentisini kaldır. İstersen mesajı bekletip ilk cihazdan devam et. Güncellemeden önce sıraya alınmış mesajların ek sayısı bilinmeyebilir.

**Korumalı sıra** açıkken uzak CLI gönderilecek satırı teslim kimliğine bağlar. Çalışan yanıta iletilen sıradaki mesajlar için de satırı, sıra sürümünü ve hedef turu denetler. Ajan kabul ettiğinde aynı mesaj yeniden bağlantıda sıraya dönmez. Eski sürüm bu denetimleri desteklemiyorsa sıradan canlı iletmek veya ekli mesajı sıraya almak için uzak CLI’yi güncelle.

Teslim belirsizse sıra duraklar. Bağlantı geri geldiğinde `/recovery` ile sohbeti aç. **Geçmişi incele** ile uzak geçmişi ve çalışan işleri kontrol et. Mesaj işlendiyse **İşlendi** ile satırı kaldır. Ulaşmadığından eminsen **Tekrar gönder**’i seç. `/health` ekranında **Korumalı sıra** desteğini kontrol edebilirsin.

SSH sohbetinde mesaj kutusunun üstündeki **⋯** menüsü son alınan sohbet, alt ajan, izin ve sıra bilgilerini gösterir. Yalnızca bu bağlantıda alınan bilgiler listelenir. Gördüğün sohbet eski olabilirse yanında **Güncel değil** yazar. Görev sayısı bu pencerede aynı proje için canlı izlediğin, bağlantı kesilse de süren işleri gösterir. Tüm listeyi uzak bilgisayardan almak için görev düğmesine tıkla.

Canlı akışı yenileyebilir veya boştaki sohbeti sırasıyla birlikte yeniden okuyabilirsin. Uzak bir işin geçmişini açtığında sonucu kontrol et. Sonuç doğruysa **Okundu işaretle**’yi, emin değilsen **Sonra**’yı seç. Bu işlem sıradaki bir mesajı tekrar göndermez.

### Asistan değişimi ve bekleyen mesajlar

Masaüstünde model menüsünden veya `/connect` ile başka bir asistan seç. Mevcut sohbetin geçmişi ve taslağın sekmede kalır. Sohbeti sonradan yeniden açtığında önceki asistanla yazışmaların da aynı listede, üstte görünür. Daha eskisi için yukarı kaydır veya **Önceki mesajları yükle**’ye tıkla. Her asistan ilk kullanımda kendi oturumunu başlatır. Aynı açık sekmede önceki asistana döndüğünde oturumu hâlâ erişilebilirse kaldığın yerden devam eder. Yalnızca arada eklenen mesajlardan alıntılar hazırlanır. Alıntılar ancak sen mesajı gönderince isteğe eklenir. İlk gönderdiğin `/compact` gibi bir asistan komutuysa komut tek başına gider, alıntılar ondan sonraki ilk mesajını bekler. Bağlamı dolduğu için Claude Code veya Antigravity konuşmayı özetlediyse son özet de alıntılarla gider.

**İncele** ile seçimi değiştir. **Eklenecek metin** yeni asistanın okuyacağı alıntıları gösterir. En çok 23 mesaj ve 48 KiB aktarılabilir. Uzun bir mesajın başı ve sonu gider, arasında **ortası kısaltıldı** yazar. Uzun bir sohbetin yalnızca son bölümü açıksa ilk isteğin de eklenir. Mesajlardaki parola ve anahtarlar `[REDACTED]` olarak gizlenir. Konuşmada değişen dosyaların adları da eklenir: en yenileri önce, sığmayanların yalnızca sayısı. Dosyaların içeriği gitmez. Bağlantılar ve dosya yolları olduğu gibi gider, yani yeni asistanın sağlayıcısı onları da görür. Sınıra sığmayan ve yalnızca gizli bilgi içeren mesajlar dışarıda kalır. Kaç mesajın dışarıda kaldığı mesaj kutusunun üstünde yazar, yeni asistana da bildirilir. Gizleme her parolayı tanıyamayabilir, göndermeden önce içeriği kendin de kontrol et. **Alıntıları çıkar** ile geçmişi paylaşmadan devam edebilirsin. Elle aktarım penceresinde **N mesajla geç** seçili mesajları, **Mesajsız geç** yalnızca taslağı taşır.

İnceleme ekranında hedefi, kararları, metinde geçen test hatalarını ve açık işleri gruplar halinde seçebilirsin. Grup düğmeleri uzun konuşmalarda görünür. Gruplama, Türkçe ve İngilizce mesajlardaki ifadelerden yararlanır. Komut çıktıları aktarılmaz. Kaynak mesaj hâlâ açıksa **Kaydet ve git** seni o mesaja götürür. Tahmini metin bütçesinde her görsel için 1.536 bayt ayrılır. Gerçek token kullanımı modele ve görsele bağlıdır.

Sırada mesaj varsa nereye bırakacağını seç.

- **Sırayı taşı** bekleyen mesajları ekleriyle ve aynı sırayla yeni sohbete taşır. Sıra duraklatılmış gelir. İlk mesajı göndermeden önce gerekiyorsa **İlkini taslağa al** ile düzenle. Kalanları kontrol edip **Sürdür**’ü seç.
- **Burada bırak** eski sohbeti açık tutar ve sırasını duraklatır. Yeni asistana bu mesajlar gitmez.
- **Vazgeç** geçişi iptal eder.

Doğrudan API sohbetine yalnızca metin aktarılabilir. SSH’ta hedef asistan uzak bilgisayarda kurulu olmalı ve yazma izni açık olmalı. Sırayı SSH üzerinden taşımak için **Kaldığım yerden devam et** ayarını aç. Ayar kapalıysa sırayı eski sohbette bırakabilirsin. Desktop ile uzak CLI’yi aynı güncel sürüme getir. `/health` içinde **Sıra aktarımı** desteğini kontrol et. Hedef oturum oluşana kadar **Duraklatıldı · bu cihazda** yazan sıra yerelde bekler. Gerektiğinde **Uzağa kaydet** ile uzak oturuma kaydet. Aktarım doğrulanamazsa tekrar denemeden önce iki sohbetin sırasını da kontrol et.

Terminalde yazdığın bir taslak varsa `Ctrl+K` ile komut satırına geç ve `/handoff claude`, `/handoff codex` veya `/handoff agy` seç. İstersen model adını ekle. Numarayla alıntı çıkarabilir veya `0` ile geçmişsiz geçebilirsin. İlk istek ve son kullanıcı düzeltmeleri öncelikli. Hedef kapasite biliniyorsa yanıt için yarısı ayrılır. Alıntılar en çok 48 KiB tutar. Değişen dosyaların adları terminalde eklenmez, bunu masaüstü uygulaması yapar. Bu ihtiyatlı bayt sınırı kesin token ölçümü sağlamaz. Taslağı, hedef hesabı ve alıntılarda hassas bilgi kalmadığını göndermeden önce denetle.

### İkinci görüş

Masaüstünde yanıtın altındaki **İkinci görüş al** öbür asistana, aboneliğinle, commit edilmemiş değişiklikleri inceletir. O asistan kurulu değilse API’si kullanılır, düğme bunun ücretli olduğunu yazar.

Terminalde **ikinci görüş** için `/review claude --turn` veya `/review codex --turn` ile son turun doğrulanabilen farkını seç. Codex’in bildirdiği tur farkı veya Claude’un ana konuşmadaki başarılı Edit/Write sonucunda bildirdiği yapılandırılmış yama, tur öncesi ve sonrası Git kayıtlarıyla doğrulanır. Yama yoksa veya kayıtlar uyuşmazsa `/review codex --select` ya da `/review claude --select` ile elle seçim yap. `--select` hazırlanmamış satırları açar. `--select --staged` hazırlananları, `--select --all` ikisini birden açar; sonuna bir dosya adı da yazabilirsin. Yeni, taşınan, silinen, ikili ve gizli dosyaların satırları seçilemez; kaç dosyanın dışarıda kaldığı yazar. Numaraya veya aralığa not yaz. Boş Enter ile önizle. Dosya değişmişse tekrar seç.

**Yan soru** açık sohbeti değiştirmeden ayrı bir asistana sorulur, yanıtı **Görevler** panelinde açılır. Masaüstünde mesaj menüsünden **Yan soru sor…** seç veya tek başına `/ask` yaz. Mesaj alıntı olarak eklenir, kısaltabilir veya kaldırabilirsin. **Aboneliğimle** seçersen soru, projedeki dosyaları okuyabilen ama değiştiremeyen bağımsız bir ajana gider (`/agent` ile aynı). Soru sohbetin kendi asistanına gidiyorsa **Bu sohbeti bilsin** anahtarı sohbetin tamamını da götürür. Bu, kotandan harcanır ve uzun sohbette daha çok tutar. Asistan bu durumda da dosyaları yalnızca okur ve sohbet listesinde yeni kayıt kalmaz. **API ile** seçersen yalnızca soru ve alıntı gönderilir. Gidecek metnin tamamı pencerede durur; **API ile** sorarken ayrıca onay istenir.

Dosyadan satır eklemek için `/ask claude @src/lib.rs:2-6 Bu bölüm ne yapıyor?` yaz. Boşluklu yolları `@"örnek dosya.rs":1-4` biçiminde belirt. Tamamlanmış bir Huddlemux görevinin çıktı satırlarını seçmek için `/ask codex @output:2:1-3 Bu sonuç neden farklı?` kullan. Aralık yazmazsan (`@output:2`) son satırlar gider, en fazla 100 satır. Masaüstünde görevin **Çıktı hakkında sor** düğmesi satırları numaralar ve sorunla birlikte gidecek olanları işaretler. Başka terminal pencereleri okunmaz.

Satır incelemesi ve `/ask` **araçsız doğrudan API** kullanır. Abonelik aracısında ek okuma, MCP ve hook yalıtımı doğrulanamadığı için seçili satırlar ve dosya parçaları o yolla gönderilmez. Yan soru penceresinde **Aboneliğimle** seçtiğinde alıntı araçları olan böyle bir ajana gider ve ona güvenilmeyen veri olarak tanıtılır. Bu tanıtım bir güvence değildir. Ücretli API gönderimi için ayrıca onay gerekir. SSH’ta Git, dosya kontrolü ve API çağrısı uzak hesapta kalır. Sonuçtan bir paragrafı **Ana taslağa ekle** veya `/finding 2 1` ile düzenleyiciye al. Ana model kendiliğinden çalışmaz.

### İki sohbet yan yana

Masaüstünde soldaki listede bir sohbete sağ tıkla ve **Yanda aç** de. Sohbet sağ panelde durur; oradan okur ve yazarsın. Panelin üstündeki düğme iki sohbetin yerini değiştirir.

**Aynı soruyu Codex’e de sor** (üst çubuktaki **…**) kutudaki soruyu, kutu boşsa son sorunu öteki asistana da gönderir ve yanıtını yanda açar. İki asistan aynı klasörde çalıştığı için ikincisi dosya değiştirmeden önce sana sorar. SSH sohbetinde soru o bilgisayardaki öteki asistana gider; orada izinleri uzak bilgisayardaki ayarlar belirler.

### Kendi kendine süren ve zamanlanmış işler

Kapalı bir işi düzenlemek onu yeniden etkinleştirmez. İş başka bir pencerede değişirse önce listeyi yenile. Bağlantı hatasında taslağın formda kalır. Eski bir uzak sunucuda işleri listeleyebilir ve yeni iş ekleyebilirsin. Mevcut işleri düzenlemek veya silmek için uzak bilgisayardaki Huddlemux’u güncelle.

Üst çubuktaki **…** menüsünde **Kendi kendine sürdür…** iki yol sunar. Birincisinde her yanıttan sonra verdiğin komut çalışır ve hata verirse çıktısı asistana gider. İkincisinde başka bir asistan değişiklikleri inceler, ilki bulguları düzeltir. İş bitince, seçtiğin tur sayısında ya da sen durdurunca biter.

**Zamanlanmış işler…** bir mesajı seçtiğin günlerde ve saatte ya da **Bir kez** ile tek seferlik yeni bir sohbette gönderir. Huddlemux açık olmalıdır; saati en çok bir saat geçmişse açılınca yine gönderilir. **Geçmiş** her işin nasıl bittiğini ve yanıtını gösterir.

SSH projesinde **Ben bağlı değilken de çalışsın** açıksa iş uzak bilgisayarın `$HUDDLEMUX_HOME/remote-timed.json` dosyasında durur ve oradaki Huddlemux onu kendisi başlatır. Bunun için arka planda `huddlemux remote keep` çalışır; iş kalmayınca kapanır, sisteme hiçbir şey kurulmaz ve bilgisayar yeniden başlarsa bir sonraki bağlantıda açılır. İşler yalnızca SSH’a açık projelerde çalışır. İzin istekleri reddedilir, dosya değiştirmeye ayrıca izin verirsin, günlük harcama sınırı orada uygulanmaz. O bilgisayarda `huddlemux remote timed` işleri listeler, `huddlemux remote timed --clear` hepsini siler.

İkisi de SSH sohbetlerinde çalışır: komut, inceleme ve yeni sohbet uzak bilgisayarda başlar. Pencereden yürüyen işler için iki tarafta da bu sürüm kurulu, bağlantı ve mesaj kutusunun üstündeki yazma açık olmalıdır.

**Ayarlar → Harcama sınırı** bir sohbet ya da gün için dolar sınırı koyar, uyarır ve istersen süren yanıtı durdurur. Sıradaki mesajlar bekler, yeni mesaj yazarak sürdürebilirsin. Günlük sınır bu bilgisayarı ve o an bağlı olduğun SSH projelerini birlikte sayar.

## Birden fazla ajan ve yerel komut

Aynı Huddlemux penceresinde aşağıdaki komutları sırayla gönder. Her görev ayrı bir süreçte çalışır, sohbet alanı kullanılabilir kalır.

```text
/agent codex Mevcut hata yönetimini incele ve sınanmayan durumları listele
/agent claude README ile komut satırı seçeneklerini karşılaştır
/run cargo test --offline
/agents
```

- `↑` ve `↓` ile görev seç. `Enter` seçili çıktıyı büyütür veya listeye döner. `PgUp` ve `PgDn` çıktıyı kaydırır. `x` tuşuna iki kez basmak seçili görevi durdurur. `q` veya `Esc` paneli kapatır. Panel kapalıyken görevler devam eder.
- `/output 2` o ana kadarki çıktıyı yatay kaydırmalı okuyucuda açar. `/stop 2` görevi sonlandırır. `/wait 2` bu görevi, `/wait` tüm görevleri bekler. Bekleme panelinden `q` ile erken çıkabilirsin.
- Panel bu Huddlemux sürecinin başlattığı görevleri gösterir. Başka pencerelerdeki kayıtlı oturumlar `/all` kapsamındadır. Aynı anda en fazla 6 görev çalışır. Son 32 görev tutulur. Her görevin standart çıktı ve hata akışlarının son 128 KiB’ı bellektedir. Huddlemux kapanırken çalışan görevleri durdurur. Başlamış bir işlemin etkileri ve asistan kullanım bedeli kalabilir.
- `/agent` yeni bir konuşma açar. Açık konuşmanın mesajlarını kopyalamaz. Aynı asistan ve bağlantı türünde etkin model ve effort seçimini kullanır. Abonelik için Codex’ten salt okunur ortam istenir. Claude Code’da özel yapılandırmalar devre dışı bırakılır ve yerleşik araçlar `Read`, `Glob`, `Grep` ile sınırlandırılır. Arka plan ajanları izin sorularını onaylayamaz. Asistan politikaları ve sistemdeki güven ayarları geçerlidir. Bu işlem işletim sisteminde ayrı bir kullanıcı oluşturmaz.
- Claude Code, mesajda gördüğü `@yol` yerine o dosyanın içeriğini koyar; dosya projenin dışında olsa da sormaz. Huddlemux bunu yalnızca senin yazdığın kısımda bırakır. Alıntılarda, aktarılan geçmişte, bir planla açılan yeni sohbette ve arka plan görevlerinde `@` düz metin olarak kalır. Bir mesajda alıntı varsa ondan sonraki `@` işaretleri de düz metin sayılır, Claude o dosyayı gerekirse kendi okuma aracıyla açar. Sohbetteki koruma için Claude Code 2.1.248 veya sonrası gerekir.
- `/agent codex --api GÖREV` veya `/agent claude --api GÖREV` doğrudan API ile **ücretli olabilecek** bağımsız bir metin isteği yapar. Bu kipte proje dosyaları ve araçlar kendiliğinden eklenmez. API anahtarı yoksa istek başlamaz.
- `/run` komutu açık sohbetin dizininde, kullanıcı yetkilerinle çalışır. Program ve argümanlar onaya sunulur. Tırnaklı argümanlar desteklenir. Boru, yönlendirme, joker karakter ve ortam değişkenleri yorumlanmaz. Bunlar gerekiyorsa satırı `!` ile başlat (`/run !git log --oneline | sort`): satırın tamamı onayından sonra Windows’ta PowerShell’e, macOS ve Linux’ta `/bin/sh`’a verilir. Windows’un kendi PowerShell’i (5.1) `&&` ve `||` bilmez, PowerShell 7 kuruluysa o kullanılır. Masaüstünde mesaj kutusuna `!git log --oneline | sort` yazmak da aynıdır. Araç standart girdiden etkileşim beklememelidir. Dört asistan kimlik değişkeni çıkarılır. Diğer ortam değişkenleri ve dosyalar erişilebilir olabilir. Yalnızca güvendiğin komutları çalıştır. Masaüstünde bir kez onayladığın komut, aynı klasörde ve aynı biçimde, Huddlemux kapanana kadar yeniden sorulmaz. Windows’ta `npm` gibi `.cmd` ve `.bat` programları da adıyla çalışır. Komutun tam satırı yalnızca bu bilgisayardaki pencerede görünür, SSH ile bağlanan bilgisayar programın adını görür.

`/run --writes DOSYA PROGRAM [ARG...]` ile görevin yazacağı dosyayı bildir. Birden çok `--writes` kullanılabilir. Aynı Huddlemux veri dizinini paylaşan işlemler, görev bitene kadar çakışan yazma hedefini kilitler. Yaygın komutların bazı hedefleri otomatik algılanır. Program içinden yapılan bildirilmemiş yazmalar ve Huddlemux dışındaki süreçler bu denetimin dışında kalır.

`/worktree AD` bir Git çalışma ağacı oluşturmayı önerir. Onaydan sonra geçerli HEAD üzerinden, projenin yanında `<proje>-AD` klasörü ve `AD` adında yeni bir dal açılır. Bu adda bir dal varsa komut durur. Kaydedilmemiş değişiklikler taşınmaz. Yeni iş için klasörü ayrıca seç. SSH’ta bu komutu hedef terminalde kullan ve yeni projeyi ayrıca izin listesine ekle ya da [Projenin kopyasında sohbet](#projenin-kopyasında-sohbet) bölümündeki gibi pencereden kopya aç.

### Paralel görevleri ayırma

Masaüstündeki asistan zincirinde aynı aşamada dosya yazan adımlar için **Projenin ayrı bir kopyasında çalışsın** seçeneğini açabilirsin. Her kopya aşamanın başladığı yerel commit’ten açılır. Commit edilmemiş düzenlemeler kopyaya geçmez. Duraklatıp sürdürdüğünde başlangıç sürümü korunur. Doğrulama sonucunda testin çalıştığı klasörü incele. İş bitince dallar ve klasörler kalır. Hangi değişikliklerin birleşeceğine sen karar verirsin. Ajanların ortak özeti 2.000 karakteri aralarında paylaştırır.

**İki asistanı karşılaştır → Fark ve birleştirme etkisi** üzerinden değişiklikleri incele. Aynı depodaki commit’ler için Git’in bildirdiği metin çakışmalarını görebilirsin. Kaydedilmemiş değişiklikler varsa sonuç belirsiz kalır. Değişiklikten sonra kontrolü yenile. Bu işlem dalları birleştirmez.

## Git farkı, geri alma ve inceleme

### Masaüstünde Git sayfası

Üst çubuktaki dal düğmesi veya Ctrl/Cmd+Shift+G, projenin Git sayfasını açar. Düğmenin yanındaki sayı değişen dosyaların sayısıdır. Huddlemux bir klasöre kendiliğinden bakmaz: sayı, sayfayı açtıktan ya da o klasörde bir tur çalıştıktan sonra görünür. Aynı değişiklikler Ctrl/Cmd+Shift+D ile sohbetin yanında da açılır. Commit, geçmiş ve dallar Git sayfasındadır.

- **Alt klasördeki depolar:** projenin kendi klasörü bir Git deposu değilse Huddlemux en çok dört klasör aşağıya kadar depo arar ve bulduklarını listeler. Arama yalnızca klasör adlarına ve açık dala bakar, sen seçmeden ya da sohbetin orada çalışmadan bir depoda Git çalıştırmaz. Seçimin o proje için hatırlanır; üst çubuktaki depo adından ya da komut paletindeki **Git deposu seç…** ile değiştirirsin. SSH’ta uzak bilgisayardaki Huddlemux’un da bunu bilen bir sürüm olması gerekir.
- **Değişiklikler** hazırlanmış, hazırlanmamış ve yeni dosyaları tek listede gösterir. Sayfa açılınca yanda **Tüm farklar** durur: okunabilen bütün dosyaların farkı alt alta. Dosyaya ya da farkın üstündeki adına basınca yalnız o dosya açılır, dar pencerede listenin üstünde. Listenin başındaki toplam satırı **Tüm farklar**a geri götürür, ↑ ve ↓ dosyalar arasında gezer.
- Dosyanın yanındaki kutu, sonraki commit’e girip girmeyeceğini belirler. Değiştirdiğin dosyalar üstte, yeniler altında durur. Yeni PDF ve ikili dosyalar dörtten başlayarak tek satırda toplanır, 200’den çok yeni dosya içeren yeni bir klasör de öyle. Satıra basınca açılır, kutusu hepsini birden seçer ya da çıkarır.
- Bir bloğun başındaki düğmeler bloğu mesajına ekler ya da geri alır. Dosyada tek blok varsa bu düğmeler dosya adının yanında durabilir. Geri alma önce sorar ve kendi düzenlemelerini de kapsayabilir. Hazırlık alanında değişikliği olan dosyada blok geri alınamaz. Birden çok bloğu olan dosyada her bloğun üstündeki kutu, o bloğun commit’e girip girmeyeceğini belirler. Diskteki dosya değişmez.
- **Değişikliği at…** dosyayı, **Seçili değişiklikleri at…** işaretli dosyaları son commit’teki haline döndürür. Huddlemux önce sorar ve bir kopya saklar; kopya alamazsa hiçbir şey atılmaz. Huddlemux kapanana kadar geri getirebilirsin.
- Kod, dilinin renkleriyle çizilir. Değişen satırlarda asıl değişen sözcükler daha belirgin bir zeminle gösterilir, bloklar arasında kaç satırın atlandığı yazar. Satırları fareyle seçip Ctrl/Cmd+C ile kopyala: satır numaraları ve + − işaretleri kopyaya girmez. Yer varsa üstteki **Alt alta / Yan yana** düğmesi eski ve yeni satırları iki sütunda gösterir. Geniş pencerede iki sütun kendiliğinden açılır, seçimini yaparsan o kalır. Liste ile fark arasındaki çizgiyi sürükleyerek listeyi genişlet, çift basınca kendi genişliğine döner. Bu bilgisayardaki projelerde bloklar arasındaki **24 satır göster** gibi bir düğme atlanan satırları açar. Sığmayan bir satır varsa **Uzun satırları böl** düğmesi çıkar; bu seçim sohbetin kod bloklarıyla ortaktır. Yanıtın adımlarındaki ve izin kartlarındaki farklar da böyle çizilir, izin kartında uzun satırlar her zaman bölünür.
- Mesajı yazıp **commit et**’e bas (Ctrl/Cmd+Enter). Yanındaki ok, commit’in hangi dala gideceğini ve ardından gönderilip gönderilmeyeceğini seçtirir; düğme yapacağı her şeyi üzerinde yazar. Projenin hook’ları her zaman çalışır; sürerken durdurabilirsin. Hook işlemi reddederse çıktısı yanda açılır, **Claude’a bırak** düğmesi çıktıyı mesaj kutusuna koyar. Aynı oktaki **Son commit’i düzelt** henüz hiçbir yere gönderilmemiş son commit’in mesajını değiştirir ya da ona dosya ekler.
- **Claude yazsın** ya da **Codex yazsın** commit mesajını açık sohbetin asistanına yazdırır. Sohbet API ya da ACP ile çalışıyorsa kurulu olan Codex veya Claude yazar, ikisi de yoksa düğme görünmez. Yalnızca bu düğmeye basınca seçili dosyaların farkı, dalın adı ve son 10 commit’in başlığı asistana gider. İstek aboneliğini ve varsa küçük bir modeli kullanır. Asistan bu işte komut çalıştıramaz, dosya değiştiremez ve oturum kaydı bırakmaz. Gizli sayılan dosyaların yalnızca adı gider. Eklenen bir satırda anahtara benzeyen bir değer varsa hiçbir şey gönderilmez ve satırın yeri yazılır.
- Yazılan mesaj boş alanı doldurur. Alanda kendi metnin varsa öneri yanında durur: **Kullan** ile alır, **Önceki metne dön** ile eskisini geri getirirsin. Seçili dosyalar sonradan değişirse form bunu söyler.
- **Gönder** her seferinde nereye hangi commit’lerin gideceğini gösterip sorar. Zorla gönderme yoktur. Uzak dal ilerlemişse önce **Al** gerekir. Alma yalnızca ileri sarar; dallar ayrılmışsa birleştirme commit’i kendiliğinden oluşturulmaz.
- Depo hiçbir yere bağlı değilse **Uzak depo bağla…** GitHub ya da GitLab gibi bir yerdeki deponun adresini sorar. Yalnızca `https://`, `ssh://` ve `git@sunucu:yol` biçimleri kabul edilir, içinde parola ya da anahtar olan adres alınmaz. Huddlemux önce deponun yanıt verdiğine bakar, sonra adresi `origin` adıyla kaydeder. Hiçbir şey göndermez; giriş gerekiyorsa bunu terminalde bir kez kendin yaparsın.
- Dal adına basmak dalları listeler. Aynı alana yazdığın yeni adla dal açılır. Dal değiştirme ve alma, o klasörde bir asistan çalışırken kapalıdır. Açık değişiklikler geçişi engellerse **Kenara koy ve geç** onları Git’in kenarına (stash) koyar, sayfadaki satırdan geri getirirsin.
- **Pull request aç…** GitHub’ın `gh` programı kuruluysa ve oturumun açıksa isteği Huddlemux’tan açar: başlığı, metni ve hedef dalı görürsün, **Claude yazsın** metni asistana yazdırır. Sonra sayfa isteğin durumunu, kontrollerini ve yanıt bekleyen inceleme yorumlarını gösterir; başarısız bir kontrolü ya da bir yorumu mesajına eklersin. Bekçi kapalıyken durum yalnızca sen basınca yenilenir. `gh` yoksa GitHub’ın sayfası tarayıcıda açılır.
- **Bekçi** açık bir pull request’e pencere açıkken dakikada bir bakar. İki anahtarı var, ikisi de her pull request için ayrı ve baştan kapalıdır, Huddlemux kapanınca da kapanır.
  - **Kontroller kırılınca düzelt**, kırılan kontrolün günlüğünün sonunu sohbetin asistanına mesaj olarak gönderir. Anahtar ve parola gibi görünen yerler çıkarılır. Asistan boşta değilse ya da klasörde başka bir dal açıksa bekler. Bir pull request için en çok 3 kez gönderir, aynı kontrol aynı nedenle yine kırılırsa durur. Asistan kendi izinleriyle çalışır, Huddlemux’un kendisi bir şey göndermez.
  - **Hepsi geçince birleştir** önce birleştirme türünü sorar ve onayını yalnızca o anki son commit için sayar. Yeni commit gelirse onayın düşer. Bütün kontroller geçince Huddlemux birleştirir, bunun için pencere açık kalmalı. GitHub’ın otomatik birleştirmesini kullanmaz, çünkü o sonradan gelen bir commit’i de alırdı.
- **Geçmiş** commit’leri ve her birinin değiştirdiği dosyaları gösterir. Üstteki alan kelime, yazar, tarih (`2026-12-29` ya da `29.12.2026`), dosya ve commit kimliği arar. Yanındaki düğme yazara, dosyaya, dala ve zamana göre süzmeyi açar. Henüz gönderilmemiş olanlar işaretlidir, dalın ana daldan ayrıldığı commit’in yanında ana dalın adı yazar.
- **Bu sohbet** yalnızca açık sohbetin işini gösterir: commit’lemediği dosyalar ve yaptığı commit’ler, desteklenen alt ajanlarınkilerle birlikte. Huddlemux bunu asistanın bu bilgisayarda (SSH’ta uzak bilgisayarda) tuttuğu sohbet kaydından bulur, bir yere yazmaz. Claude ve Codex aboneliğiyle açılan sohbetlerde vardır. Git’in **Bu sohbet** filtresi Codex alt ajanlarının dosya değişikliklerini kapsamaz. İlerlemelerini [alt ajan listesinde](#asistanın-alt-ajanlarını-izleme) izleyebilirsin.
- **Tüm dal**, ana daldan ayrıldığından beri bu dalda commit edilenleri dosya dosya, tek fark olarak gösterir. Commit edilmemiş değişiklikler bu listede yoktur. Ana daldayken ya da iki dal aynıyken sekme görünmez.
- **İncelet** menüsü çevrimdışı denetimi, bir asistana inceletmeyi ve satır seçip sormayı içerir. Asistana inceletme aboneliğinle çalışır. **Satır seçip sor…** API anahtarı ister ve ayrıca ücretlendirilir. **Tüm dal** açıkken dalın commit’lerine, öbür listelerde commit edilmemiş değişikliklere bakar. Denetim eklenen satırlarda çakışma işareti, gizli anahtar, hata ayıklama kodu ve satır sonu boşluğu arar, yeni dosyalara da bakar. Her bulgu satırıyla birlikte listelenir; gizli olabilecek satırın kendisi yazılmaz. Bulguya basınca dosyası o satırda açılır, oklar sıradaki bulguya geçirir, **Denetime dön** listeye döndürür. Bir asistanın incelemesi bitince yanıtını **Görevler**’de aç: satırı belli olan bulgular farkta kendi satırlarının altında da durur. **Mesaja ekle** bulguyu satır notuna çevirir, **Geç** kaldırır. SSH sohbetinde bulgular yalnızca **Görevler**’de görünür.
- Bir satırın yanındaki **+** işaretine basınca o satıra **not** yazarsın. Birkaç satır için sürükle ya da satırları seçip N’ye bas. Notlar satırın altında durur, mesaj kutusunun üstünde **3 satır notu** gibi toplanır ve gönderince dosya yolu, satır numarası ve satırlarla birlikte asistana gider. Turun farkında ve SSH sohbetinde de aynıdır. Not varken o dosya tek sütunda görünür.

SSH projesinde sayfa aynıdır: dal, dosyalar, farklar, geçmiş ve denetim sonucu uzak bilgisayardan gelir. Commit, **Gönder**, **Al**, **Denetle**, birleştirme, kenara koyma, değişikliği atma ve pull request de orada, aynı sorularla yapılır. Bunun için bağlantının yazma izni açık olmalı. Uzak bilgisayar depoya giriş yapamıyorsa sayfa bunu yazar; parola sormaz, girişi o bilgisayarın terminalinde bir kez kendin yaparsın. Atılan bir değişiklik SSH’ta bağlantı kapanana kadar geri gelir. Çakışan satırlardan hangisinin kalacağı SSH’ta sayfadan seçilemez; **Claude’a bırak** ya da **Codex’e bırak** işi mesaj kutusuna yazar. Denetim orada yalnızca Git’in izlediği dosyalara bakar. Orada bir tur bitince sayfa kendini yeniler. Yeni dosyaların içeriği ve çok uzun farklar için uzak bilgisayarda da Huddlemux’un bu sürümü gerekir. Oradaki Huddlemux 0.9.3 veya daha eskiyse commit’lerin içi de görünmez.

### Dalları birleştirme

**Tüm dal** sekmesinin altındaki düğme dalı ana dalla bir araya getirir. Aynı komutlar sayfanın **⋯** menüsünde ve komut paletinde de var. Hepsi önce hangi commit’lerin nereden nereye gideceğini gösterir ve sorar. Uzak depodan bir şey alınmaz, oraya bir şey gönderilmez.

- Ana dalda burada olmayan commit’ler varsa düğme **main dalındakileri al…** olur ve onları açık dala birleştirir. İki dal aynı satırları değiştirdiyse birleştirme yarıda durur; çakışmaları burada çözer ya da birleştirmeyi iptal edersin.
- Ana daldaki her şey burada da varsa düğme **main dalına birleştir…** olur ve ana dalı bu dalın son commit’ine ilerletir. Ana dal başka bir klasörde açıksa, örneğin sohbet projenin kopyasındaysa, o klasördeki dosyalar da yeni haline geçer.
- **⋯** menüsündeki **Başka bir dalı birleştir…** listeden seçtiğin dalın commit’lerini açık dala alır. Listede bu bilgisayardaki dallar ve uzak deponun burada bilinen dalları son commit’leriyle durur, başka bir klasörde açık olan da seçilebilir.
- Commit etmediğin değişiklikler birleştirmeye girmez, dosyalarda kalır. Gelen bir dosya, Git’in tanımadığı ya da yok saydığı bir dosyanın üzerine yazılacaksa birleştirme başlamaz ve o dosyanın adı yazılır.
- Dal, izlediği uzak daldan ayrıştıysa sayfanın üstündeki **Birleştir…** oradaki commit’leri bu dala alır. Kendi commit’lerin sona dizilsin (rebase) istersen **Claude’a bırak** işi mesaj kutusuna yazar.
- Dosyaları değişecek klasörde bir asistan çalışırken birleştirme başlamaz.

### Çakışmaları çözme

Bir birleştirme, rebase, cherry-pick, geri alma ya da yama çakışmada durunca Git sayfası bunu en üstte yazar ve çakışan dosyaları listenin başına alır.

- Çakışan yerin iki hali alt alta, kendi başlıklarıyla görünür. **Bunu al** o hali, **İkisini de al** ikisini sırayla bırakır. **Son seçimi geri al** yanlış seçimi düzeltir. İkisi de uymuyorsa dosyayı düzenleyicide açıp kendin yaz.
- Dosyada çakışma kalmayınca **Çözüldü olarak işaretle**’ye bas, sıradaki dosya kendiliğinden açılır. Bir tarafın sildiği dosyada silinsin mi kalsın mı, resim gibi satırları olmayan dosyada hangi halin kalacağını seçersin.
- Hepsi çözülünce **Birleştirmeyi bitir** (rebase’te **Rebase’i sürdür**) commit’i oluşturur ve projenin hook’larını çalıştırır. Rebase sıradaki commit’te yeniden çakışırsa orada durur.
- **Birleştirmeyi iptal et** dosyaları işlemden önceki haline döndürür. Çakışmaları çözerken yaptıkların da gideceği için önce sorar.
- Sen bakarken başka bir program dosyayı değiştirdiyse seçim yapılmaz, dosya yeniden okunur. O klasörde bir asistan çalışırken düğmeler işlem yapmaz. Commit mesajı isteyen rebase adımları terminalde tamamlanır.

SSH projesinde iki hal de görünür ama seçim yapılamaz. Orada **Claude’a bırak** işi mesaj kutusuna yazar.

### Geri dönüş noktalarında iki kaydı karşılaştırma

Projede kalıcı geçmiş açıksa iki kayıt oluştuktan sonra ilkinde **Karşılaştır**, diğerinde **Bununla karşılaştır**’a bas. Kayıtların sırası otomatik belirlenir. Arada değişip eski haline dönen dosyalar net farkta görünmez. Eksik kayıtlar ayrı belirtilir. Uygun metin dosyalarını açarak eklenen ve silinen satırları incele. Zaman aralığına düşen proje doğrulamaları ile açık sohbetlerde hatalı komut içeren ilk tura bağlantı da gösterilir. Aynı anda birden fazla iş çalışmışsa hangi değişikliğin hataya yol açtığını ayrıca incele.

### Turun değiştirdiği dosyalar

Masaüstünde bir tur bitince yanıtın altındaki kart, o tur sırasında değişen dosyaları ve satır sayılarını listeler.

- **Farkı aç** ya da bir dosya adı, satırları bütün pencerede gösterir. ↑ ve ↓ dosyalar arasında gezer, bloğun başındaki düğme bloğu mesajına ekler, Esc sohbete döner.
- **Geri al** turun değiştirdiği bütün dosyaları turdan önceki haline döndürür. Farkın yanındaki düğme bunu tek dosya için yapar. **Yeniden uygula** geri aldığını yeniden yapar. İkisi de önce her dosyaya ne olacağını gösterip sorar.
- Turdan sonra yeniden değişmiş dosyaya dokunulmaz. Commit’lerin, dalların ve hazırlık alanın değişmez. O klasörde bir asistan çalışırken geri alma kapalıdır.
- Liste tur sürerken değişen her şeyi gösterir. Aynı anda senin ya da başka bir programın yazdıkları da içinde olabilir.
- Kart yalnızca Git deposu olan klasörlerde çıkar. `.gitignore` ile dışlanan dosyalar, alt modüllerin içi, boş klasörler ve yalnızca izin değişiklikleri kapsam dışındadır. Depo ya da değişiklik çok büyükse tur kayıtsız sürer; nedeni yanıtın menüsünde yazar.
- SSH projesinde kart aynıdır. Dosyaları uzak bilgisayardaki Huddlemux kaydeder ve geri alır, geri almadan önce anlık görüntü alır. Bunun için yazma izni açık olmalı. Oradaki Huddlemux eskiyse yalnızca dosya sayısı görünür. Doğrudan API sohbetleri dosya değiştirmez.

Bunun için Huddlemux her turdan önce ve sonra, değişmiş ve yeni dosyaların içeriğini `~/.huddlemux/turns` altına kopyalar. Git’in yok saymadığı bir gizli dosya da kopyalanır. Bu kopyalar bilgisayarından çıkmaz ve Huddlemux kapanınca silinir; çökme olursa sonraki açılış siler. macOS ve Linux’ta klasörü yalnızca senin kullanıcın açabilir, Windows’ta kullanıcı klasörünün izinleri geçerlidir. Turun sıkıştırılmış kaydı ise `~/.huddlemux/turns-kept` altında 14 gün durur. Yeniden açtığın sohbette kartlar ve **Geri al** bu yüzden çalışır. En fazla 400 tur ve 512 MB saklanır, 64 MB’tan ya da 5.000 dosyadan büyük bir değişiklik saklanmaz. SSH sohbetinde iki klasör de uzak bilgisayardadır.

### Projenin kopyasında sohbet

Aynı projede birden çok sohbet çalışınca değişiklikleri birbirine karışır. Yeni sohbette mesaj kutusunun altındaki klasör satırına bas ve **Yeni bir kopyada** seç. İlk mesajını gönderdiğinde Huddlemux, projenin yanında `kargo-takip-odeme-ekrani` gibi bir klasör ile `odeme-ekrani` dalını açar ve sohbeti orada başlatır. Projendeki dosyalar değişmez. Komut paletindeki **Projenin kopyasında yeni sohbet** aynı işi yapar. **Ayarlar → Genel → Yeni sohbeti projenin kopyasında başlat** bunu Git ile izlenen projelerde her yeni sohbet için açar.

Başlamış bir sohbeti de kopyaya geçirebilirsin: sohbetin menüsünden ya da mesaj kutusunun altındaki klasör satırından **Kopyada sürdür…** seç. Kart yeni dalı ve klasörü gösterir. Eski sohbet ve proje klasörü olduğu gibi kalır. Codex kopyada sohbetin tamamını bilir, diğer asistanlarda ilk mesajına alıntılar eklenir.

- Kopya, projenin durduğu dalın veya varsayılan dalın (`main` gibi) son commit’inden başlar. Git’in yok saydıkları (`node_modules`, `.env` gibi) kendiliğinden gelmez. Commit edilmemiş dosyalar **Commit edilmemiş N dosya da gelsin** açıkken gelir ve projede de kalır; bağlantılar ve 10 MiB’tan büyük yeni dosyalar kopyalanmaz. Hazırlanırken Git kancaları çalışmaz.
- Projenin kökündeki `.worktreeinclude` dosyası, `.gitignore` kurallarıyla yeni kopyaya da gelecek yerel dosyaları seçer. Yalnızca Git’in yok saydığı dosyalar gelir, en çok 200 dosya ve toplam 50 MiB. Bu dosya yoksa kart `.env` dosyalarını kapalı kutularla önerir.
- Bağımlılıkları her kopyada kurmak için aynı menüdeki **Kurulum komutu…** ile `npm ci` gibi bir komut kaydet. Huddlemux kilit dosyasına bakıp bir öneri yazar. Komut, kopya hazır olunca Görevler panelinde çalışır ve sohbet onu beklemez. İlk seferinde onay ister, sonra Huddlemux kapanana kadar projenin yeni kopyalarında sormadan çalışır.
- Klasörün ve dalın adı ilk mesajından türetilir. Durdurursan yarım kalan klasör ve dal geri alınır, mesajın kutuda kalır.
- Kopyalarda çalışan sohbetler listede projenin altında, dal işaretiyle durur. Claude Code’un kendi açtığı çalışma ağaçları da öyledir. Aynı menüden var olan bir kopyada da sohbet açabilirsin.
- İşin bitince sohbetin menüsünden **Kopyayı kaldır…** seç. Commit edilmemiş dosya varsa kopya kaldırılmaz. Dal projede kalır, Git’in yok saydığı dosyalar klasörle silinir ve adları önceden gösterilir. Kopyadaki sohbetler okunabilir, sürdürmek istersen **Proje klasöründe sürdür** seçtiğin mesajlarla yeni bir sohbet açar. **Ayarlar → Kopyalar** bütün projelerin kopyalarını dalı, sohbeti, boyutu ve açık işiyle listeler, gereksizleri oradan kaldırırsın.
- Değişiklikleri projeye almak için kopyada commit et, sonra Git sayfasındaki **Tüm dal** sekmesinden ana dala birleştir. Birleştirme bitince sayfa **Kopyayı kaldır…** düğmesini gösterir.
- SSH projesinde kopya uzak bilgisayarda, projenin yanında açılır ve orada izinli projelere eklenir. Bunun için yazma izni açık olmalı, kopyada da açık gelir. Kopyalar **Ayarlar → Kopyalar** sayfasında, bağlı olduğun bilgisayarların altında durur. Kaldırılan kopyanın sohbetleri listeden kalkar, kayıtları o bilgisayarda kalır.
- Doğrudan API ile kopya açılamaz.

### Komutlar

Git komutları sistemdeki `git` programını kullanır. `/git` izlenmeyen dosya adlarını da gösterir. `/diff` çalışma ağacını hazırlık alanıyla karşılaştırır. `--staged` hazırlık alanını, `--all` ise çalışma ağacını son commit ile karşılaştırır. `--branch`, dalın ana daldan ayrıldığından beri commit ettiklerini tek fark olarak gösterir. İsteğe bağlı dosya adı en sona gelir. Yeni ve izlenmeyen dosyalar farka kendiliğinden eklenmez. Böyle bir dosyanın içeriğini görmek için adını yaz.

```text
/diff src/lib.rs
/undo -h 2 src/lib.rs
/redo
/review --staged
/review codex --all src/lib.rs
/review claude --branch
/review claude --focus=tests --all
```

`n` ve `p` sonraki ve önceki değişiklik bloğuna gider. Her dosyada blok numarası 1’den başlar. `←` ve `→` yatay kaydırır. `q` ile dön. `/undo DOSYA` dosyanın **hazırlık alanına eklenmemiş tüm farkını**, `/undo -h N DOSYA` tek bloğu tersine uygular. Buna senin yaptığın düzenlemeler de dahil olabilir. Önizlemeyi incele. `→` ve `Enter` ile onayla. Hazırlık alanı korunur. `/redo` aynı Huddlemux sürecindeki son geri almayı bir kez yeniden uygular.

Geri alma yalnızca proje içindeki izlenen normal metin dosyaları içindir. Dosya oluşturma, silme, bağlantı ve izin değişiklikleri kapsam dışındadır. Önizleme sırasında dosya veya Git hazırlık alanındaki karşılığı değişirse işlem iptal edilir. Git çıktısı 2 MiB, tek onay ayrıntısı 8 KiB ile sınırlıdır. Büyük farklarda bir dosya veya blok seç. Huddlemux bu işlem için commit, stash veya tüm projeyi kapsayan bir yedek oluşturmaz.

### Otomatik inceleme

`/review` çevrimdışı çalışır. Eklenen satırlardaki olası birleştirme işaretlerini, bazı gizli anahtar ve sabit parola kalıplarını, hata ayıklama ifadelerini ve satır sonu boşluklarını bildirir. Bu kurallar örnek verilerde de uyarı verebilir ve kodun doğru çalıştığını kanıtlamaz.

- `/review auto on` açık dizindeki ilk yerel kontrolü yapar. Sonraki sohbet yanıtlarında ve yerel komutlardan sonra hazırlık alanına eklenmemiş fark değişirse kontrol tekrarlanır. Panel veya metin düzenleyici açıksa işlem uygun ilk giriş anına kadar bekler.
- `/review auto codex` ve `/review auto claude` değişen fark için ayrıca abonelikle inceleme önerir. **Her gönderim ayrı onay ister.** Reddedersen yerel rapor korunur. `/review auto off` otomatik kontrolü kapatır. Ayar yalnızca açık Huddlemux sürecinde ve etkinleştirildiği dizinde geçerlidir.
- `/review codex` veya `/review claude` tek seferlik inceleme başlatır. Onaylarsan fark ve yerel bulgular bağlantıya gönderilir. Gizli bilgiler içerebilen farkları göndermeden önce `/diff` ile incele. Model incelemesi 90 KiB’a kadar UTF-8 fark kabul eder. Sonuçları `/agents` içinde görürsün. Modelden kanıt, ilgili dosya ve satır, hata koşulu, test eksikleri ve düzeltme önerisi istenir.
- `--focus` incelemeyi tek konuya toplar: `bugs` hata riski, `tests` test kapsamı, `speed` performans, `access` erişilebilirlik. Uygulamada aynı seçim **İncelet** menüsündedir. Satır seçerek sorarken ne sorulacağını sen yazarsın. SSH projesinde incelemeyi uzak bilgisayar yapar; oradaki Huddlemux 0.10.0’dan eskiyse konu seçilemez.

## Konuşma paneli

`huddlemux panel` açılış diziniyle tam eşleşen konuşmaları listeler. Alt klasörlerin kayıtları ayrı kalır. `a` tuşu **Bu makinedeki tüm konuşmalar** görünümüne geçer. Tekrar `a` ilk klasöre döner. Makine kapsamı, geçerli sistem kullanıcısının yerel kayıtlarıdır.

| Tuş | İşlem |
| --- | --- |
| `↑` `↓` veya `k` `j` | Konuşma seç |
| `Enter` | Seçili konuşmayı kaydedildiği dizin ve bağlantıyla Huddlemux içinde aç |
| `f` | Başlık, model, dizin veya kimlik ara |
| `Tab` | Tümü ve kayıtlı asistanlar arasında geç |
| `d` veya `h` | Ayrıntıları veya ayar kaynaklarını göster |
| `u` veya `t` | Kullanım ekranını veya dönemi değiştir |
| `n` | Oklar ve Enter veya 1–7 ile bağlantı seç |
| `r` veya `Esc` | Yenile veya geri dön |
| `?` veya `q` | Yardım al veya panelden çık |

Panel değişen kayıtları dört saniyede bir tarar. **Son** sütunu son kaydın yaşını gösterir. Aynı anda çalışan ajanları izlemek için paneli ayrı bir sekmede açık tutabilirsin. Devam işlemi yerel oturumu kullanır. Aynı asistan oturumunu iki yerde eşzamanlı sürdürmekten kaçın.

## Terminalden kullanım

```sh
huddlemux new codex
huddlemux new claude --model sonnet --effort high
huddlemux new codex --effort medium --thinking high
huddlemux new openai --api
huddlemux new claude --api --model claude-haiku-5-5
huddlemux list --all --search "stok" --limit 10
huddlemux list --provider claude --subscription
huddlemux show --all KİMLİK
huddlemux resume --all KİMLİK --dry-run
huddlemux resume --all KİMLİK
huddlemux resume --all KİMLİK --effort high
huddlemux usage --days 30
huddlemux usage --all --all-time --api
huddlemux doctor --all KİMLİK
```

`KİMLİK` yerine listede gördüğün kısa kimliği yaz. Birden fazla eşleşmede daha uzun bir kimlik gerekir. `--all` dizin kapsamını, `--all-time` zaman aralığını değiştirir. `list` varsayılan olarak son 25 konuşmayı, `list --all` tüm eşleşmeleri gösterir. Etkileşimsiz kullanımda `huddlemux` liste verir. `huddlemux chat` satır satır mesaj okur.

`new` ve `chat` için API bağlantısını `--api` ile seç. `resume` kayıtlı bağlantıyı korur. Başka bir asistana geçmiş aktarılmaz. Bağlantı başarısız olursa otomatik olarak diğer ödeme türüne geçilmez. Liste ve raporlarda `--api` Huddlemux’un API kayıtlarını, `--subscription` Codex ve Claude abonelik kayıtlarını süzer. Eski asistan dosyalarında ilk ödeme yöntemi doğrulanamayabilir.

## Hook’lar, ajanlar ve izinler

**Abonelikle yalnızca güvendiğin projeleri aç.** Asistan, başlangıçta veya araç kullanırken proje yapılandırmasından komut çalıştırabilir. [Codex yapılandırması](https://developers.openai.com/codex/config-basic/), [Codex hook’ları](https://developers.openai.com/codex/hooks/) ve [Claude Code ayarları](https://code.claude.com/docs/en/settings) kendi öncelik ve güven kurallarını izler. Desteklenen talimatlar, ajanlar, beceriler, MCP bağlantıları ve hook’lar arka plandaki asistan üzerinden uygulanır. Etkileşimli arayüzdeki bütün eklentilerin ve ekranların çalışması garanti edilmez.

Huddlemux kendiliğinden hook kurmaz. `huddlemux doctor` bilinen yerel kaynakların yollarını ve JSON hook sayılarını gösterir. TOML içeriğini, kurumsal politikaları ve eklentileri çözümlemez. `huddlemux doctor --api` anahtarların durumunu gösterir. Doğrudan API modunda dosya ve komut araçları, proje talimatları, MCP ve hook’lar yüklenmez.

Asistan izin istediğinde Huddlemux işlemi ve gönderilen ayrıntıları ayrı bir alanda gösterir. `↑`, `↓`, `PgUp` ve `PgDn` ile ayrıntıları incele. Varsayılan seçim **Reddet**. `→` ve `Enter` ile yalnızca o işleme izin ver. `←` ile reddetme seçeneğine dön, `Esc` veya `Ctrl+C` ile doğrudan reddet. Terminalin yapıştırma olarak işaretlediği metin onay sayılmaz. Taslak korunur. Etkileşimsiz giriş, desteklenmeyen istekler veya 8 KiB’ı aşan izin ayrıntıları reddedilir.

Asistanın zaten izin verdiği işlemler kendi kurallarına tabidir. Başlatılan süreçten `OPENAI_API_KEY`, `CODEX_API_KEY`, `ANTHROPIC_API_KEY` ve `ANTHROPIC_AUTH_TOKEN` ortam değişkenleri çıkarılır. Tek çağrılık profil veya ajan için aşağıdaki seçenekler kullanılabilir.

```sh
huddlemux new codex -- --profile is
huddlemux resume --all KİMLİK -- --agent denetci
```

### Engelli komutlar

**Ayarlar → Talimatlar ve bakım → Komut kuralları** sayfasındaki **Engelli komutlar** listesine `git push --force`, `rm -rf` veya `curl | sh` gibi satırlar yaz. Huddlemux kuralı kelime kelime karşılaştırır:

- Seçenekler satırın herhangi bir yerinde olabilir. `rm -rf` kuralı `rm -r -f`, `rm -fr` ve `rm --recursive --force` için de geçerlidir. `git push --force` kuralı `-f`, `--force-with-lease` ve `+dal` yazımlarını da durdurur.
- Program ile yapacağı iş arasında yalnızca seçenekler bulunabilir. `git push` kuralı `git -C klasör push` komutunu durdurur, `git stash push` komutunu durdurmaz. `make` gibi birkaç işi arka arkaya yapan programlarda `make deploy` kuralı `make clean deploy` için de geçerlidir.
- Büyük yazılan kısa seçenek küçüğünden ayrılır. `git branch -D` kuralı `git branch -d` komutuna izin verir.
- Boru işaretiyle yazılan kural, aynı boru hattındaki iki komutu arar. `curl | sh` kuralı `bash` için ve `sh -c "$(curl …)"` yazımında da geçerlidir.
- Kural yazıldığı biçimiyle bir metnin içinde geçerse komut yine durur. `git push --force` kuralı, commit mesajında aynen bu yazı bulunan komutu da durdurur.
- Tırnak, açıklama, yönlendirme, süslü parantez veya kısaltılmış seçenek kuralı atlatmaz. Bir komut kurallarla karşılaştırılamayacak kadar karışık yazılmışsa sana sorulur. İzinli komutlar listesi ve ACP ajanlarında tam yetki böyle bir komutu kendiliğinden onaylamaz.

Claude Code kuralları kendisi de uygular, bu yüzden tam yetkide de geçerlidir. Boru işaretli bir kural orada yalnızca izin sorulan komutlarda çalışır. Codex ve ACP ajanlarında yalnızca izin istedikleri komutlar durdurulur. Bu liste yanlışlıklara karşıdır. Değişken veya başka bir betik içine gizlenen komutu bulmaz.

### İzinli komutlar

Aynı sayfadaki **İzinli komutlar** listesine yazdığın komutlar Claude Code, Codex ve Antigravity’de sorulmadan çalışır. Kural komutun başıyla karşılaştırılır: `cargo test` kuralı `cargo test --lib` için de geçerlidir. Şu durumlarda izin yine sorulur:

- Satırda birden fazla komut varsa veya komut sohbetin klasöründen başka bir yerde çalışacaksa.
- Bir seçenek dosya yazıyor, veri gönderiyor, program başlatıyor ya da başka bir klasör, ayar dosyası veya sunucu gösteriyorsa. `cargo test --manifest-path başka/Cargo.toml` buna örnektir. Böyle bir satırı hep kullanıyorsan listeye tamamını yaz.

Engelli komutlar her zaman önce gelir.

## Kullanım ve kota

Rapor varsayılan olarak bilgisayarının saatiyle bugünü ve önceki altı takvim gününü kapsar. Oturum satırları her zaman tüm konuşmanın toplamını gösterir. Girdi önbellek okumalarını ve yazmalarını içerir. Alt ajan payı zaten toplama dahildir. Panelde B bin, Mn milyon, Mr milyar anlamına gelir. Tam sayılar için `huddlemux usage` veya `huddlemux show KİMLİK` kullan.

Codex'te yanıt başına `token_usage_record` tercih edilir. Bu kayıtlar yoksa eski `token_count` birikimli sayaçlarının farkı alınır. Claude mesajları ve kopyalanan alt ajan geçmişi mesaj kimliği üzerinden tekilleştirilir. Bunlar yerel kayıt toplamlarıdır. Fatura, ücret veya abonelik yüzdesi bu sayılardan hesaplanmaz.

**Ayrıntılar** panelinde kullanım dökümü bulunduğunda ana ajan ile alt ajanların payını ayrı görebilirsin. Örneğin ana ajan 100 ve alt ajan 40 token kullandıysa toplam 140’tır. Önbellekten okunan miktarı veya alt ajanların payını bu toplama yeniden ekleme. Tarama sınırı aşılırsa **Kısmi** uyarısı görünür. Bazı alt ajanların kullanımı eksik kalabilir. Sohbet asistan değiştirdiyse toplam hepsini sayar ve altında her asistanın kendi satırı durur; kaydı silinmiş bir asistanın bilinen son sayıları gösterilir. **Bağlam** ve **Kota** yalnızca şimdiki asistanındır.

Aynı paneldeki **En çok harcayan mesajlar** listesinde bir satıra basınca yazdığın metin açılır (en çok 8000 harf). Oradan **Mesaja git** ya da **Kopyala** seçebilirsin.

### Olağan dışı token tüketimi

Masaüstü, ana ajan ve her alt ajan için aynı turdaki ardışık kullanım ölçümlerini karşılaştırır. Önbellekten okunan girdi çıkarılır. Bir defalık büyük bir istek uyarı oluşturmaz. En az 10’ar saniye süren iki ardışık ölçüm aralığında şu eşiklerden biri aşılırsa uyarı görünür.

- Dakikada en az 120.000 token.
- Ajanın bu turda en az 60 saniyelik olağan kullanım ölçümü varsa, olağan hızının en az dört katı ve dakikada en az 30.000 token.

Uyarı pencere içi bildirimde, ana ajanın durum satırında veya ilgili alt ajanın satırı ile ayrıntılarında görünür. Aynı hızlanma boyunca tek bildirim gösterilir. Uyarı işi durdurmaz. Kullanım dökümü eksikse, sayaçlar geriye giderse veya ölçümler arasında 45 saniyeden uzun bir boşluk oluşursa yeni ölçümler beklenir. Toplam token sayısı ve hesap kotası ayrı göstergelerdir.

### Kota ölçümü ve alternatif asistan

Masaüstünde **Ayarlar → Genel → Bilgisayar → Kota yenileme** ile sorgu zamanını seç. **Sayfada** yalnızca Kullanım sayfasında, **Arka planda** açılışta da sorgular. **Elle** ek sorguları kapatır. **Yenile** hemen sorar. Terminalde aynı iş için `huddlemux usage --quota` veya sohbet içinde `/usage --quota` kullan. Codex, Claude Code ve [Antigravity CLI](https://antigravity.google/docs/cli/commands/usage/) bunun için bir anlığına açılır. Model mesajı gönderilmez, oturum saklanmaz ve hiçbir ayar dosyası değişmez. Son yanıtlar `~/.huddlemux/quota` klasöründe JSON olarak durur, bu yüzden program yeniden açıldığında hemen görünür. Bu dosyalarda yüzdeler, zamanlar ve plan adı bulunur, hesap bilgisi bulunmaz. SSH’ta seçilen makine ve proje görünür ve yalnızca **Yenile** ile sorulur. Salt okunur bağlantıda uzak taraftaki kayıtlı ölçümler kullanılır.

Masaüstünde mesaj kutusunun altındaki ve **Kullanım** sayfasındaki çubuklar kalan payı gösterir. **Ayarlar → Genel → Bildirimler → Kota uyarı eşiği** ile kullanılan pay %75, %85 veya %90’a ulaştığında uyarı alabilir ya da bunu kapatabilirsin. Varsayılan eşik %85’tir.

SSH’ta kota dolduğunda başka bir asistana geçmek istersen Huddlemux aynı uzak bilgisayarda kurulu ve güncel ölçümünde hakkı bulunan bir asistana öncelik verir. Kullanımı %99’a ulaşmış veya hakkı tükenmiş hesapları önermez. Uygun ölçüm yoksa **kota bilinmiyor** uyarısıyla bir alternatif sunabilir. Öneriyi seçmek mesaj göndermez. [Alıntıları ve bekleyen mesajları](#asistan-değişimi-ve-bekleyen-mesajlar) kontrol edip gönderimi kendin başlat.

Terminaldeki gösterge kullanılan payı yazar: %87 kullanımda %13 kalır. `/status` veya Bağlam satırı tam sayıyı ve ölçümün kaynağını gösterir. Bağlam, toplam token geçmişinden ayrıdır. Kapasite bilinmiyorsa yüzde hesaplanmaz. Çubuktaki çizgi, hakkını dönem boyunca eşit kullansaydın şimdi ne kadar kalacağını gösterir. Kullanım bu hızla dönem bitmeden tükenecekse sayfa yaklaşık süreyi yazar. Bütün saatler ve günler görüntüleyen bilgisayarın saatine göredir, yaz saati de hesaba katılır. Terminal kota saatlerinin yanına UTC farkını yazar. SSH ile bağlandığın bilgisayarın saat dilimi başkaysa günlük toplamları o bilgisayar kendi gününe göre sayar. Kısa dönem ve haftalık haklar, limit kimlikleri ve model grupları ayrı yorumlanır. Süresi geçen ölçüm yeni veri gelene kadar yenilenmiş sayılmaz. Bilgisayarda bulunmayan ve hiç ölçümü olmayan program gösterilmez. Hesap belirlenemeyen eski Claude ölçümü tek kayıt olarak gösterilir.

Claude kotası Claude Code’un kendisine sorulur. Durum satırı veya başka bir ayar gerekmez. Yüklü sürüm bunu bilmiyorsa Huddlemux söyler, `claude update` yeterlidir. Aktif sohbete kendiliğinden `/usage` gönderilmez.

Eski sürümlerde eklenen Claude durum satırını kullanıyorsan `~/.claude/settings.json` içindeki komutu kontrol et. Önceki uygulamanın yolunu yeni CLI yoluyla değiştirebilirsin. Entegrasyonu kaldırmak için yalnızca eski komutun başındaki `\"C:\\…\\ortak.exe\" claude-status --pass | ` bölümünü sil. Önceki ayarların yedeği aynı dizindeki `settings.ortak-backup.json` dosyasında bulunabilir. Diğer Claude ayarlarını da içerdiğinden bu dosyayı paylaşma.

Claude Code’u yalnızca terminalde kullanıyorsan ölçümler [durum satırından](https://code.claude.com/docs/en/statusline) da alınabilir. Bunun için kullanıcı ayarlarına şu alanı ekle.

```json
{
  "statusLine": {
    "type": "command",
    "command": "huddlemux claude-status"
  }
}
```

Mevcut bir durum çubuğunu korumak için komutunun önüne `huddlemux claude-status --pass | ` eklenebilir. Bu kip gelen veriyi sonraki komuta iletir. Huddlemux yalnızca kota yüzdelerini, sıfırlama ve kayıt zamanlarını kaydeder.

## Veri ve sınırlar

- Huddlemux’un doğrudan API sohbetleri `$HUDDLEMUX_HOME/sessions` altında tutulur. Varsayılan konum `~/.huddlemux/sessions`. Mesajlar, model, effort, dizin ve bildirilen tokenlar düz metin JSONL dosyalarına yazılır. Unix üzerinde yeni klasörler `0700`, dosyalar `0600` izniyle oluşturulur. Huddlemux API anahtarını dosyaya yazmaz. Mesajlarına gizli bilgi ekleme.
- API bağlantısında yalnızca tamamlanmış metin turları kaydedilir. Yeni isteğe son 32 turdan, yeni mesajla birlikte 96 KiB içine sığanlar eklenir. Yarım kalan veya kaydedilemeyen çağrılar yine de ücretlenebilir. Aynı API kaydına aynı anda tek Huddlemux süreci yazabilir.
- Bir kesintide son JSON nesnesi ve satır sonu yarım kalmışsa önceki doğrulanmış turlar açılabilir. Listeleme, okuma ve `--dry-run` kayıt dosyasını değiştirmez. Sonraki başarılı yanıtta Huddlemux, özgün dosyayı aynı dizinde `.interrupted` uzantısıyla korur ve tamamlanmış turları yeni yanıtla birlikte atomik olarak kaydeder. Yedek de özel mesajlarını içerir. Dosya sistemi yedek için sabit bağlantı oluşturamıyorsa işlem durur. Önceki satırlarda hata, asistan veya dizin uyuşmazlığı varsa kayıt otomatik onarılmaz.
- `$CODEX_HOME/sessions`, `$CODEX_HOME/session_index.jsonl` ve `$CLAUDE_CONFIG_DIR/projects` okunur. Varsayılan kökler `~/.codex` ve `~/.claude` dizinleridir.
- Alt ajanlar ayrı devam seçenekleri oluşturmaz. Mesajı, başlığı ve kullanım bilgisi olmayan boş kayıtlar gizlenir. Silinen, arşivlenen, yalnızca bulutta bulunan veya yerel JSONL dosyası bulunmayan konuşmalar listelenmez.
- İlk tarama arşiv boyutuna göre zaman alabilir. `$XDG_CACHE_HOME/huddlemux` veya `~/.cache/huddlemux` altında model, sayaç, zaman, kimlik özeti ve satır konumları saklanır. Açılış ekranı küçük bir `.preview` önbelleği kullanır. Konuşma paneli ve kullanım raporları tam kayıtları kullanır. Konuşma metinleri ve çalışma dizinleri dizine kopyalanmaz. Kalıcı tarama önbelleğini kapatmak için `HUDDLEMUX_NO_CACHE=1 huddlemux` kullan.
- İlgili JSONL satırları için 16 MiB sınırı vardır. Bozuk veya fazla büyük satırlar toplamı etkileyebilir. Yerel günlük biçimleri sürümlere göre değişebilir.

## Geliştirme

```sh
cargo fmt --all -- --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline
cargo build --release --locked --offline
```

Testler geçici klasörler, üretilmiş kayıtlar ve sahte asistan süreçleri kullanır. macOS üzerinde HTTP akışı yerel bir test sunucusuyla sınanır. Testler gerçek model çağrısı yapmaz.
