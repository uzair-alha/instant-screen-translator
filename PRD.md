# PRD: Instant Screen Translator (MVP v1.0)

## 1. Ringkasan & Tujuan
Membangun aplikasi desktop Windows yang **super ringan** untuk menerjemahkan teks di layar secara instan (khususnya saat bermain game dalam mode *Borderless Windowed* atau *Windowed*), dengan pengalaman secepat dan sebersih fitur *Translate* di Samsung Circle to Search.
- **Fokus MVP:** Mode **seret kotak (Region Select)** dengan satu *hotkey*, tampil sebagai *overlay* bersih di atas game, tanpa jendela aplikasi yang mengganggu.

## 2. Prinsip & Batasan Desain
- **Zero Clutter:** Tidak ada jendela utama di layar maupun di `Alt + Tab`. Aplikasi hanya hidup di **System Tray** (pojok kanan bawah taskbar).
- **Ringan & Hemat Baterai:** Saat *idle*, CPU ~0% (hanya menunggu *global hotkey* dari OS) dan target RAM di bawah ~50 MB.
- **Tidak Mengganggu Kontrol Game:** Overlay hasil terjemahan tidak mencuri fokus permanen dan bisa langsung ditutup dalam 1 aksi (`Esc` atau klik).
- **Batasan Windows Fullscreen:** Dirancang untuk **Borderless Windowed** / **Windowed**. Game dengan mode *Exclusive Fullscreen* berpotensi me-minimize game saat overlay muncul (pengguna akan diberi catatan/panduan singkat di pengaturan).

## 3. Spesifikasi Teknis
- **Platform:** Windows 10 / 11 (64-bit).
- **Tech Stack:** **Rust** (`windows` crate untuk Win32 API, Direct2D/DirectWrite, DXGI/GDI screen capture, dan `tray-icon` untuk System Tray) — native Windows, tajam di layar HiDPI (`PerMonitorV2`), sangat hemat RAM/CPU, dan terkompilasi menjadi satu file `.exe` tanpa runtime tambahan.
- **OCR Engine:** `Windows.Media.Ocr` (diakses langsung dari Rust melalui `windows::Media::Ocr`, bawaan Windows 10/11, offline, cepat, mendukung multi-bahasa sesuai *language pack* Windows).
- **Mesin Terjemahan:**
  - *Utama:* Online gratis (misalnya endpoint Google Translate via HTTP client ringan) untuk kecepatan dan akurasi istilah/bahasa gaul game.
  - *Fallback Offline:* Mesin terjemahan lokal ringan (hanya dimuat saat internet putus/timeout agar tidak memakan RAM saat normal).

### Alasan Pemilihan Rust (Perbandingan Tech Stack)

| Aspek | Rust (Win32 + Direct2D) *(Dipilih)* | C# (.NET / WPF) | Web-based (Electron / Tauri) |
| :--- | :--- | :--- | :--- |
| **RAM saat *Idle*** | **~3–10 MB** (tanpa VM/CLR) | ~30–50+ MB (butuh .NET CLR) | ~60–150+ MB (WebView2/Chromium) |
| **CPU saat *Idle*** | ~0% (native Win32 message loop) | ~0% | Rendah, namun ada overhead proses background |
| **Distribusi & Runtime** | **Single `.exe`** mandiri, tanpa install runtime | Butuh .NET Desktop Runtime di PC user (atau bundle besar) | Ukuran paket besar / bergantung WebView2 |
| **Kecepatan Startup & Overlay** | **Instan** (native compiled) | Cepat, ada sedikit warm-up JIT | Lebih lambat saat inisialisasi WebView |
| **Akses API Windows (`Windows.Media.Ocr`, Hotkey, DXGI)** | Langsung & resmi lewat `windows` crate | Langsung lewat WinRT/.NET | Harus lewat bridge Rust/Node |
| **Pembuatan UI/UX** | Lebih manual untuk UI kompleks, namun **sangat cukup** untuk MVP (hanya Tray + Kotak Drag + 1 Kartu Teks) | Sangat cepat via XAML (unggul jika UI punya banyak jendela kompleks) | Cepat via HTML/CSS, namun terlalu berat untuk overlay game |

**Kesimpulan:** Karena aplikasi ini menargetkan *zero clutter*, RAM < 50 MB, dan UI MVP yang minimalis (tanpa jendela pengaturan kompleks), **Rust** memberikan performa dan efisiensi terbaik tanpa kompromi pada akses fitur native Windows.

---

## 4. Fitur Utama MVP (v1.0)
1. **Global Hotkey:** Tombol pintas yang bisa dikustomisasi (default: `Alt + T`).
2. **Freeze & Region Select:** Saat hotkey ditekan, layar langsung dibekukan (*snapshot* instan) dengan lapisan gelap tipis (~25% opacity) dan kursor berubah jadi tanda `+` untuk menyeret kotak di area teks.
3. **OCR + Auto-Detect Bahasa → Bahasa Indonesia:** Membaca teks dari area kotak yang dipilih, lalu menerjemahkannya ke Bahasa Indonesia (atau bahasa target pilihan user).
4. **Floating Translation Card:** Kartu hasil terjemahan muncul tepat di dekat/di atas area kotak dengan latar gelap semi-transparan, sudut membulat, teks kontras tinggi, dan *word-wrap* otomatis.
5. **Quick Dismiss:** Tekan `Esc`, klik di luar kartu, atau tekan hotkey lagi untuk langsung menutup kartu dan kembali ke game.
6. **System Tray Menu:** Klik kanan ikon tray untuk:
   - Ubah bahasa sumber (Auto / Inggris / Jepang / Mandarin / Korea, dll.)
   - Ubah Hotkey
   - Toggle Mode Offline / Cek Status Koneksi
   - Keluar (*Exit*)

---

## 5. Detail Use Case

### UC-01: Aplikasi Berjalan Diam-diam di Background
- **Aktor:** Gamer
- **Alur:**
  1. User menyalakan laptop atau menjalankan aplikasi.
  2. Tidak ada jendela yang muncul; ikon kecil muncul di System Tray.
  3. User membuka game (mode *Borderless Windowed*). Aplikasi tetap tidur dengan CPU ~0%.

### UC-02: Terjemahan Cepat Saat Main Game (Happy Path)
- **Aktor:** Gamer
- **Prekondisi:** Game berjalan, muncul dialog atau deskripsi item berbahasa Inggris/asing.
- **Alur:**
  1. User menekan `Alt + T`.
  2. Layar langsung siap diseleksi (tampak sedikit redup dengan kursor `+`).
  3. User klik dan seret kotak mengelilingi kotak dialog game, lalu melepas klik.
  4. Sistem memotong gambar area kotak → menjalankan Windows OCR → mengirim teks ke penerjemah online.
  5. Dalam < 1,5 detik, kartu terjemahan Bahasa Indonesia muncul di dekat area kotak.
  6. User selesai membaca, menekan `Esc` (atau klik sekali).
  7. Kartu dan overlay langsung hilang; user langsung bisa menggerakkan karakter/mouse di game lagi.

### UC-03: Terjemahan Saat Internet Mati / Tidak Stabil (Offline Fallback)
- **Aktor:** Gamer
- **Alur:**
  1. User menekan `Alt + T` dan menyeret kotak di area teks.
  2. Permintaan ke penerjemah online gagal atau melewati batas waktu (misal > 2 detik).
  3. Sistem otomatis beralih ke **Fallback Offline Translator** tanpa menampilkan pop-up error yang mengganggu.
  4. Kartu terjemahan tetap muncul dengan label kecil `[Offline]` di pojok kartu.

### UC-04: Batal Seleksi / Teks Tidak Terdeteksi (Edge Case)
- **Skenario A (Batal):** User tidak sengaja menekan `Alt + T`. User cukup menekan `Esc` atau klik kanan → mode seleksi langsung batal tanpa efek apa-apa.
- **Skenario B (Kotak terlalu kecil / tidak ada teks):** User menyeret kotak di area gambar kosong. OCR tidak menemukan teks → muncul notifikasi singkat/tooltip kecil *"Teks tidak terbaca"* selama 1,5 detik lalu hilang otomatis.

### UC-05: Pengaturan Cepat via System Tray
- **Aktor:** Gamer
- **Alur:**
  1. User klik kanan ikon aplikasi di System Tray.
  2. User memilih bahasa sumber (misalnya dari *Inggris* ke *Jepang* karena ganti main game JRPG) atau mengganti hotkey.
  3. Pengaturan langsung tersimpan otomatis tanpa perlu tombol *Save* atau restart aplikasi.

---

## 6. Kriteria Keberhasilan MVP
- **Kecepatan:** Dari lepas klik kotak sampai teks terjemahan muncul maksimal **1–1,5 detik** (kondisi online normal).
- **Resource:** RAM saat *idle* < 50 MB, CPU saat *idle* ~0%.
- **Stabilitas:** Tidak membuat game *crash*, *lag*, atau nyangkut di *alt-tab* pada mode *Borderless Windowed*.

---

## 7. Roadmap Pengembangan (Setelah MVP Stabil)
- **V2.0 (Full-Screen Translate):** Tekan hotkey → seluruh teks di layar otomatis terdeteksi dan ditimpa terjemahan di posisinya masing-masing (persis tombol *Translate* di Circle to Search).
- **V3.0 (Live Region Translate):** Mengunci koordinat kotak terakhir; aplikasi memantau perubahan teks di kotak tersebut dan menerjemahkan ulang otomatis setiap dialog berganti.
