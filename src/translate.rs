use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use crate::types::{
    InPlaceTranslation, OcrLine, SourceLanguage, TranslatedLine, TranslationResult,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const ONLINE_TIMEOUT: Duration = Duration::from_secs(5);
const TRANSLATE_ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";
const CONNECTIVITY_CHECK_URL: &str = "https://translate.googleapis.com/generate_204";
const GEMINI_MODELS: &[&str] = &[
    "gemini-2.5-flash",
    "gemini-2.5-flash-lite",
    "gemini-2.0-flash",
];

static HTTP_AGENT: OnceLock<ureq::Agent> = OnceLock::new();

/// Lazy-initialized offline dictionary. Remains `None` (0 heap bytes) until
/// offline mode is used or an online request fails/times out.
static OFFLINE_DICT: OnceLock<OfflineDictionary> = OnceLock::new();

/// Compact embedded phrase & word translation table (English/CJK -> Indonesian).
/// Stored in read-only `.rdata`; parsed into a HashMap only on first offline use.
const OFFLINE_PHRASES_EN_ID: &str = "\
press any key=tekan tombol apa saja
press start=tekan mulai
game over=permainan berakhir
new game=permainan baru
load game=muat permainan
save game=simpan permainan
continue=lanjutkan
are you sure=apakah kamu yakin
level up=naik level
quest completed=misi selesai
mission failed=misi gagal
mission accomplished=misi berhasil
you died=kamu mati
you win=kamu menang
you lose=kamu kalah
please wait=mohon tunggu
connection lost=koneksi terputus
server offline=server luring
not enough mana=mana tidak cukup
not enough gold=emas tidak cukup
not enough energy=energi tidak cukup
inventory full=inventaris penuh
item acquired=item diperoleh
critical hit=serangan kritis
headshot=tembakan kepala
first blood=darah pertama
double kill=bunuh ganda
respawn in=hidup kembali dalam
checkpoint reached=titik simpan tercapai
thank you=terima kasih
good luck=semoga berhasil
well done=kerja bagus
try again=coba lagi
main menu=menu utama
pause menu=menu jeda
audio settings=pengaturan suara
video settings=pengaturan tampilan
graphics settings=pengaturan grafis
control settings=pengaturan kontrol
key bindings=pengaturan tombol
full screen=layar penuh
borderless windowed=jendela tanpa bingkai
windowed mode=mode jendela
high score=skor tertinggi
hit points=poin nyawa
magic points=poin sihir
";

const OFFLINE_WORDS_EN_ID: &str = "\
the=
a=sebuah
an=sebuah
and=dan
or=atau
but=tetapi
if=jika
then=lalu
else=lainnya
to=ke
from=dari
in=di
on=pada
at=di
by=oleh
for=untuk
with=dengan
without=tanpa
of=dari
is=adalah
are=adalah
was=adalah
were=adalah
be=menjadi
have=memiliki
has=memiliki
had=memiliki
do=lakukan
does=melakukan
did=melakukan
not=tidak
no=tidak
yes=ya
ok=ok
okay=oke
cancel=batal
confirm=konfirmasi
accept=terima
decline=tolak
agree=setuju
close=tutup
open=buka
start=mulai
stop=berhenti
pause=jeda
resume=lanjutkan
restart=ulang
retry=coba lagi
quit=keluar
exit=keluar
back=kembali
next=berikutnya
previous=sebelumnya
skip=lewati
save=simpan
load=muat
delete=hapus
reset=atur ulang
settings=pengaturan
options=opsi
help=bantuan
tutorial=panduan
about=tentang
info=info
status=status
profile=profil
player=pemain
enemy=musuh
boss=bos
ally=sekutu
team=tim
party=grup
guild=serikat
friend=teman
chat=obrolan
message=pesan
quest=misi
mission=misi
objective=tujuan
reward=hadiah
bonus=bonus
exp=pengalaman
experience=pengalaman
level=level
rank=peringkat
score=skor
points=poin
gold=emas
coin=koin
coins=koin
money=uang
gem=permata
gems=permata
shop=toko
store=toko
buy=beli
sell=jual
trade=tukar
craft=buat
upgrade=tingkatkan
repair=perbaiki
equip=pasang
unequip=lepas
use=gunakan
drop=jatuhkan
pick=ambil
take=ambil
give=beri
find=temukan
search=cari
unlock=buka kunci
locked=terkunci
key=kunci
door=pintu
chest=peti
map=peta
world=dunia
area=area
zone=zona
stage=tahap
chapter=bab
day=hari
night=malam
time=waktu
timer=penghitung waktu
wait=tunggu
loading=memuat
ready=siap
complete=selesai
completed=selesai
failed=gagal
success=berhasil
victory=kemenangan
defeat=kekalahan
win=menang
lose=kalah
kill=bunuh
killed=terbunuh
die=mati
dead=mati
alive=hidup
revive=hidupkan
respawn=hidup kembali
heal=sembuhkan
health=kesehatan
hp=nyawa
mana=mana
mp=mana
stamina=stamina
energy=energi
shield=perisai
armor=pelindung
weapon=senjata
sword=pedang
bow=busur
gun=senjata api
staff=tongkat
ring=cincin
potion=ramuan
food=makanan
item=item
items=item
inventory=inventaris
bag=tas
equipment=perlengkapan
skill=keahlian
skills=keahlian
magic=sihir
spell=mantra
attack=serang
damage=kerusakan
defense=pertahanan
speed=kecepatan
power=kekuatan
strength=kekuatan
agility=kelincahan
intelligence=kecerdasan
luck=keberuntungan
critical=kritis
fire=api
ice=es
water=air
wind=angin
earth=tanah
lightning=petir
dark=gelap
light=cahaya
poison=racun
stun=pingsan
burn=bakar
freeze=beku
slow=lambat
fast=cepat
high=tinggi
low=rendah
new=baru
old=lama
all=semua
none=tidak ada
empty=kosong
full=penuh
more=lebih
less=kurang
left=kiri
right=kanan
up=atas
down=bawah
here=di sini
there=di sana
now=sekarang
later=nanti
today=hari ini
warning=peringatan
error=kesalahan
danger=bahaya
safe=aman
you=kamu
your=milikmu
i=saya
my=milikku
we=kita
our=milik kita
they=mereka
he=dia
she=dia
it=itu
this=ini
that=itu
what=apa
where=di mana
when=kapan
who=siapa
why=mengapa
how=bagaimana
can=bisa
cannot=tidak bisa
will=akan
must=harus
need=butuh
want=ingin
get=dapatkan
go=pergi
come=datang
see=lihat
look=lihat
talk=bicara
speak=bicara
read=baca
idk=aku tidak tahu
idc=aku tidak peduli
imo=menurutku
imho=menurutku
tbh=sejujurnya
ngl=jujur saja
brb=segera kembali
gtg=harus pergi
omw=sedang di jalan
nvm=lupakan saja
btw=ngomong-ngomong
jk=bercanda
lmk=kabari aku
ttyl=bicara lagi nanti
hmu=hubungi aku
wyd=lagi apa
hbu=kalau kamu
gg=permainan bagus
ez=mudah
hi=hai
yo=hei
sup=apa kabar
wassup=apa kabar
nah=tidak
hella=sangat
bruh=bro
sus=mencurigakan
deadass=serius
gonna=akan
wanna=ingin
gotta=harus
pls=tolong
cuz=karena
prolly=mungkin
omg=ya tuhan
wth=apa-apaan
lol=haha
cya=sampai jumpa
nm=tidak banyak
damn=wah
facts=setuju
";

const OFFLINE_CJK_ID: &str = "\
はい=Ya
いいえ=Tidak
セーブ=Simpan
ロード=Muat
設定=Pengaturan
終了=Keluar
開始=Mulai
確認=Konfirmasi
キャンセル=Batal
攻撃=Serangan
防御=Pertahanan
体力=Kesehatan
魔法=Sihir
アイテム=Item
武器=Senjata
防具=Pelindung
レベル=Level
経験値=Pengalaman
続ける=Lanjutkan
戻る=Kembali
保存=Simpan
加载=Muat
继续=Lanjutkan
设置=Pengaturan
退出=Keluar
确认=Konfirmasi
取消=Batal
开始=Mulai
攻击=Serang
防御=Pertahanan
生命=Nyawa
道具=Item
武器=Senjata
시작=Mulai
설정=Pengaturan
종료=Keluar
확인=Konfirmasi
취소=Batal
저장=Simpan
불러오기=Muat
계속=Lanjutkan
공격=Serang
방어=Pertahanan
체력=Kesehatan
마법=Sihir
아이템=Item
";

struct OfflineDictionary {
    phrases: HashMap<&'static str, &'static str>,
    words: HashMap<&'static str, &'static str>,
    cjk: Vec<(&'static str, &'static str)>,
}

impl OfflineDictionary {
    fn build() -> Self {
        let mut phrases = HashMap::new();
        for line in OFFLINE_PHRASES_EN_ID.lines() {
            if let Some((k, v)) = line.split_once('=') {
                phrases.insert(k.trim(), v.trim());
            }
        }

        let mut words = HashMap::new();
        for line in OFFLINE_WORDS_EN_ID.lines() {
            if let Some((k, v)) = line.split_once('=') {
                words.insert(k.trim(), v.trim());
            }
        }

        let mut cjk = Vec::new();
        for line in OFFLINE_CJK_ID.lines() {
            if let Some((k, v)) = line.split_once('=') {
                cjk.push((k.trim(), v.trim()));
            }
        }
        // Sort longest CJK keys first for greedy matching.
        cjk.sort_by(|a, b| b.0.len().cmp(&a.0.len()));

        Self {
            phrases,
            words,
            cjk,
        }
    }

    fn translate_line(&self, line: &str) -> String {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return String::new();
        }

        let lower = trimmed.to_lowercase();
        let stripped = lower.trim_end_matches(|c: char| matches!(c, '.' | '!' | '?' | ':'));
        if let Some(&translated) = self.phrases.get(lower.as_str()) {
            return capitalize_first(translated);
        }
        if let Some(&translated) = self.phrases.get(stripped) {
            let suffix = &trimmed[stripped.len()..];
            return format!("{}{}", capitalize_first(translated), suffix);
        }

        // Check CJK terms if the line contains non-ASCII characters.
        if !trimmed.is_ascii() {
            let mut out = trimmed.to_string();
            let mut matched_any = false;
            for &(src, dst) in &self.cjk {
                if out.contains(src) {
                    out = out.replace(src, &format!(" {dst} "));
                    matched_any = true;
                }
            }
            if matched_any {
                return collapse_spaces(&out);
            }
        }

        // Phrase + word-by-word replacement for Latin text.
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        let mut out_parts: Vec<String> = Vec::with_capacity(tokens.len());
        let mut i = 0;
        while i < tokens.len() {
            // Try 3-word and 2-word phrase matches before single-word lookup.
            let mut matched_phrase = false;
            for span in [3usize, 2] {
                if i + span <= tokens.len() {
                    let candidate = tokens[i..i + span]
                        .iter()
                        .map(|t| t.trim_matches(|c: char| !c.is_alphanumeric()))
                        .collect::<Vec<_>>()
                        .join(" ")
                        .to_lowercase();
                    if let Some(&translated) = self.phrases.get(candidate.as_str()) {
                        let trailing_punct: String = tokens[i + span - 1]
                            .chars()
                            .rev()
                            .take_while(|c| !c.is_alphanumeric())
                            .collect::<String>()
                            .chars()
                            .rev()
                            .collect();
                        out_parts.push(format!("{translated}{trailing_punct}"));
                        i += span;
                        matched_phrase = true;
                        break;
                    }
                }
            }
            if matched_phrase {
                continue;
            }

            let tok = tokens[i];
            let (prefix, core, suffix) = split_token_punctuation(tok);
            let lower_core = core.to_lowercase();
            if let Some(&translated) = self.words.get(lower_core.as_str()) {
                if !translated.is_empty() {
                    out_parts.push(format!("{prefix}{translated}{suffix}"));
                }
            } else {
                out_parts.push(tok.to_string());
            }
            i += 1;
        }

        let joined = out_parts.join(" ");
        if joined.is_empty() {
            trimmed.to_string()
        } else {
            capitalize_first(&joined)
        }
    }
}

/// Cleans multi-line OCR output from game dialog boxes:
/// - Normalizes `\r\n` / `\r` to `\n`
/// - Collapses redundant spaces/tabs
/// - Joins wrapped lines within the same paragraph while preserving blank-line paragraph breaks.
pub fn clean_ocr_text(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current_para: Vec<String> = Vec::new();

    for line in normalized.lines() {
        let cleaned_line = collapse_spaces(line.trim());
        if cleaned_line.is_empty() {
            if !current_para.is_empty() {
                paragraphs.push(join_wrapped_lines(&current_para));
                current_para.clear();
            }
        } else {
            current_para.push(cleaned_line);
        }
    }
    if !current_para.is_empty() {
        paragraphs.push(join_wrapped_lines(&current_para));
    }

    paragraphs.join("\n")
}

fn join_wrapped_lines(lines: &[String]) -> String {
    let mut out = String::new();
    for line in lines {
        if out.is_empty() {
            out.push_str(line);
        } else if out.ends_with('-') && line.chars().next().is_some_and(|c| c.is_alphabetic()) {
            // Rejoin hyphenated word wrap (e.g. "inven-\ntory" -> "inventory").
            out.pop();
            out.push_str(line);
        } else {
            out.push(' ');
            out.push_str(line);
        }
    }
    out
}

fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for ch in s.chars() {
        if ch == ' ' || ch == '\t' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

fn split_token_punctuation(tok: &str) -> (&str, &str, &str) {
    let start = tok
        .char_indices()
        .find(|&(_, c)| c.is_alphanumeric())
        .map(|(idx, _)| idx)
        .unwrap_or(tok.len());
    let end = tok
        .char_indices()
        .rev()
        .find(|&(_, c)| c.is_alphanumeric())
        .map(|(idx, c)| idx + c.len_utf8())
        .unwrap_or(start);

    if start >= end {
        ("", tok, "")
    } else {
        (&tok[..start], &tok[start..end], &tok[end..])
    }
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Translates `text` using explicit BCP-47/Google Translate language codes (e.g. `"id"`, `"en"`).
pub fn translate_by_codes(
    text: &str,
    source_code: &str,
    target_code: &str,
    force_offline: bool,
    gemini_api_key: Option<&str>,
) -> Result<TranslationResult, String> {
    translate_by_codes_with_endpoint(
        TRANSLATE_ENDPOINT,
        text,
        source_code,
        target_code,
        force_offline,
        gemini_api_key,
    )
}

fn is_en_slang_code(code: &str) -> bool {
    matches!(
        code.trim().to_ascii_lowercase().as_str(),
        "en-slang" | "en-s"
    )
}

fn normalize_target_code(code: &str) -> &str {
    if is_en_slang_code(code) {
        "en"
    } else {
        code
    }
}

fn replace_phrases_ci(text: &str, rules: &[(&str, &str)], standalone_no_slang: bool) -> String {
    fn is_word_char(c: char) -> bool {
        c.is_alphanumeric() || c == '_' || c == '\''
    }

    fn capitalize_first(s: &str) -> String {
        let mut chars = s.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    }

    let mut out_lines = Vec::new();
    for line in text.split('\n') {
        let line_ends_with_question = line.trim_end().ends_with('?');
        let mut out = String::with_capacity(line.len());
        let mut i = 0usize;
        while i < line.len() {
            let prev_is_word = line[..i].chars().next_back().is_some_and(is_word_char);
            let mut matched = false;

            if !prev_is_word {
                let rest = &line[i..];
                for &(pat, rep) in rules {
                    if rest.len() >= pat.len() && rest.is_char_boundary(pat.len()) {
                        let candidate = &rest[..pat.len()];
                        if candidate.eq_ignore_ascii_case(pat) {
                            let after = rest[pat.len()..].chars().next();
                            let next_is_word = after.is_some_and(is_word_char);
                            if !next_is_word {
                                if standalone_no_slang
                                    && pat == "no"
                                    && !matches!(after, None | Some(',' | '!' | '.'))
                                {
                                    continue;
                                }
                                if standalone_no_slang && pat == "what a" && line_ends_with_question
                                {
                                    continue;
                                }
                                let starts_upper = candidate
                                    .chars()
                                    .next()
                                    .is_some_and(|c| c.is_uppercase())
                                    && !(standalone_no_slang && pat.starts_with("I ") && i > 0);
                                if starts_upper {
                                    out.push_str(&capitalize_first(rep));
                                } else {
                                    out.push_str(rep);
                                }
                                i += pat.len();
                                matched = true;
                                break;
                            }
                        }
                    }
                }
            }

            if !matched {
                if let Some(ch) = line[i..].chars().next() {
                    out.push(ch);
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
        }
        out_lines.push(out);
    }
    out_lines.join("\n")
}

/// Normalizes English slang & chat abbreviations into standard English before translation.
pub fn normalize_english_slang_to_standard(text: &str) -> String {
    const SLANG_TO_STANDARD: &[(&str, &str)] = &[
        ("hits different", "feels special"),
        ("not gonna lie", "not going to lie"),
        ("to be honest", "honestly"),
        ("for real", "really"),
        ("no cap", "seriously"),
        ("on god", "I swear"),
        ("my bad", "my fault"),
        ("clutched", "succeeded under pressure"),
        ("ghosting", "ignoring"),
        ("ghosted", "ignored"),
        ("highkey", "very"),
        ("deadass", "seriously"),
        ("lowkey", "somewhat"),
        ("bussin", "delicious"),
        ("cringe", "awkward"),
        ("finna", "going to"),
        ("gonna", "going to"),
        ("wanna", "want to"),
        ("gotta", "have to"),
        ("kinda", "kind of"),
        ("sorta", "sort of"),
        ("ain't", "is not"),
        ("y'all", "you all"),
        ("hella", "very"),
        ("salty", "bitter"),
        ("based", "admirable"),
        ("legit", "genuine"),
        ("wassup", "what is up"),
        ("frfr", "really"),
        ("bruh", "bro"),
        ("rizz", "charisma"),
        ("simp", "obsessed fan"),
        ("fomo", "fear of missing out"),
        ("tysm", "thank you so much"),
        ("imho", "in my humble opinion"),
        ("ttyl", "talk to you later"),
        ("istg", "I swear to god"),
        ("glhf", "good luck have fun"),
        ("prolly", "probably"),
        ("facts", "I agree"),
        ("dope", "cool"),
        ("fire", "awesome"),
        ("sick", "cool"),
        ("wild", "crazy"),
        ("slay", "do great"),
        ("flex", "show off"),
        ("goat", "greatest of all time"),
        ("damn", "wow"),
        ("ngl", "not going to lie"),
        ("tbh", "to be honest"),
        ("idk", "I do not know"),
        ("idc", "I do not care"),
        ("imo", "in my opinion"),
        ("smh", "shaking my head"),
        ("irl", "in real life"),
        ("brb", "be right back"),
        ("gtg", "got to go"),
        ("g2g", "got to go"),
        ("omw", "on my way"),
        ("nvm", "never mind"),
        ("btw", "by the way"),
        ("fyi", "for your information"),
        ("lmk", "let me know"),
        ("hmu", "contact me"),
        ("wyd", "what are you doing"),
        ("hbu", "how about you"),
        ("afk", "away from keyboard"),
        ("pls", "please"),
        ("cuz", "because"),
        ("omg", "oh my god"),
        ("wth", "what the heck"),
        ("lol", "laughing out loud"),
        ("cya", "see you later"),
        ("nm", "nothing much"),
        ("nah", "no"),
        ("cap", "lie"),
        ("ong", "I swear"),
        ("bet", "okay"),
        ("sus", "suspicious"),
        ("mid", "mediocre"),
        ("lit", "amazing"),
        ("fam", "friend"),
        ("sup", "what is up"),
        ("wsg", "what is good"),
        ("dm", "direct message"),
        ("rn", "right now"),
        ("af", "very"),
        ("fr", "for real"),
        ("ty", "thank you"),
        ("yw", "you are welcome"),
        ("np", "no problem"),
        ("jk", "just kidding"),
        ("gg", "good game"),
        ("wp", "well played"),
        ("op", "overpowered"),
        ("ez", "easy"),
        ("ah", "oh"),
        ("hi", "hello"),
        ("yo", "hey"),
    ];
    replace_phrases_ci(text, SLANG_TO_STANDARD, false)
}

/// Stylizes standard English output into casual English slang when target is `EnglishSlang`.
pub fn stylize_english_to_slang(text: &str) -> String {
    const STANDARD_TO_SLANG: &[(&str, &str)] = &[
        ("in my humble opinion", "imho"),
        ("thank you so much", "tysm"),
        ("not going to lie", "ngl"),
        ("talk to you later", "ttyl"),
        ("what are you doing", "wyd"),
        ("for your information", "fyi"),
        ("laughing out loud", "lol"),
        ("oh my goodness", "omg"),
        ("you are welcome", "yw"),
        ("you're welcome", "yw"),
        ("see you later", "cya"),
        ("what the heck", "wth"),
        ("I do not know", "idk"),
        ("I don't know", "idk"),
        ("I do not care", "idc"),
        ("I don't care", "idc"),
        ("in my opinion", "imo"),
        ("to be honest", "tbh"),
        ("how about you", "hbu"),
        ("be right back", "brb"),
        ("nothing much", "nm"),
        ("in real life", "irl"),
        ("let me know", "lmk"),
        ("that is so", "that's hella"),
        ("that's so", "that's hella"),
        ("what is up", "sup"),
        ("what's up", "sup"),
        ("oh my god", "omg"),
        ("hit me up", "hmu"),
        ("thank you", "ty"),
        ("got to go", "gtg"),
        ("on my way", "omw"),
        ("never mind", "nvm"),
        ("no problem", "np"),
        ("by the way", "btw"),
        ("just kidding", "jk"),
        ("right now", "rn"),
        ("for real", "fr"),
        ("going to", "gonna"),
        ("want to", "wanna"),
        ("got to", "gotta"),
        ("kind of", "kinda"),
        ("sort of", "sorta"),
        ("you all", "y'all"),
        ("my fault", "my bad"),
        ("good job", "gg"),
        ("all right", "bet"),
        ("see you", "cya"),
        ("I agree", "facts"),
        ("what a", "that's one hell of a"),
        ("incredibly", "mad"),
        ("extremely", "stupid"),
        ("probably", "prolly"),
        ("because", "cuz"),
        ("brother", "bro"),
        ("alright", "bet"),
        ("awesome", "fire"),
        ("amazing", "fire"),
        ("friend", "fam"),
        ("please", "pls"),
        ("really", "fr"),
        ("insane", "wild"),
        ("crazy", "wild"),
        ("sorry", "my bad"),
        ("hello", "hi"),
        ("cool", "dope"),
        ("okay", "bet"),
        ("very", "hella"),
        ("wow", "damn"),
        ("no", "nah"),
    ];
    replace_phrases_ci(text, STANDARD_TO_SLANG, true)
}

fn source_language_from_code(code: &str) -> SourceLanguage {
    match code.trim().to_ascii_lowercase().as_str() {
        "en" => SourceLanguage::English,
        "en-slang" | "en-s" => SourceLanguage::EnglishSlang,
        "ja" => SourceLanguage::Japanese,
        "zh-cn" | "zh" => SourceLanguage::ChineseSimplified,
        "ko" => SourceLanguage::Korean,
        "ar" | "ar-sa" => SourceLanguage::Arabic,
        _ => SourceLanguage::Auto,
    }
}

fn translate_by_codes_with_endpoint(
    endpoint: &str,
    text: &str,
    source_code: &str,
    target_code: &str,
    force_offline: bool,
    gemini_api_key: Option<&str>,
) -> Result<TranslationResult, String> {
    let trimmed = text.trim().to_string();
    let src = if source_code.trim().is_empty() {
        "auto"
    } else {
        source_code.trim()
    };
    let target = if target_code.trim().is_empty() {
        "en"
    } else {
        target_code.trim()
    };

    if trimmed.is_empty() {
        return Ok(TranslationResult {
            original_text: String::new(),
            translated_text: String::new(),
            romanization: None,
            source_language: None,
            target_language: target.to_string(),
            is_offline: force_offline,
        });
    }

    let src_is_slang = is_en_slang_code(src);
    let dst_is_slang = is_en_slang_code(target);

    if !force_offline && (src_is_slang || dst_is_slang) {
        if let Some(key) = gemini_api_key.map(str::trim).filter(|k| !k.is_empty()) {
            match gemini_translate_en_slang(&trimmed, src, target, key) {
                Ok(translated_text) => {
                    return Ok(TranslationResult {
                        original_text: trimmed,
                        translated_text,
                        romanization: None,
                        source_language: None,
                        target_language: target.to_string(),
                        is_offline: false,
                    });
                }
                Err(err) => {
                    #[cfg(not(test))]
                    crate::config::append_log("GEMINI", &err);
                    #[cfg(test)]
                    let _ = err;
                }
            }
        }
    }

    let effective_input = if src_is_slang {
        normalize_english_slang_to_standard(&trimmed)
    } else {
        trimmed.clone()
    };
    let api_src = if src_is_slang { "en" } else { src };
    let api_target = normalize_target_code(target);

    if !force_offline {
        match translate_online(endpoint, &effective_input, api_src, api_target) {
            Ok((mut translated_text, detected_lang, romanization)) => {
                if dst_is_slang {
                    translated_text = stylize_english_to_slang(&translated_text);
                }
                return Ok(TranslationResult {
                    original_text: trimmed,
                    translated_text,
                    romanization,
                    source_language: detected_lang,
                    target_language: target.to_string(),
                    is_offline: false,
                });
            }
            Err(err) => {
                #[cfg(not(test))]
                crate::config::append_log("TRANSLATE_ONLINE", &err);
                #[cfg(test)]
                let _ = err;
            }
        }
    }

    let mut res = translate_offline(&effective_input, source_language_from_code(src), target);
    res.original_text = trimmed;
    if dst_is_slang {
        res.translated_text = stylize_english_to_slang(&res.translated_text);
    }
    Ok(res)
}

/// Translates `text` from `source_lang` to `target_lang` (defaults to `"id"` if empty).
/// Uses the online Google Translate endpoint with a strict 2-second timeout unless
/// `force_offline` is true. Automatically falls back to the lazy-loaded offline
/// dictionary on network failure or timeout.
pub fn translate(
    text: &str,
    source_lang: SourceLanguage,
    target_lang: &str,
    force_offline: bool,
) -> Result<TranslationResult, String> {
    translate_with_endpoint(
        TRANSLATE_ENDPOINT,
        text,
        source_lang,
        target_lang,
        force_offline,
    )
}

fn translate_with_endpoint(
    endpoint: &str,
    text: &str,
    source_lang: SourceLanguage,
    target_lang: &str,
    force_offline: bool,
) -> Result<TranslationResult, String> {
    let cleaned = clean_ocr_text(text);
    let target = if target_lang.trim().is_empty() {
        "id"
    } else {
        target_lang.trim()
    };

    if cleaned.is_empty() {
        return Ok(TranslationResult {
            original_text: String::new(),
            translated_text: String::new(),
            romanization: None,
            source_language: None,
            target_language: target.to_string(),
            is_offline: force_offline,
        });
    }

    let effective_input = if source_lang == SourceLanguage::EnglishSlang {
        normalize_english_slang_to_standard(&cleaned)
    } else {
        cleaned.clone()
    };
    let dst_is_slang = is_en_slang_code(target);
    let api_target = normalize_target_code(target);

    if !force_offline {
        match translate_online(
            endpoint,
            &effective_input,
            source_lang.as_translate_code(),
            api_target,
        ) {
            Ok((mut translated_text, detected_lang, romanization)) => {
                if dst_is_slang {
                    translated_text = stylize_english_to_slang(&translated_text);
                }
                return Ok(TranslationResult {
                    original_text: cleaned,
                    translated_text,
                    romanization,
                    source_language: detected_lang,
                    target_language: target.to_string(),
                    is_offline: false,
                });
            }
            Err(err) => {
                #[cfg(not(test))]
                crate::config::append_log("TRANSLATE_ONLINE", &err);
                #[cfg(test)]
                let _ = err;
            }
        }
    }

    let mut res = translate_offline(&effective_input, source_lang, target);
    res.original_text = cleaned;
    if dst_is_slang {
        res.translated_text = stylize_english_to_slang(&res.translated_text);
    }
    Ok(res)
}

/// Translates `lines` in full sentence context (joining wrapped lines into coherent
/// sentences before translating, then splitting the translated text back across each
/// line's bounding box). Uses online Google Translate (2s timeout) with automatic
/// lazy-loaded offline fallback.
pub fn translate_lines_in_context(
    lines: &[(OcrLine, u32, u32)],
    source_lang: SourceLanguage,
    target_lang: &str,
    force_offline: bool,
    gemini_api_key: Option<&str>,
) -> Result<InPlaceTranslation, String> {
    let target = if target_lang.trim().is_empty() {
        "id"
    } else {
        target_lang.trim()
    };

    if lines.is_empty() {
        return Ok(InPlaceTranslation {
            lines: Vec::new(),
            full_original: String::new(),
            full_translated: String::new(),
            source_language: None,
            target_language: target.to_string(),
            is_offline: force_offline,
        });
    }

    // Group wrapped lines into coherent sentence blocks so the translator gets full context.
    let mut blocks: Vec<(Vec<usize>, String)> = Vec::new();
    let mut current_indices: Vec<usize> = Vec::new();
    let mut current_texts: Vec<String> = Vec::new();

    for (idx, (ocr_line, _, _)) in lines.iter().enumerate() {
        let cleaned = collapse_spaces(ocr_line.text.trim());
        if cleaned.is_empty() {
            continue;
        }
        let ends_sentence = ends_with_sentence_punct(&cleaned);
        current_indices.push(idx);
        current_texts.push(cleaned);

        if ends_sentence {
            let block_text = join_wrapped_lines(&current_texts);
            blocks.push((std::mem::take(&mut current_indices), block_text));
            current_texts.clear();
        }
    }
    if !current_indices.is_empty() {
        let block_text = join_wrapped_lines(&current_texts);
        blocks.push((current_indices, block_text));
    }

    if blocks.is_empty() {
        return Ok(InPlaceTranslation {
            lines: Vec::new(),
            full_original: String::new(),
            full_translated: String::new(),
            source_language: None,
            target_language: target.to_string(),
            is_offline: force_offline,
        });
    }

    let full_original = blocks
        .iter()
        .map(|(_, t)| t.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let translation = translate_raw_preserving_newlines(
        TRANSLATE_ENDPOINT,
        &full_original,
        source_lang,
        target,
        force_offline,
        gemini_api_key,
    )?;

    let mut per_line_translated = vec![String::new(); lines.len()];
    let translated_blocks: Vec<&str> = translation
        .translated_text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();

    if translated_blocks.len() == blocks.len() {
        for ((indices, _), block_trans) in blocks.iter().zip(translated_blocks.iter()) {
            let weights: Vec<usize> = indices
                .iter()
                .map(|&i| lines[i].0.text.trim().chars().count().max(1))
                .collect();
            let parts = distribute_text_proportionally(block_trans, &weights);
            for (&line_idx, part) in indices.iter().zip(parts.into_iter()) {
                per_line_translated[line_idx] = part;
            }
        }
    } else {
        // Fallback if the translator merged/split newlines differently.
        let non_empty_indices: Vec<usize> = blocks
            .iter()
            .flat_map(|(indices, _)| indices.iter().copied())
            .collect();
        let weights: Vec<usize> = non_empty_indices
            .iter()
            .map(|&i| lines[i].0.text.trim().chars().count().max(1))
            .collect();
        let flat_trans = collapse_spaces(&translation.translated_text.replace('\n', " "));
        let parts = distribute_text_proportionally(&flat_trans, &weights);
        for (&line_idx, part) in non_empty_indices.iter().zip(parts.into_iter()) {
            per_line_translated[line_idx] = part;
        }
    }

    let translated_lines = lines
        .iter()
        .enumerate()
        .map(|(idx, (ocr_line, bg_color, fg_color))| TranslatedLine {
            original: ocr_line.text.clone(),
            translated: per_line_translated[idx].clone(),
            rect: ocr_line.rect,
            bg_color: *bg_color,
            fg_color: *fg_color,
        })
        .collect();

    Ok(InPlaceTranslation {
        lines: translated_lines,
        full_original,
        full_translated: translation.translated_text,
        source_language: translation.source_language,
        target_language: translation.target_language,
        is_offline: translation.is_offline,
    })
}

fn translate_raw_preserving_newlines(
    endpoint: &str,
    text: &str,
    source_lang: SourceLanguage,
    target: &str,
    force_offline: bool,
    gemini_api_key: Option<&str>,
) -> Result<TranslationResult, String> {
    let src_is_slang = source_lang == SourceLanguage::EnglishSlang;
    let dst_is_slang = is_en_slang_code(target);

    if !force_offline && (src_is_slang || dst_is_slang) {
        if let Some(key) = gemini_api_key.map(str::trim).filter(|k| !k.is_empty()) {
            match gemini_translate_en_slang(text, source_lang.as_translate_code(), target, key) {
                Ok(translated_text) => {
                    return Ok(TranslationResult {
                        original_text: text.to_string(),
                        translated_text,
                        romanization: None,
                        source_language: None,
                        target_language: target.to_string(),
                        is_offline: false,
                    });
                }
                Err(err) => {
                    #[cfg(not(test))]
                    crate::config::append_log("GEMINI", &err);
                    #[cfg(test)]
                    let _ = err;
                }
            }
        }
    }

    let effective_input = if src_is_slang {
        normalize_english_slang_to_standard(text)
    } else {
        text.to_string()
    };
    let api_target = normalize_target_code(target);

    if !force_offline {
        match translate_online(
            endpoint,
            &effective_input,
            source_lang.as_translate_code(),
            api_target,
        ) {
            Ok((mut translated_text, detected_lang, romanization)) => {
                if dst_is_slang {
                    translated_text = stylize_english_to_slang(&translated_text);
                }
                return Ok(TranslationResult {
                    original_text: text.to_string(),
                    translated_text,
                    romanization,
                    source_language: detected_lang,
                    target_language: target.to_string(),
                    is_offline: false,
                });
            }
            Err(err) => {
                #[cfg(not(test))]
                crate::config::append_log("TRANSLATE_ONLINE", &err);
                #[cfg(test)]
                let _ = err;
            }
        }
    }
    let mut res = translate_offline(&effective_input, source_lang, target);
    res.original_text = text.to_string();
    if dst_is_slang {
        res.translated_text = stylize_english_to_slang(&res.translated_text);
    }
    Ok(res)
}

fn ends_with_sentence_punct(s: &str) -> bool {
    s.chars().last().is_some_and(|c| {
        matches!(
            c,
            '.' | '!' | '?' | ':' | '。' | '！' | '？' | '…'
        )
    })
}

/// Splits `text` across `weights.len()` buckets proportionally to `weights`,
/// respecting word boundaries for space-delimited text and char boundaries for CJK.
fn distribute_text_proportionally(text: &str, weights: &[usize]) -> Vec<String> {
    let n = weights.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![text.trim().to_string()];
    }

    let trimmed = text.trim();
    if trimmed.is_empty() {
        return vec![String::new(); n];
    }

    let total_weight: usize = weights.iter().sum::<usize>().max(1);

    if trimmed.contains(' ') {
        let words: Vec<&str> = trimmed.split_whitespace().collect();
        if words.len() <= n {
            let mut out = vec![String::new(); n];
            for (i, w) in words.into_iter().enumerate() {
                out[i] = w.to_string();
            }
            return out;
        }

        let total_chars: usize = words.iter().map(|w| w.chars().count()).sum::<usize>() + words.len() - 1;
        let mut out = Vec::with_capacity(n);
        let mut word_idx = 0;
        let mut cum_weight = 0usize;

        for (bucket_idx, &w) in weights.iter().enumerate() {
            if bucket_idx == n - 1 {
                out.push(words[word_idx..].join(" "));
                break;
            }

            cum_weight += w;
            let target_chars = (total_chars * cum_weight) / total_weight;
            let mut bucket_words = Vec::new();

            let min_words_left = n - 1 - bucket_idx;
            while word_idx < words.len().saturating_sub(min_words_left) {
                bucket_words.push(words[word_idx]);
                word_idx += 1;

                let current_len: usize = out.iter().map(|s: &String| s.chars().count() + 1).sum::<usize>()
                    + bucket_words.join(" ").chars().count();
                if current_len >= target_chars {
                    break;
                }
            }
            out.push(bucket_words.join(" "));
        }
        out
    } else {
        // CJK / no-space text: split by char count.
        let chars: Vec<char> = trimmed.chars().collect();
        let total_chars = chars.len();
        let mut out = Vec::with_capacity(n);
        let mut start = 0;
        let mut cum_weight = 0usize;

        for (bucket_idx, &w) in weights.iter().enumerate() {
            if bucket_idx == n - 1 {
                out.push(chars[start..].iter().collect());
                break;
            }
            cum_weight += w;
            let end = ((total_chars * cum_weight) / total_weight).clamp(start, total_chars);
            out.push(chars[start..end].iter().collect());
            start = end;
        }
        out
    }
}

/// Checks if the online translation endpoint is reachable within 5 seconds.
pub fn check_online_connection() -> bool {
    match http_agent()
        .get(CONNECTIVITY_CHECK_URL)
        .header("User-Agent", "Mozilla/5.0")
        .call()
    {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

pub(crate) fn http_agent() -> &'static ureq::Agent {
    HTTP_AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_global(Some(ONLINE_TIMEOUT))
            .max_idle_age(Duration::from_secs(15))
            .build();
        ureq::Agent::new_with_config(config)
    })
}

pub(crate) fn fresh_http_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(ONLINE_TIMEOUT))
        .max_idle_connections(0)
        .build();
    ureq::Agent::new_with_config(config)
}

fn send_translate_request(
    agent: &ureq::Agent,
    endpoint: &str,
    text: &str,
    source_code: &str,
    target_code: &str,
) -> Result<(String, Option<String>, Option<String>), String> {
    let mut response = agent
        .get(endpoint)
        .header("User-Agent", "Mozilla/5.0")
        .query("client", "gtx")
        .query("sl", source_code)
        .query("tl", target_code)
        .query("dt", "t")
        .query("dt", "rm")
        .query("q", text)
        .call()
        .map_err(|e| format!("HTTP request failed: {e}"))?;

    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Failed to read response body: {e}"))?;

    parse_google_translate_response(&body)
}

fn lang_label_for_prompt(code: &str) -> &'static str {
    match code.trim().to_ascii_lowercase().as_str() {
        "id" => "Indonesian",
        "en" => "English",
        "en-slang" | "en-s" => "English Slang",
        "ja" => "Japanese",
        "zh-cn" | "zh" | "zh-hans" => "Chinese (Simplified)",
        "ko" => "Korean",
        "ar" | "ar-sa" => "Arabic",
        _ => "the source language",
    }
}

/// Parses a Gemini `generateContent` JSON response and extracts `candidates[0].content.parts[0].text`.
pub fn parse_gemini_response(json_str: &str) -> Result<String, String> {
    let value: serde_json::Value =
        serde_json::from_str(json_str).map_err(|e| format!("Invalid Gemini JSON: {e}"))?;
    let text = value
        .get("candidates")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .and_then(|arr| arr.first())
        .and_then(|p| p.get("text"))
        .and_then(|t| t.as_str())
        .ok_or_else(|| "Missing Gemini candidate text".to_string())?;

    let mut cleaned = text.trim();
    if cleaned.len() >= 2 && cleaned.starts_with('"') && cleaned.ends_with('"') {
        cleaned = cleaned[1..cleaned.len() - 1].trim();
    }
    if cleaned.is_empty() {
        return Err("Empty Gemini translation response".to_string());
    }
    Ok(cleaned.to_string())
}

enum GeminiError {
    NotFound(String),
    Transport(String),
    Other(String),
}

impl GeminiError {
    fn into_message(self) -> String {
        match self {
            Self::NotFound(m) | Self::Transport(m) | Self::Other(m) => m,
        }
    }
}

fn send_gemini_request(
    agent: &ureq::Agent,
    endpoint: &str,
    prompt: &str,
    api_key: &str,
) -> Result<String, GeminiError> {
    let payload = serde_json::json!({
        "contents": [{
            "parts": [{ "text": prompt }]
        }]
    });

    let mut response = match agent
        .post(endpoint)
        .header("x-goog-api-key", api_key)
        .header("Content-Type", "application/json")
        .send_json(&payload)
    {
        Ok(resp) => resp,
        Err(ureq::Error::StatusCode(404)) => {
            return Err(GeminiError::NotFound(
                "Gemini HTTP request failed: http status: 404".to_string(),
            ));
        }
        Err(ureq::Error::StatusCode(code)) => {
            return Err(GeminiError::Other(format!(
                "Gemini HTTP request failed: http status: {code}"
            )));
        }
        Err(e) => {
            return Err(GeminiError::Transport(format!(
                "Gemini HTTP request failed: {e}"
            )));
        }
    };

    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| GeminiError::Other(format!("Failed to read Gemini response body: {e}")))?;

    parse_gemini_response(&body).map_err(GeminiError::Other)
}

/// Translates `text` via the user's BYO Gemini API key for natural `EN-S` slang.
/// Tries current Gemini Flash models on 404 and never logs `api_key`.
pub fn gemini_translate_en_slang(
    text: &str,
    src_code: &str,
    dst_code: &str,
    api_key: &str,
) -> Result<String, String> {
    let prompt = if is_en_slang_code(dst_code) && !is_en_slang_code(src_code) {
        let src_name = if src_code.eq_ignore_ascii_case("auto") {
            "the detected language"
        } else {
            lang_label_for_prompt(src_code)
        };
        format!(
            "Translate the following text from {src_name} into natural, casual American/internet English slang (like a native friend or gamer chatting). Preserve line breaks if there are multiple lines. Return ONLY the single best translation—no quotes, no markdown, no explanation:\n\n{text}"
        )
    } else {
        let dst_name = lang_label_for_prompt(dst_code);
        format!(
            "Translate the following English slang/chat text into natural {dst_name}. Preserve line breaks if there are multiple lines. Return ONLY the single best translation—no quotes, no markdown, no explanation:\n\n{text}"
        )
    };

    let mut last_err = "No Gemini models configured".to_string();
    for &model in GEMINI_MODELS {
        let endpoint = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
        );
        let attempt = match send_gemini_request(http_agent(), &endpoint, &prompt, api_key) {
            Ok(res) => return Ok(res),
            Err(GeminiError::Transport(_)) => {
                send_gemini_request(&fresh_http_agent(), &endpoint, &prompt, api_key)
            }
            Err(other) => Err(other),
        };
        match attempt {
            Ok(res) => return Ok(res),
            Err(GeminiError::NotFound(msg)) => {
                last_err = msg;
                continue;
            }
            Err(other) => return Err(other.into_message()),
        }
    }
    Err(last_err)
}

fn translate_online(
    endpoint: &str,
    text: &str,
    source_code: &str,
    target_code: &str,
) -> Result<(String, Option<String>, Option<String>), String> {
    match send_translate_request(http_agent(), endpoint, text, source_code, target_code) {
        Ok(res) => Ok(res),
        Err(_) => send_translate_request(&fresh_http_agent(), endpoint, text, source_code, target_code),
    }
}

/// Parses the JSON array returned by `translate.googleapis.com/translate_a/single`.
/// Returns `(translated_text, detected_source_lang, target_romanization)`.
pub fn parse_google_translate_response(
    json_str: &str,
) -> Result<(String, Option<String>, Option<String>), String> {
    let value: serde_json::Value =
        serde_json::from_str(json_str).map_err(|e| format!("Invalid JSON: {e}"))?;

    let root = value
        .as_array()
        .ok_or_else(|| "Expected top-level JSON array".to_string())?;

    let sentences = root
        .first()
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Missing translation segments array".to_string())?;

    let mut translated = String::new();
    let mut romanization: Option<String> = None;
    for segment in sentences {
        let Some(arr) = segment.as_array() else {
            continue;
        };
        if let Some(part) = arr.first().and_then(|v| v.as_str()) {
            translated.push_str(part);
        } else if arr.first().is_none_or(|v| v.is_null()) {
            if let Some(rm) = arr.get(2).and_then(|v| v.as_str()) {
                let rm_trimmed = rm.trim();
                if !rm_trimmed.is_empty() {
                    romanization = Some(rm_trimmed.to_string());
                }
            }
        }
    }

    if translated.trim().is_empty() {
        return Err("Empty translation result in response".to_string());
    }

    let detected_lang = root
        .get(2)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    Ok((translated, detected_lang, romanization))
}

fn translate_offline(
    cleaned_text: &str,
    source_lang: SourceLanguage,
    target_lang: &str,
) -> TranslationResult {
    let dict = OFFLINE_DICT.get_or_init(OfflineDictionary::build);

    let translated_lines: Vec<String> = cleaned_text
        .lines()
        .map(|line| dict.translate_line(line))
        .collect();
    let translated_text = translated_lines.join("\n");

    let detected = match source_lang {
        SourceLanguage::Auto => None,
        other => Some(other.as_translate_code().to_string()),
    };

    TranslationResult {
        original_text: cleaned_text.to_string(),
        translated_text,
        romanization: None,
        source_language: detected,
        target_language: target_lang.to_string(),
        is_offline: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_ocr_text_multiline_dialog() {
        let raw = "  Welcome,   traveler!\r\nPlease   save your\r\ngame before   entering.\n\nPress   Start  ";
        let cleaned = clean_ocr_text(raw);
        assert_eq!(
            cleaned,
            "Welcome, traveler! Please save your game before entering.\nPress Start"
        );
    }

    #[test]
    fn test_clean_ocr_text_hyphenated_wrap() {
        let raw = "Open your inven-\ntory to equip sword.";
        assert_eq!(clean_ocr_text(raw), "Open your inventory to equip sword.");
    }

    #[test]
    fn test_parse_google_translate_response_valid() {
        let sample = r#"[[["Halo, petualang! ","Hello, traveler! ",null,null,10],["Simpan permainan Anda.","Save your game.",null,null,10]],null,"en",null,null,null,null,[]]"#;
        let (translated, lang, romanization) = parse_google_translate_response(sample).unwrap();
        assert_eq!(translated, "Halo, petualang! Simpan permainan Anda.");
        assert_eq!(lang.as_deref(), Some("en"));
        assert_eq!(romanization, None);
    }

    #[test]
    fn test_parse_google_translate_response_with_romanization() {
        let sample = r#"[[["おはようございます","Good morning",null,null,10],[null,null,"Ohayōgozaimasu","Good morning"]],null,"en",null,null,null,null,[]]"#;
        let (translated, lang, romanization) = parse_google_translate_response(sample).unwrap();
        assert_eq!(translated, "おはようございます");
        assert_eq!(lang.as_deref(), Some("en"));
        assert_eq!(romanization.as_deref(), Some("Ohayōgozaimasu"));
    }

    #[test]
    fn test_parse_google_translate_response_invalid() {
        assert!(parse_google_translate_response("not json").is_err());
        assert!(parse_google_translate_response("[]").is_err());
        assert!(parse_google_translate_response(r#"[[["", "a"]], null, "en"]"#).is_err());
    }

    #[test]
    fn test_offline_translation_phrases_and_words() {
        let res = translate("Game Over!\n\nPress Any Key", SourceLanguage::Auto, "id", true).unwrap();
        assert!(res.is_offline);
        assert_eq!(res.target_language, "id");
        assert_eq!(
            res.translated_text,
            "Permainan berakhir!\nTekan tombol apa saja"
        );
    }

    #[test]
    fn test_offline_translation_cjk_fallback() {
        let res = translate("セーブ", SourceLanguage::Japanese, "id", true).unwrap();
        assert!(res.is_offline);
        assert_eq!(res.source_language.as_deref(), Some("ja"));
        assert_eq!(res.translated_text, "Simpan");
    }

    #[test]
    fn test_empty_input_returns_empty_result() {
        let res = translate("   \r\n  ", SourceLanguage::Auto, "", false).unwrap();
        assert_eq!(res.translated_text, "");
        assert_eq!(res.target_language, "id");
    }

    #[test]
    fn test_online_failure_falls_back_to_offline() {
        let res = translate_with_endpoint(
            "http://127.0.0.1:1/translate_a/single",
            "Game Over",
            SourceLanguage::English,
            "id",
            false,
        )
        .unwrap();
        assert!(res.is_offline);
        assert_eq!(res.translated_text, "Permainan berakhir");
    }

    #[test]
    fn test_distribute_text_proportionally_words() {
        let parts = distribute_text_proportionally(
            "Pedang kuno itu bersinar dengan cahaya biru.",
            &[20, 20],
        );
        assert_eq!(parts.len(), 2);
        assert!(!parts[0].is_empty());
        assert!(!parts[1].is_empty());
        assert_eq!(
            format!("{} {}", parts[0], parts[1]),
            "Pedang kuno itu bersinar dengan cahaya biru."
        );
    }

    #[test]
    fn test_translate_lines_in_context_offline_multiline() {
        use crate::types::ScreenRect;

        let lines = vec![
            (
                OcrLine {
                    text: "Game Over!".to_string(),
                    rect: ScreenRect {
                        x: 100,
                        y: 100,
                        width: 120,
                        height: 24,
                    },
                },
                0xFF101010,
                0xFFFFFFFF,
            ),
            (
                OcrLine {
                    text: "Press any key to".to_string(),
                    rect: ScreenRect {
                        x: 100,
                        y: 130,
                        width: 160,
                        height: 24,
                    },
                },
                0xFF101010,
                0xFFFFFFFF,
            ),
            (
                OcrLine {
                    text: "continue".to_string(),
                    rect: ScreenRect {
                        x: 100,
                        y: 160,
                        width: 90,
                        height: 24,
                    },
                },
                0xFF101010,
                0xFFFFFFFF,
            ),
        ];

        let res =
            translate_lines_in_context(&lines, SourceLanguage::English, "id", true, None).unwrap();
        assert!(res.is_offline);
        assert_eq!(res.lines.len(), 3);
        assert_eq!(res.lines[0].translated, "Permainan berakhir!");
        assert_eq!(res.lines[0].bg_color, 0xFF101010);
        assert_eq!(res.lines[0].fg_color, 0xFFFFFFFF);
        assert!(!res.lines[1].translated.is_empty());
        assert!(!res.lines[2].translated.is_empty());
        assert_eq!(
            res.full_original,
            "Game Over!\nPress any key to continue"
        );
    }

    #[test]
    fn test_translate_by_codes_offline_and_empty() {
        let empty = translate_by_codes("   ", "id", "en", true, None).unwrap();
        assert!(empty.translated_text.is_empty());
        assert_eq!(empty.target_language, "en");

        let res = translate_by_codes_with_endpoint(
            "http://127.0.0.1:9/unreachable",
            "Thank you",
            "en",
            "id",
            false,
            None,
        )
        .unwrap();
        assert!(res.is_offline);
        assert_eq!(res.translated_text, "Terima kasih");

        let slang_src = translate_by_codes_with_endpoint(
            "http://127.0.0.1:9/unreachable",
            "ty",
            "en-slang",
            "id",
            true,
            None,
        )
        .unwrap();
        assert!(slang_src.is_offline);
        assert_eq!(slang_src.translated_text, "Terima kasih");

        let slang_dst = translate_by_codes_with_endpoint(
            "http://127.0.0.1:9/unreachable",
            "Hello, going to start",
            "en",
            "en-slang",
            true,
            None,
        )
        .unwrap();
        assert!(slang_dst.is_offline);
        assert!(slang_dst.translated_text.contains("Hi"));
    }

    #[test]
    fn test_normalize_english_slang_to_standard() {
        assert_eq!(
            normalize_english_slang_to_standard("ngl this is hella sus, frfr"),
            "not going to lie this is very suspicious, really"
        );
        assert_eq!(
            normalize_english_slang_to_standard("Nah, idk tbh. Brb!"),
            "No, I do not know to be honest. Be right back!"
        );
        // Word boundaries: must not mangle normal words containing slang substrings
        assert_eq!(
            normalize_english_slang_to_standard("This capacity is open from high"),
            "This capacity is open from high"
        );
    }

    #[test]
    fn test_stylize_english_to_slang() {
        assert_eq!(
            stylize_english_to_slang("To be honest, I do not know right now."),
            "Tbh, idk rn."
        );
        assert_eq!(
            stylize_english_to_slang("No, thank you so much!"),
            "Nah, tysm!"
        );
        // Must not mangle "no way"
        assert_eq!(
            stylize_english_to_slang("There is no way I am going to lose."),
            "There is no way I am gonna lose."
        );
        assert_eq!(
            stylize_english_to_slang("wow, what a long name"),
            "damn, that's one hell of a long name"
        );
        assert_eq!(
            stylize_english_to_slang("What a long name?"),
            "What a long name?"
        );
        assert_eq!(
            stylize_english_to_slang("oh my god, that is so cool"),
            "omg, that's hella dope"
        );
        assert_eq!(
            stylize_english_to_slang("sorry brother, I am probably going to be right back"),
            "my bad bro, I am prolly gonna brb"
        );
    }

    #[test]
    fn test_parse_gemini_response_valid_and_invalid() {
        let valid = r#"{"candidates":[{"content":{"parts":[{"text":"  \"damn, that's one hell of a long name\"  "}]}}]}"#;
        assert_eq!(
            parse_gemini_response(valid).unwrap(),
            "damn, that's one hell of a long name"
        );
        assert!(parse_gemini_response("not json").is_err());
        assert!(parse_gemini_response(r#"{"candidates":[]}"#).is_err());
        assert!(parse_gemini_response(r#"{"candidates":[{"content":{"parts":[{"text":"   "}]}}]}"#).is_err());
    }
}
