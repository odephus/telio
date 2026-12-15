# Telio

Windows için Rust tabanlı, üstte kalabilen bir Android durum widget’ı. Pil yüzdesini ve sıcaklığını, şarj durumunu ve kaynağını, pil tasarrufunu, zil modunu, Rahatsız Etmeyin durumunu ve medya, zil, bildirim ve alarm ses seviyelerini gösterir. Android’in kendi ses ayarlarını okur.

## Kurulum

1. `dist/Telio-Android.apk` dosyasını telefona kopyala, kur ve **Telio**’yu aç.
2. Windows’un **Bluetooth ve cihazlar** ayarlarından telefonunu eşleştir.
3. Telefonda **Bilgisayar seç** düğmesine bas, istenen **Yakındaki Cihazlar** iznini ver ve eşleştirdiğin Windows bilgisayarını seç. Ardından **Paylaşımı başlat** düğmesine bas.
4. Bilgisayarda `dist/Telio-1.3.2.exe` dosyasını aç. **Telefon seç** menüsünden telefonunu seç. Telio, son başarılı bağlantıyı sonraki açılışta yeniden dener.

Veri yaklaşık üç saniyede bir güncellenir. Bağlantı koparsa son ölçüm ve üzerinden geçen süre görünür. Telio yeniden bağlanmayı dener. Paylaşımı telefondaki **Paylaşımı durdur** düğmesinden veya Telio bildiriminden kapatabilirsin.

## Widget kullanımı

- `F3` tam görünüm ile mini mod arasında geçiş yapar. **Mini modda göster** menüsünden sıcaklık, zil modu, şarj kaynağı, ekran, ağ veya ses çıkışını seçebilirsin. `F2` üstte kalmayı değiştirir. `Enter` cihaz menüsünü açar.
- Başlıktaki küçültme ve **×** düğmeleri widget’ı tepsiye gönderir. Tepsi simgesi pil yüzdesini, şarjdayken de küçük bir şimşeği gösterir. Simgeye tıklayarak widget’ı geri açabilirsin. Bazı Windows kurulumlarında simge **Gizli simgeleri göster** alanındadır. Uygulamadan çıkmak için **Telio’dan çık** seçeneğini kullan.
- 1.3.3 deneme sürümü, sürüklediğin widget’ın yerini sonraki açılış için hatırlar. Menüdeki **Açılışta tepside başlat** seçeneğiyle Telio’yu widget kapalı olarak başlatabilirsin. Widget’ı tepsi simgesinden veya global kısayoldan geri açabilirsin.
- **Düşük pil uyarısı** için 1–99 arası özel bir yüzde girilebilir. Varsayılan %20’dir. **Şarj hedefi** 1–100 arasında seçilebilir ve bir şarj seansında bir kez bildirim verir. Alanı boş bırakarak ilgili bildirimi kapatabilirsin.
- **Son 1 saat** grafiğinde şarja takma, çıkarma ve bağlantı kesilmesi işaretlenir. Ölçümün üzerine geldiğinde saat ve yüzde görünür. Son gözlenen şarj seansının süresi ve başlangıç/bitiş yüzdesi altta gösterilir. Grafik geçmişi oturum boyunca bellekte tutulur.
- Global kısayol varsayılan olarak `Ctrl+Alt+T` ve menüden değiştirilebilir. Widget aynı ekrandaki tam ekran uygulamaların arkasına çekilir ve tam ekran kapanınca geri gelir. **Bağlantı teşhisi** eşleştirme, Bluetooth bağlantısı ve veri aşamalarını gösterir.
- **Dil / Language** menüsü Windows ve Android’de Türkçe, İngilizce veya sistem dilini seçer.
- Telefonu çaldırmak için Android’de **Bu bilgisayar telefonu çaldırabilsin** seçeneğini aç. Windows menüsünden **Telefonu çaldır** seçeneği, bağlı telefonda on saniyelik bir ses başlatır. Sesi telefondaki Telio’dan, Telio bildiriminden veya Windows’tan **Evet, buldum** ile durdurabilirsin. Sessiz mod ve Rahatsız Etmeyin durumu dikkate alınır.
- 1.4.0 deneme sürümünde pil kartı şarjın dolmasına kalan tahmini süreyi gösterir. Telio, Android’in tahminini kullanır. Telefon tahmin veremediğinde yeterli şarj ölçümü toplandıktan sonra süreyi hesaplar.
- Android Telio’da **Bu bilgisayar ses seviyelerini değiştirebilsin** seçeneğini aç. Windows Telio’da **Telefon sesi** menüsünden medya, zil, bildirim veya alarm seviyesini gir. Android, yüzdeyi cihazın ses kademesine yuvarlar ve Rahatsız Etmeyin kurallarını uygular.

### Bluetooth dosya aktarımı

1.4.0 deneme sürümünde Telio menüsünden **Bluetooth dosya aktarımı** ekranını aç. Bilgisayardan telefona göndermek için Windows ekranında **Dosya gönder** seçeneğini kullan ve telefondaki aktarımı onayla. Telefondan bilgisayara göndermek için önce Windows ekranında **Dosya al** seçeneğini aç. Ardından Android Telio’dan dosyayı seç, Android’in paylaşım ekranında **Bluetooth**’u seç ve eşleştirdiğin bilgisayarı belirt. İki yönde de sistemin yerleşik Bluetooth dosya aktarımı kullanılır.

## Uyumluluk

- Windows 10 (1703 veya üzeri) ya da Windows 11, x64 ve çalışır durumda bir Bluetooth Classic adaptörü.
- Android 6.0 veya üzeri ve Bluetooth Classic (RFCOMM). Telefon uygulaması Java ve Android’in yerleşik API’leriyle çalıştığından APK işlemci mimarisine bağlı değildir.
- Android ses seviyelerini, cihazın ses kademelerine göre yüzdeye çevirir. Android bazı cihazlarda zil ve bildirim kademelerini birlikte yönetir. Okunamayan değerler `—` olarak görünür.
- Önceki Android ve Windows sürümleri pil yüzdesi ve ses bilgilerini birbirinden okumaya devam eder. Sıcaklık ve şarj kaynağı için hem widget’ı hem APK’yı güncelle.
- Ekran ve ağ türü Android’in sistem durumundan okunur. Medya çıkışının seçili yolu Android 13 ve üzerinde raporlanır. Daha eski sürümler Bluetooth ses cihazı bağlantısını bildirebilir.
- Aksesuar listesi paylaşım için seçtiğin bilgisayarı içermez. Telio, Android’in bildirdiği aksesuar pil değerlerini ve uygun bağlı cihazlarda BLE Battery Service verisini okur. Pilini paylaşmayan aksesuarlar `—` ile görünür.
- Telefon, seçtiğin eşleştirilmiş bilgisayara verileri şifreli Bluetooth bağlantısıyla gönderir. Ekran kilitliyken veri iletiminin sürmesi için uygulama, bilgisayar bağlıyken telefonu kısmi uyanık tutar.

`Telio-1.3.2.exe --demo` örnek verilerle widget’ı açar.

## GitHub sürümleri

**GitHub güncellemeleri** menüsünde el ile kontrol edebilir, kararlı kanalı veya rolling deneme kanalını açabilirsin. Otomatik kontrol seçilen kanalda açılışta ve altı saatte bir çalışır. Yeni Windows paketi indirilir ve GitHub’ın SHA-256 değeriyle doğrulanır. Kurulum, yeniden başlatma onayıyla yapılır. Özel depoya erişim için Git for Windows’un mevcut GitHub oturumu kullanılır.

### Telefon güncellemeleri

Güncelleyiciyi içeren ilk APK’yı (1.3.0 veya üzeri) telefona bir kez elle kur. Windows’ta kararlı ya da rolling kanal açıkken Telio, kanaldaki en yeni imzalı APK’yı indirip doğrular. Daha eski Telio sürümünün çalıştığı eşleştirilmiş telefon bağlandığında APK şifreli Bluetooth bağlantısından aktarılır. Kanal kapalıysa **GitHub güncellemeleri → Telefon güncellemesi…** ile aktarımı elle başlatabilirsin.

Android, dosyanın SHA-256 değerini, paket adını, sürüm kodunu ve mevcut imzayı doğruladıktan sonra **Güncelle** bildirimini gösterir. Aynı düğme Android Telio içinde de bulunur. İlk kullanımda Android, Telio’dan uygulama kurmaya izin vermeni isteyebilir. Kurulum için ek onay gerektiğinde Android kendi kurulum ekranını açar.

GitHub Actions `v1.3.1` veya `v1.3.1-preview.1` biçimindeki etiketlerden Windows paketini üretir. Telefon güncellemesi için `AndroidManifest.xml` içindeki `versionName` değerini sürüm etiketiyle eşleştir, `versionCode` değerini artır, APK’yı aynı yerel anahtarla imzala ve GitHub sürümüne `Telio-Android.apk` adıyla ekle. APK ve Windows sürümleri bağımsız kontrol edilir. Android imza anahtarı, yerel paketler ve derleme çıktıları Git kapsamı dışındadır.

## Kaynaktan derleme

Windows için Rust MSVC araç zinciriyle `cargo build --release --locked` komutunu çalıştır. Çıktı `target/release/telio.exe` olur. `cargo test --locked` ile veri çerçevesi testlerini çalıştırabilirsin.

Android APK’sı için JDK ve Android SDK Platform ile Build Tools 35 veya üzeri gerekir. SDK ve JDK yollarını kendi kurulumuna göre ver.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\build-android.ps1 -Sdk 'E:\ANDROIDsdk' -Jdk 'E:\ANDROID\jbr'
```

APK `dist/Telio-Android.apk` konumuna yazılır. APK güncellemeleri için `.build/telio-signing.p12` dosyasını sakla. Android SDK kurulumu için [sdkmanager belgelerine](https://developer.android.com/tools/sdkmanager) bakabilirsin.
