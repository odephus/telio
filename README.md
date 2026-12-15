# Telio

Windows için Rust tabanlı, üstte kalabilen bir Android durum widget’ı. Pil yüzdesini ve sıcaklığını, şarj durumunu ve kaynağını, pil tasarrufunu, zil modunu, Rahatsız Etmeyin durumunu ve medya, zil, bildirim ve alarm ses seviyelerini gösterir. Android’in kendi ses ayarlarını okur.

## Kurulum

1. `dist/Telio-Android.apk` dosyasını telefona kopyala, kur ve **Telio**’yu aç.
2. Windows’un **Bluetooth ve cihazlar** ayarlarından telefonunu eşleştir.
3. Telefonda **Bilgisayar seç** düğmesine bas, istenen **Yakındaki Cihazlar** iznini ver ve eşleştirdiğin Windows bilgisayarını seç. Ardından **Paylaşımı başlat** düğmesine bas.
4. Bilgisayarda `dist/Telio-1.1.exe` dosyasını aç. **Telefon seç** menüsünden telefonunu seç.

Veri yaklaşık üç saniyede bir güncellenir. Bağlantı koparsa son ölçüm ve üzerinden geçen süre görünür. Telio yeniden bağlanmayı dener. Paylaşımı telefondaki **Paylaşımı durdur** düğmesinden veya Telio bildiriminden kapatabilirsin.

## Widget kullanımı

- Başlıktaki görünüm düğmesi veya `F3`, mini mod ile tam görünüm arasında geçiş yapar. `F2` üstte kalmayı açar veya kapatır. `Enter` cihaz menüsünü açar.
- **Tepsiye gizle** menüsü widget’ı saklar. Sistem tepsisindeki Telio simgesinin üzerine gelerek pil durumuna bakabilir, simgeye tıklayarak widget’ı açabilirsin. Simge, Windows’ta **Gizli simgeleri göster** alanında da görünebilir.
- Cihaz menüsündeki **Düşük pil uyarısı** varsayılan olarak %20’de Windows bildirimi gösterir. Eşiği değiştirebilir veya uyarıyı kapatabilirsin. Telefon şarjdan ayrılmışken uyarı verilir. Uyarının yeniden tetiklenmesi için pil, seçili eşiğin en az üç puan üzerine çıkmalıdır.
- **Son 1 saat** grafiği o oturumdaki pil ölçümlerini gösterir. Bağlantı kesintilerinde çizgi bölünür. Grafik ve ölçümler bellekte tutulur. Mini mod, üstte kalma ve uyarı eşiği Windows kullanıcı ayarlarına kaydedilir.

## Uyumluluk

- Windows 10 (1703 veya üzeri) ya da Windows 11, x64 ve çalışır durumda bir Bluetooth Classic adaptörü.
- Android 6.0 veya üzeri ve Bluetooth Classic (RFCOMM). Telefon uygulaması Java ve Android’in yerleşik API’leriyle çalıştığından APK işlemci mimarisine bağlı değildir.
- Android ses seviyelerini, cihazın ses kademelerine göre yüzdeye çevirir. Android bazı cihazlarda zil ve bildirim kademelerini birlikte yönetir. Okunamayan değerler `—` olarak görünür.
- Önceki Android ve Windows sürümleri pil yüzdesi ve ses bilgilerini birbirinden okumaya devam eder. Sıcaklık ve şarj kaynağı için hem widget’ı hem APK’yı güncelle.
- Telefon, seçtiğin eşleştirilmiş bilgisayara verileri şifreli Bluetooth bağlantısıyla gönderir. Ekran kilitliyken veri iletiminin sürmesi için uygulama, bilgisayar bağlıyken telefonu kısmi uyanık tutar.

`Telio-1.1.exe --demo` örnek verilerle widget’ı açar.

## Kaynaktan derleme

Windows için Rust MSVC araç zinciriyle `cargo build --release --locked` komutunu çalıştır. Çıktı `target/release/telio.exe` olur. `cargo test --locked` ile veri çerçevesi testlerini çalıştırabilirsin.

Android APK’sı için JDK ve Android SDK Platform ile Build Tools 35 veya üzeri gerekir. SDK ve JDK yollarını kendi kurulumuna göre ver.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\build-android.ps1 -Sdk 'E:\ANDROIDsdk' -Jdk 'E:\ANDROID\jbr'
```

APK `dist/Telio-Android.apk` konumuna yazılır. APK güncellemeleri için `.build/telio-signing.p12` dosyasını sakla. Android SDK kurulumu için [sdkmanager belgelerine](https://developer.android.com/tools/sdkmanager) bakabilirsin.
