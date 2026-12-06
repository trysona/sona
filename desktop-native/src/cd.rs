//! Le lecteur de CD : lecteurs du PC (internes ou USB), table des pistes, secteurs audio bruts présentés au
//! lecteur de Windows comme un fichier WAV en mémoire, éjection, et l'arrivée ou le retrait d'un disque.
//! Rien n'est copié sur le disque dur ni envoyé nulle part : les secteurs sont lus à la demande.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::core::{implement, w, Interface, Owned, HSTRING};
use windows::Foundation::{IClosable, IClosable_Impl};
use windows::Media::Core::MediaSource;
use windows::Storage::Streams::{
    IBuffer, IInputStream, IInputStream_Impl, IOutputStream, IOutputStream_Impl, IRandomAccessStream, IRandomAccessStream_Impl, InputStreamOptions,
};
use windows::Win32::Foundation::{ERROR_DEVICE_NOT_CONNECTED, ERROR_MEDIA_CHANGED, ERROR_NOT_READY, ERROR_NO_MEDIA_IN_DRIVE, ERROR_NO_SUCH_DEVICE, E_FAIL, E_NOTIMPL, GENERIC_READ, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Storage::FileSystem::{CreateFileW, GetDriveTypeW, GetLogicalDrives, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::WinRT::IBufferByteAccess;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DispatchMessageW, GetMessageW, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_DEVICECHANGE};
use windows_future::{IAsyncOperation, IAsyncOperationWithProgress};

/// La « source » des titres d'un CD : jamais envoyés au serveur.
pub const SOURCE: &str = "cd";

pub const SECTOR: usize = 2352;
/// Secteurs demandés par appel au lecteur.
const CHUNK: u32 = 16;
/// 75 secteurs par seconde de son.
pub const PER_SECOND: u32 = 75;
const HEADER: u64 = 44;
/// Entre la session audio d'un CD « enhanced » et sa piste de données (fin de session, début de la suivante).
const SESSION_GAP: u32 = 11_400;
/// Les 2 s qui précèdent le premier secteur adressable.
pub const PREGAP: u32 = 150;

const IOCTL_CDROM_READ_TOC: u32 = 0x0002_4000;
const IOCTL_CDROM_RAW_READ: u32 = 0x0002_403E;
const IOCTL_STORAGE_EJECT_MEDIA: u32 = 0x002D_4808;
const DRIVE_CDROM: u32 = 5;
const CDDA: u32 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub number: u8,
    /// Premier secteur (LBA).
    pub start: u32,
    pub sectors: u32,
    pub audio: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disc {
    pub drive: char,
    /// Toutes les pistes, données comprises (elles comptent dans l'identifiant du disque).
    pub sections: Vec<Section>,
}

impl Disc {
    pub fn audio(&self) -> impl Iterator<Item = &Section> {
        self.sections.iter().filter(|s| s.audio)
    }
}

/// La réponse de `IOCTL_CDROM_READ_TOC` : en-tête de 4 octets puis 8 octets par piste, la sortie (« lead-out ») en dernier.
pub fn parse_toc(data: &[u8]) -> Option<Vec<Section>> {
    let (first, last) = (*data.get(2)?, *data.get(3)?);
    if first == 0 || last < first || last > 99 {
        return None;
    }
    let mut entries = Vec::new();
    for i in 0..=usize::from(last - first) + 1 {
        let e = data.get(4 + 8 * i..12 + 8 * i)?;
        // Octet 1 : ADR dans le haut, CONTROL dans le bas ; le bit 2 de CONTROL marque les données.
        let lba = ((u32::from(e[5]) * 60 + u32::from(e[6])) * PER_SECOND + u32::from(e[7])).saturating_sub(PREGAP);
        entries.push((e[1] & 0x04 == 0, lba));
    }
    let sections = (0..entries.len() - 1)
        .map(|i| {
            let ((audio, start), (next_audio, next)) = (entries[i], entries[i + 1]);
            // La piste de données d'un CD « enhanced » est dans une autre session : l'écart n'est pas du son.
            let data_follows = audio && !next_audio && i + 2 < entries.len();
            let end = if data_follows && next > start + SESSION_GAP { next - SESSION_GAP } else { next };
            Section { number: first + i as u8, start, sectors: end.saturating_sub(start), audio }
        })
        .collect();
    Some(sections)
}

/// Un seul accès au lecteur à la fois.
static DRIVE: Mutex<()> = Mutex::new(());

fn exclusive() -> std::sync::MutexGuard<'static, ()> {
    DRIVE.lock().unwrap_or_else(|e| e.into_inner())
}

fn open(drive: char) -> windows::core::Result<Owned<HANDLE>> {
    let path = HSTRING::from(format!(r"\\.\{drive}:"));
    unsafe { CreateFileW(&path, GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).map(|h| Owned::new(h)) }
}

fn ioctl(handle: &Owned<HANDLE>, code: u32, input: &[u8], out: &mut [u8]) -> windows::core::Result<usize> {
    let mut written = 0u32;
    unsafe {
        DeviceIoControl(
            **handle,
            code,
            (!input.is_empty()).then(|| input.as_ptr().cast::<c_void>()),
            input.len() as u32,
            (!out.is_empty()).then(|| out.as_mut_ptr().cast::<c_void>()),
            out.len() as u32,
            Some(&mut written),
            None,
        )?;
    }
    Ok(written as usize)
}

/// Les lettres des lecteurs de CD / DVD.
fn drives() -> Vec<char> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| char::from(b'A' + i))
        .filter(|c| unsafe { GetDriveTypeW(&HSTRING::from(format!(r"{c}:\"))) } == DRIVE_CDROM)
        .collect()
}

fn read_toc(drive: char) -> Option<Vec<Section>> {
    let _one = exclusive();
    let handle = open(drive).ok()?;
    let mut data = [0u8; 804];
    let n = ioctl(&handle, IOCTL_CDROM_READ_TOC, &[], &mut data).ok()?;
    parse_toc(&data[..n])
}

/// Le premier lecteur qui contient un disque avec du son.
pub fn scan() -> Option<Disc> {
    drives().into_iter().find_map(|drive| {
        let sections = read_toc(drive)?;
        sections.iter().any(|s| s.audio).then_some(Disc { drive, sections })
    })
}

pub fn eject(drive: char) -> windows::core::Result<()> {
    let _one = exclusive();
    ioctl(&open(drive)?, IOCTL_STORAGE_EJECT_MEDIA, &[], &mut []).map(|_| ())
}

/// Le disque (ou le lecteur) n'est plus là : inutile d'insister.
fn gone(error: &windows::core::Error) -> bool {
    [ERROR_NOT_READY, ERROR_NO_MEDIA_IN_DRIVE, ERROR_MEDIA_CHANGED, ERROR_DEVICE_NOT_CONNECTED, ERROR_NO_SUCH_DEVICE]
        .iter()
        .any(|e| error.code() == e.to_hresult())
}

/// Ce que dit le lecteur à une demande de secteurs.
#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    Done,
    /// Illisible (rayure…).
    Bad,
    /// Plus de disque.
    Gone,
}

fn raw_read(handle: &Owned<HANDLE>, lba: u32, out: &mut [u8]) -> Read {
    let mut ask = [0u8; 16];
    // RAW_READ_INFO : le décalage se compte en secteurs de 2048 octets, même pour des secteurs audio.
    ask[..8].copy_from_slice(&(i64::from(lba) * 2048).to_le_bytes());
    ask[8..12].copy_from_slice(&((out.len() / SECTOR) as u32).to_le_bytes());
    ask[12..].copy_from_slice(&CDDA.to_le_bytes());
    let _one = exclusive();
    match ioctl(handle, IOCTL_CDROM_RAW_READ, &ask, out) {
        Ok(n) if n == out.len() => Read::Done,
        Err(e) if gone(&e) => Read::Gone,
        _ => Read::Bad,
    }
}

/// Taille du fichier WAV d'une piste.
pub fn wav_size(sectors: u32) -> u64 {
    HEADER + u64::from(sectors) * SECTOR as u64
}

/// En-tête WAV : 44,1 kHz, 16 bits, stéréo.
fn wav_header(data: u32) -> [u8; 44] {
    let mut h = [0u8; 44];
    let words: [(usize, &[u8]); 13] = [
        (0, b"RIFF"), (4, &(36 + data).to_le_bytes()), (8, b"WAVE"), (12, b"fmt "), (16, &16u32.to_le_bytes()),
        (20, &1u16.to_le_bytes()), (22, &2u16.to_le_bytes()), (24, &44_100u32.to_le_bytes()), (28, &176_400u32.to_le_bytes()),
        (32, &4u16.to_le_bytes()), (34, &16u16.to_le_bytes()), (36, b"data"), (40, &data.to_le_bytes()),
    ];
    for (at, bytes) in words {
        h[at..at + bytes.len()].copy_from_slice(bytes);
    }
    h
}

/// Les octets `offset ..` du WAV d'une piste, dans `out`. `read(lba, tampon)` lit des secteurs entiers.
/// Un secteur illisible devient du silence. `false` : plus de disque.
pub fn fill(start: u32, sectors: u32, offset: u64, out: &mut [u8], read: &mut dyn FnMut(u32, &mut [u8]) -> Read) -> bool {
    out.fill(0);
    let header = wav_header(sectors * SECTOR as u32);
    let mut done = 0;
    if offset < HEADER {
        done = out.len().min((HEADER - offset) as usize);
        out[..done].copy_from_slice(&header[offset as usize..offset as usize + done]);
    }
    let mut buffer = vec![0u8; CHUNK as usize * SECTOR];
    while done < out.len() {
        let at = offset + done as u64 - HEADER;
        let sector = (at / SECTOR as u64) as u32;
        if sector >= sectors {
            break;
        }
        let skip = (at % SECTOR as u64) as usize;
        let count = (sectors - sector).min(CHUNK).min((skip + out.len() - done).div_ceil(SECTOR) as u32);
        let block = &mut buffer[..count as usize * SECTOR];
        match read(start + sector, block) {
            Read::Done => {}
            Read::Gone => return false,
            // Un secteur abîmé ne doit pas emporter les quinze autres.
            Read::Bad => {
                for (i, one) in block.chunks_mut(SECTOR).enumerate() {
                    match read(start + sector + i as u32, one) {
                        Read::Done => {}
                        Read::Gone => return false,
                        Read::Bad => one.fill(0),
                    }
                }
            }
        }
        let n = (block.len() - skip).min(out.len() - done);
        out[done..done + n].copy_from_slice(&block[skip..skip + n]);
        done += n;
    }
    true
}

#[derive(Clone, Copy)]
struct Span {
    drive: char,
    start: u32,
    sectors: u32,
}

/// La piste vue par Windows comme un fichier : taille connue, déplacement libre, lecture à la demande.
#[implement(IRandomAccessStream, IClosable, IInputStream, IOutputStream)]
struct Stream {
    span: Span,
    position: AtomicU64,
}

impl Stream {
    fn at(span: Span, position: u64) -> IRandomAccessStream {
        Stream { span, position: AtomicU64::new(position) }.into()
    }
}

/// Le tampon de Windows part sur un fil de lecture : il n'est touché que par celui-ci.
struct Handed(IBuffer);
unsafe impl Send for Handed {}

impl IRandomAccessStream_Impl for Stream_Impl {
    fn Size(&self) -> windows::core::Result<u64> {
        Ok(wav_size(self.span.sectors))
    }
    fn SetSize(&self, _: u64) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetInputStreamAt(&self, position: u64) -> windows::core::Result<IInputStream> {
        Stream::at(self.span, position).cast()
    }
    fn GetOutputStreamAt(&self, _: u64) -> windows::core::Result<IOutputStream> {
        Err(E_NOTIMPL.into())
    }
    fn Position(&self) -> windows::core::Result<u64> {
        Ok(self.position.load(Ordering::SeqCst))
    }
    fn Seek(&self, position: u64) -> windows::core::Result<()> {
        self.position.store(position, Ordering::SeqCst);
        Ok(())
    }
    fn CloneStream(&self) -> windows::core::Result<IRandomAccessStream> {
        Ok(Stream::at(self.span, 0))
    }
    fn CanRead(&self) -> windows::core::Result<bool> {
        Ok(true)
    }
    fn CanWrite(&self) -> windows::core::Result<bool> {
        Ok(false)
    }
}

impl IClosable_Impl for Stream_Impl {
    fn Close(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

impl IInputStream_Impl for Stream_Impl {
    fn ReadAsync(&self, buffer: windows::core::Ref<IBuffer>, count: u32, _: InputStreamOptions) -> windows::core::Result<IAsyncOperationWithProgress<IBuffer, u32>> {
        let buffer = buffer.ok()?.clone();
        let span = self.span;
        let offset = self.position.load(Ordering::SeqCst);
        let length = u64::from(count.min(buffer.Capacity()?)).min(wav_size(span.sectors).saturating_sub(offset)) as u32;
        self.position.store(offset + u64::from(length), Ordering::SeqCst);
        let handed = Handed(buffer);
        // Hors du fil de l'interface : le lecteur peut mettre des secondes à se lancer.
        Ok(IAsyncOperationWithProgress::spawn(move || {
            let handed = handed;
            let mut data = vec![0u8; length as usize];
            let handle = open(span.drive)?;
            if !fill(span.start, span.sectors, offset, &mut data, &mut |lba, out| raw_read(&handle, lba, out)) {
                return Err(windows::core::Error::new(E_FAIL, "Le CD n'est plus dans le lecteur."));
            }
            unsafe {
                let target = handed.0.cast::<IBufferByteAccess>()?.Buffer()?;
                std::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
            }
            handed.0.SetLength(length)?;
            Ok(handed.0.clone())
        }))
    }
}

impl IOutputStream_Impl for Stream_Impl {
    fn WriteAsync(&self, _: windows::core::Ref<IBuffer>) -> windows::core::Result<IAsyncOperationWithProgress<u32, u32>> {
        Err(E_NOTIMPL.into())
    }
    fn FlushAsync(&self) -> windows::core::Result<IAsyncOperation<bool>> {
        Err(E_NOTIMPL.into())
    }
}

/// L'adresse interne d'une piste, que [`source`] sait ouvrir.
pub fn url(drive: char, section: &Section) -> String {
    format!("cd:{drive}:{}:{}", section.start, section.sectors)
}

/// Relit les échantillons d'une piste (16 bits, stéréo) par blocs, sans l'en-tête, et les donne à `sink` qui rend
/// `false` pour s'arrêter. Une courte pause entre deux blocs laisse passer la lecture en cours. Sert à repérer les
/// kicks. `false` : disque parti.
pub fn read_pcm(url: &str, mut sink: impl FnMut(&[u8]) -> bool) -> bool {
    let Some(span) = span(url) else { return false };
    let Ok(handle) = open(span.drive) else { return false };
    let mut block = vec![0u8; CHUNK as usize * SECTOR];
    let mut sector = 0;
    while sector < span.sectors {
        let count = (span.sectors - sector).min(CHUNK) as usize;
        let block = &mut block[..count * SECTOR];
        if !fill(span.start, span.sectors, HEADER + u64::from(sector) * SECTOR as u64, block, &mut |lba, buf| raw_read(&handle, lba, buf)) {
            return false;
        }
        if !sink(block) {
            return true;
        }
        sector += count as u32;
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    true
}

fn span(url: &str) -> Option<Span> {
    let mut parts = url.strip_prefix("cd:")?.split(':');
    let drive = parts.next()?.chars().next()?;
    Some(Span { drive, start: parts.next()?.parse().ok()?, sectors: parts.next()?.parse().ok()? })
}

/// La source à donner au lecteur de Windows. `None` : l'adresse n'est pas celle d'une piste de CD.
pub fn source(url: &str) -> Option<windows::core::Result<MediaSource>> {
    span(url).map(|span| MediaSource::CreateFromStream(&Stream::at(span, 0), &HSTRING::from("audio/wav")))
}

static CHANGED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

unsafe extern "system" fn listen(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    // DBT_DEVICEARRIVAL (0x8000) et DBT_DEVICEREMOVECOMPLETE (0x8004) : disque inséré ou retiré, lecteur branché ou débranché.
    if msg == WM_DEVICECHANGE && (wparam.0 == 0x8000 || wparam.0 == 0x8004) {
        if let Some(changed) = CHANGED.get() {
            changed();
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Appelle `changed` quand Windows annonce un disque ou un lecteur arrivé ou parti. Une fenêtre à part, jamais
/// montrée : celle de Sona peut être rangée près de l'horloge, ou pas encore créée.
pub fn watch(changed: impl Fn() + Send + Sync + 'static) {
    if CHANGED.set(Box::new(changed)).is_err() {
        return;
    }
    std::thread::spawn(|| unsafe {
        let window = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Sona CD"), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, None, None);
        let Ok(window) = window else { return eprintln!("CD : pas de fenêtre d'écoute") };
        let _ = SetWindowSubclass(window, Some(listen), 1, 0);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une réponse du lecteur : (CONTROL, LBA) par piste, la sortie en dernier.
    fn toc(entries: &[(u8, u32)]) -> Vec<u8> {
        let mut data = vec![0, 0, 1, entries.len() as u8 - 1];
        for (i, (control, lba)) in entries.iter().enumerate() {
            let f = lba + PREGAP;
            data.extend([0, 0x10 | control, i as u8 + 1, 0, 0, (f / 4500) as u8, (f / 75 % 60) as u8, (f % 75) as u8]);
        }
        data
    }

    #[test]
    fn table_des_pistes() {
        let plain = parse_toc(&toc(&[(0, 0), (0, 15_000), (0, 30_000)])).unwrap();
        assert_eq!(plain, [Section { number: 1, start: 0, sectors: 15_000, audio: true }, Section { number: 2, start: 15_000, sectors: 15_000, audio: true }]);
        // CD « enhanced » : la piste de données finale est écartée et l'écart de session retiré de la dernière piste.
        let enhanced = parse_toc(&toc(&[(0, 0), (0, 15_000), (4, 40_000), (0, 50_000)])).unwrap();
        assert_eq!((enhanced[1].sectors, enhanced[1].audio, enhanced[2].audio), (40_000 - 15_000 - 11_400, true, false));
        assert!(parse_toc(&[0, 0, 1]).is_none());
        assert!(parse_toc(&toc(&[(0, 0), (0, 100)])[..10]).is_none());
    }

    #[test]
    fn wav_lu_a_la_demande() {
        // Chaque octet d'un secteur vaut son numéro.
        let mut read = |lba: u32, out: &mut [u8]| {
            out.chunks_mut(SECTOR).enumerate().for_each(|(i, s)| s.fill((lba + i as u32) as u8));
            Read::Done
        };
        let mut whole = vec![0u8; wav_size(40) as usize];
        assert!(fill(100, 40, 0, &mut whole, &mut read));
        assert_eq!((&whole[..4], &whole[36..40]), (&b"RIFF"[..], &b"data"[..]));
        assert_eq!(u32::from_le_bytes(whole[40..44].try_into().unwrap()), 40 * 2352);
        assert_eq!((whole[44], whole[44 + 2352], *whole.last().unwrap()), (100, 101, 139));
        // Un morceau pris au milieu, à cheval sur des secteurs, est le même que dans le fichier entier.
        for (offset, length) in [(0u64, 10usize), (40, 100), (44 + 2000, 40_000), (wav_size(40) - 5, 5)] {
            let mut part = vec![1u8; length];
            assert!(fill(100, 40, offset, &mut part, &mut read));
            assert_eq!(part, whole[offset as usize..offset as usize + length], "{offset}");
        }
    }

    #[test]
    fn secteur_illisible_en_silence_et_disque_retire() {
        let mut scratched = |lba: u32, out: &mut [u8]| {
            if (lba..lba + (out.len() / SECTOR) as u32).contains(&3) {
                return Read::Bad;
            }
            out.fill(7);
            Read::Done
        };
        let mut data = vec![0u8; wav_size(8) as usize];
        assert!(fill(0, 8, 0, &mut data, &mut scratched));
        let sector = |i: usize| data[44 + i * SECTOR];
        assert_eq!((sector(2), sector(3), sector(4)), (7, 0, 7));
        assert!(!fill(0, 8, 0, &mut data, &mut |_, _| Read::Gone));
    }

    /// Les secteurs du vrai disque sont-ils lus, et non remplacés par du silence ?
    #[test]
    #[ignore = "demande un lecteur et un disque"]
    fn vrais_secteurs() {
        let disc = scan().expect("aucun CD audio");
        let handle = open(disc.drive).unwrap();
        for section in [disc.audio().next().unwrap(), disc.audio().last().unwrap()] {
            let (mut asked, mut bad) = (0, 0);
            let mut data = vec![0u8; 400 * SECTOR];
            let middle = 44 + u64::from(section.sectors / 2) * SECTOR as u64 + 1000;
            let start = std::time::Instant::now();
            assert!(fill(section.start, section.sectors, middle, &mut data, &mut |lba, out| {
                asked += 1;
                let read = raw_read(&handle, lba, out);
                bad += u32::from(read != Read::Done);
                read
            }));
            let loud = data.chunks_exact(2).filter(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 500).count();
            println!("piste {} : {} Ko en {:.1} s, {asked} demandes, {bad} refusées, {} % d'échantillons audibles", section.number, data.len() / 1024, start.elapsed().as_secs_f64(), loud * 200 / data.len());
            assert!(bad == 0 && loud > data.len() / 20);
        }
    }

    #[test]
    fn adresse_d_une_piste() {
        let section = Section { number: 3, start: 1234, sectors: 99, audio: true };
        let span = span(&url('E', &section)).unwrap();
        assert_eq!((span.drive, span.start, span.sectors), ('E', 1234, 99));
        assert!(super::span("https://x").is_none());
    }
}
