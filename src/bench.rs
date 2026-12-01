//! Test szybkości odczytu: te same dane czytane prosto z dysku i z pamięci.
//!
//! Próbką są fragmenty plików, które program trzyma teraz w pamięci RAM.
//! Każdy test (kolejny odczyt po 1 MiB i losowy po 4 KiB, jedna kolejka,
//! jeden wątek - jak wiersze "SEQ1M Q1T1" i "RND4K Q1T1" w CrystalDiskMark)
//! ma dwa przebiegi po tych samych miejscach plików:
//!
//! - "z pamięci": zwykły, buforowany odczyt - tak czytają programy; dane
//!   przychodzą z pamięci podręcznej Windows, jeśli w niej są,
//! - "z dysku": odczyt z pominięciem pamięci podręcznej
//!   (FILE_FLAG_NO_BUFFERING) - tak mierzy CrystalDiskMark; tyle trwałby
//!   odczyt, gdyby danych nie było w pamięci.
//!
//! Gdy program nie trzyma jeszcze danych z wybranego dysku (świeża
//! instalacja, brak uprawnień do śledzenia odczytów), próbką jest plik
//! testowy tworzony na czas testu na tym dysku - jak w CrystalDiskMark.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::heat::CHUNK;
use crate::sys;

/// Blok odczytu losowego; także wyrównanie odczytów z pominięciem pamięci
/// (wielokrotność sektora 512 B i 4 KiB).
pub const BLOCK: u64 = 4096;
/// Największa próbka: tyle fragmentów po 1 MiB.
const SAMPLE_MAX: usize = 512;
/// Najmniejsza próbka, z której wynik ma sens.
pub const SAMPLE_MIN: usize = 16;
/// Liczba odczytów losowych.
const RANDOM_READS: usize = 16384;
/// Wielkość pliku testowego we fragmentach po 1 MiB.
const TEST_FILE_CHUNKS: u32 = 256;
const TEST_FILE_NAME: &str = "tunecache-speedtest.tmp";
/// Najdłuższy czas jednego przebiegu.
const TIME_CAP: Duration = Duration::from_secs(5);

/// Jeden przebieg: ile przeczytano i w jakim czasie.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pass {
    pub bytes: u64,
    pub ops: u64,
    pub secs: f64,
}

impl Pass {
    /// MB/s (milion bajtów na sekundę, jak w CrystalDiskMark).
    pub fn mbps(&self) -> f64 {
        if self.secs > 0.0 {
            self.bytes as f64 / 1e6 / self.secs
        } else {
            0.0
        }
    }

    pub fn iops(&self) -> f64 {
        if self.secs > 0.0 {
            self.ops as f64 / self.secs
        } else {
            0.0
        }
    }
}

/// Wynik jednego testu: te same miejsca czytane z pamięci i z dysku.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Row {
    pub cache: Pass,
    pub disk: Pass,
}

impl Row {
    /// Ile razy odczyt z pamięci jest szybszy od odczytu z dysku.
    pub fn gain(&self) -> Option<f64> {
        let (c, d) = (self.cache.mbps(), self.disk.mbps());
        (c > 0.0 && d > 0.0).then(|| c / d)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Litera dysku, np. "D:".
    pub letter: String,
    /// Wielkość próbki w bajtach i liczba plików.
    pub sample: u64,
    pub files: usize,
    /// Próbką był plik testowy, nie dane trzymane przez program.
    pub test_file: bool,
    pub seq: Row,
    pub rnd: Row,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Tworzenie pliku testowego.
    Prepare,
    SeqCache,
    SeqDisk,
    RndCache,
    RndDisk,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// Za mała próbka.
    NoData,
    /// Nie udało się utworzyć pliku testowego (powód).
    NoFile(String),
    /// Plików nie da się otworzyć z pominięciem pamięci podręcznej.
    NoDirect,
    Stopped,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Progress {
    #[default]
    Idle,
    /// Trwający przebieg i postęp całego testu (0-1).
    Running(Phase, f32),
    Done(Report),
    Failed(Failure),
}

/// Bufor o adresie wyrównanym do 4 KiB (wymóg odczytu z pominięciem pamięci).
struct Buffer {
    data: Vec<u8>,
    start: usize,
}

impl Buffer {
    fn new() -> Self {
        let data = vec![0u8; (CHUNK + BLOCK) as usize];
        let start = data.as_ptr().align_offset(BLOCK as usize);
        Self { data, start }
    }

    fn slice(&mut self, len: usize) -> &mut [u8] {
        &mut self.data[self.start..self.start + len]
    }
}

#[cfg(windows)]
fn read_at(f: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(f, buf, offset)
}

#[cfg(not(windows))]
fn read_at(f: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(f, buf, offset)
}

/// Czyta cały blok; `false`, gdy się nie udało (plik zmieniony w trakcie).
fn read_block(f: &File, buf: &mut [u8], offset: u64) -> bool {
    let mut done = 0;
    while done < buf.len() {
        match read_at(f, &mut buf[done..], offset + done as u64) {
            Ok(0) | Err(_) => return false,
            Ok(n) => done += n,
        }
    }
    true
}

/// Generator liczb pseudolosowych (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Próbka: pliki i ich pełne fragmenty po 1 MiB.
#[derive(Debug, Default, PartialEq)]
pub struct Sample {
    pub files: Vec<(Arc<str>, Vec<u32>)>,
}

impl Sample {
    pub fn chunks(&self) -> usize {
        self.files.iter().map(|(_, c)| c.len()).sum()
    }

    /// Wybiera próbkę z fragmentów trzymanych w pamięci (`cached`), tylko z
    /// dysku `letter` i tylko fragmenty leżące w całości w pliku. Gdy danych
    /// jest więcej niż trzeba, pliki są losowane.
    pub fn pick(cached: &[(Arc<str>, Vec<u32>)], letter: &str, seed: u64) -> Self {
        let prefix = letter.to_ascii_lowercase();
        let mut on_drive: Vec<&(Arc<str>, Vec<u32>)> = cached
            .iter()
            .filter(|(f, _)| f.get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(&prefix)))
            .collect();
        let mut rng = Rng(seed | 1);
        // Tasowanie Fishera-Yatesa.
        for i in (1..on_drive.len()).rev() {
            on_drive.swap(i, rng.below(i + 1));
        }
        let mut files = Vec::new();
        let mut left = SAMPLE_MAX;
        for (file, chunks) in on_drive {
            if left == 0 {
                break;
            }
            let Ok(size) = std::fs::metadata(Path::new(&**file)).map(|m| m.len()) else { continue };
            let full: Vec<u32> =
                chunks.iter().copied().filter(|&c| (c as u64 + 1) * CHUNK <= size).take(left).collect();
            if full.is_empty() {
                continue;
            }
            left -= full.len();
            files.push((file.clone(), full));
        }
        files.sort();
        Self { files }
    }
}

/// Plik testowy usuwany po teście (także po błędzie).
struct TestFile(PathBuf);

impl Drop for TestFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Gdzie utworzyć plik testowy na dysku `letter`: główny folder dysku, a gdy
/// nie wolno w nim pisać - folder tymczasowy, jeśli leży na tym dysku.
fn test_file_places(letter: &str) -> Vec<PathBuf> {
    let mut out = vec![PathBuf::from(format!("{letter}\\")).join(TEST_FILE_NAME)];
    let temp = std::env::temp_dir();
    if temp.to_string_lossy().get(..letter.len()).is_some_and(|p| p.eq_ignore_ascii_case(letter)) {
        out.push(temp.join(TEST_FILE_NAME));
    }
    out
}

/// Zapisuje plik testowy z losowymi danymi (nie da się ich skompresować).
fn write_test_file(
    path: &Path,
    chunks: u32,
    rng: &mut Rng,
    tick: &mut dyn FnMut(f32),
    go_on: &dyn Fn() -> bool,
) -> std::io::Result<()> {
    let mut f = File::create(path)?;
    let mut buf = vec![0u8; CHUNK as usize];
    for i in 0..chunks {
        if !go_on() {
            break;
        }
        for word in buf.chunks_exact_mut(8) {
            word.copy_from_slice(&rng.next().to_le_bytes());
        }
        f.write_all(&buf)?;
        tick(i as f32 / chunks as f32);
    }
    // Dane mają leżeć na dysku, zanim zacznie się pomiar.
    f.sync_all()
}

/// Tworzy plik testowy na dysku `letter` i zwraca próbkę z niego.
fn make_test_file(
    letter: &str,
    chunks: u32,
    seed: u64,
    tick: &mut dyn FnMut(f32),
    go_on: &dyn Fn() -> bool,
) -> Result<(TestFile, Sample), Failure> {
    // Plik nie może zapełnić dysku.
    let need = chunks as u64 * CHUNK;
    if sys::free_space(letter).is_some_and(|free| free < 4 * need) {
        return Err(Failure::NoFile(crate::i18n::tr("za mało wolnego miejsca na dysku", "not enough free space on the drive").to_owned()));
    }
    let mut error = String::new();
    for path in test_file_places(letter) {
        let guard = TestFile(path.clone());
        match write_test_file(&path, chunks, &mut Rng(seed | 1), tick, go_on) {
            Ok(()) => {
                let name: Arc<str> = path.to_string_lossy().as_ref().into();
                return Ok((guard, Sample { files: vec![(name, (0..chunks).collect())] }));
            }
            Err(e) => error = e.to_string(),
        }
    }
    Err(Failure::NoFile(error))
}

/// Miejsce odczytu: numer pliku w próbce i przesunięcie w pliku.
type Spot = (usize, u64);

fn seq_spots(sample: &Sample) -> Vec<Spot> {
    sample
        .files
        .iter()
        .enumerate()
        .flat_map(|(i, (_, chunks))| chunks.iter().map(move |&c| (i, c as u64 * CHUNK)))
        .collect()
}

fn rnd_spots(sample: &Sample, rng: &mut Rng) -> Vec<Spot> {
    let all = seq_spots(sample);
    if all.is_empty() {
        return Vec::new();
    }
    (0..RANDOM_READS)
        .map(|_| {
            let (file, base) = all[rng.below(all.len())];
            (file, base + rng.below((CHUNK / BLOCK) as usize) as u64 * BLOCK)
        })
        .collect()
}

/// Jeden przebieg po `spots` blokami długości `block`. `tick` dostaje udział
/// wykonanej pracy; `false` z `go_on` przerywa.
fn run(
    files: &[Option<File>],
    spots: &[Spot],
    block: usize,
    cap: Duration,
    tick: &mut dyn FnMut(f32),
    go_on: &dyn Fn() -> bool,
) -> Pass {
    let mut buf = Buffer::new();
    let mut pass = Pass::default();
    let started = Instant::now();
    let mut reported = started;
    for (i, &(file, offset)) in spots.iter().enumerate() {
        let Some(f) = &files[file] else { continue };
        if read_block(f, buf.slice(block), offset) {
            pass.bytes += block as u64;
            pass.ops += 1;
        }
        let now = Instant::now();
        let elapsed = now.duration_since(started);
        if elapsed >= cap || !go_on() {
            break;
        }
        if now.duration_since(reported) >= Duration::from_millis(100) {
            reported = now;
            // Przebieg kończy się po wszystkich miejscach albo po czasie.
            tick((i as f32 / spots.len() as f32).max(elapsed.as_secs_f32() / cap.as_secs_f32()));
        }
    }
    pass.secs = started.elapsed().as_secs_f64();
    pass
}

fn open_all(sample: &Sample, direct: bool) -> Vec<Option<File>> {
    sample.files.iter().map(|(f, _)| sys::open_bench(Path::new(&**f), direct).ok()).collect()
}

/// Cały test na próbce. `cap` - najdłuższy czas jednego przebiegu.
pub fn measure(
    letter: &str,
    sample: &Sample,
    seed: u64,
    cap: Duration,
    progress: &mut dyn FnMut(Phase, f32),
    go_on: &dyn Fn() -> bool,
) -> Result<Report, Failure> {
    if sample.chunks() < SAMPLE_MIN {
        return Err(Failure::NoData);
    }
    let buffered = open_all(sample, false);
    let mut direct = open_all(sample, true);
    // Plik otwarty z pominięciem pamięci, którego nie da się tak czytać
    // (niektóre dyski wirtualne i szyfrowane), nie wchodzi do testu.
    let mut probe = Buffer::new();
    for (i, f) in direct.iter_mut().enumerate() {
        let offset = sample.files[i].1.first().map_or(0, |&c| c as u64 * CHUNK);
        if f.as_ref().is_some_and(|f| !read_block(f, probe.slice(BLOCK as usize), offset)) {
            *f = None;
        }
    }
    drop(probe);
    if direct.iter().all(Option::is_none) {
        return Err(Failure::NoDirect);
    }
    // Oba przebiegi czytają tylko pliki otwarte na oba sposoby.
    let usable = |i: usize| buffered[i].is_some() && direct[i].is_some();
    let seq: Vec<Spot> = seq_spots(sample).into_iter().filter(|s| usable(s.0)).collect();
    let rnd: Vec<Spot> = rnd_spots(sample, &mut Rng(seed | 1)).into_iter().filter(|s| usable(s.0)).collect();
    if seq.len() < SAMPLE_MIN {
        return Err(Failure::NoData);
    }
    let mut step = 0.0f32;
    let mut pass = |phase: Phase, files: &[Option<File>], spots: &[Spot], block: u64| -> Result<Pass, Failure> {
        let base = step;
        let p = run(files, spots, block as usize, cap, &mut |f| progress(phase, (base + f.min(1.0)) / 4.0), go_on);
        step += 1.0;
        if go_on() {
            Ok(p)
        } else {
            Err(Failure::Stopped)
        }
    };
    // Najpierw odczyt z pamięci: pokazuje stan zastany, a odczyt z
    // pominięciem pamięci niczego w niej nie zmienia.
    let seq_cache = pass(Phase::SeqCache, &buffered, &seq, CHUNK)?;
    let seq_disk = pass(Phase::SeqDisk, &direct, &seq, CHUNK)?;
    let rnd_cache = pass(Phase::RndCache, &buffered, &rnd, BLOCK)?;
    let rnd_disk = pass(Phase::RndDisk, &direct, &rnd, BLOCK)?;
    let files = (0..sample.files.len()).filter(|&i| usable(i)).count();
    Ok(Report {
        letter: letter.to_owned(),
        sample: seq.len() as u64 * CHUNK,
        files,
        test_file: false,
        seq: Row { cache: seq_cache, disk: seq_disk },
        rnd: Row { cache: rnd_cache, disk: rnd_disk },
    })
}

/// Test dysku `letter`: na danych trzymanych w pamięci, a gdy jest ich za
/// mało - na pliku testowym tworzonym na czas testu.
pub fn run_test(
    letter: &str,
    cached: &[(Arc<str>, Vec<u32>)],
    seed: u64,
    cap: Duration,
    progress: &mut dyn FnMut(Phase, f32),
    go_on: &dyn Fn() -> bool,
) -> Result<Report, Failure> {
    let sample = Sample::pick(cached, letter, seed);
    if sample.chunks() >= SAMPLE_MIN {
        match measure(letter, &sample, seed, cap, progress, go_on) {
            // Danych programu nie da się zmierzyć: zostaje plik testowy.
            Err(Failure::NoData | Failure::NoDirect) => {}
            other => return other,
        }
    }
    let (_guard, sample) = make_test_file(letter, TEST_FILE_CHUNKS, seed, &mut |f| progress(Phase::Prepare, f), go_on)?;
    if !go_on() {
        return Err(Failure::Stopped);
    }
    let mut report = measure(letter, &sample, seed, cap, progress, go_on)?;
    report.test_file = true;
    Ok(report)
}

/// Test w osobnym wątku.
#[derive(Default)]
pub struct Bench {
    progress: Arc<Mutex<Progress>>,
    stop: Arc<AtomicBool>,
}

impl Bench {
    pub fn progress(&self) -> Progress {
        self.progress.lock().map(|p| p.clone()).unwrap_or_default()
    }

    pub fn running(&self) -> bool {
        matches!(self.progress(), Progress::Running(..))
    }

    /// Zaczyna test dysku `letter` na fragmentach trzymanych w pamięci.
    pub fn start(&mut self, letter: String, cached: Vec<(Arc<str>, Vec<u32>)>, repaint: impl Fn() + Send + 'static) {
        if self.running() {
            return;
        }
        self.stop = Arc::new(AtomicBool::new(false));
        let (state, stop) = (self.progress.clone(), self.stop.clone());
        if let Ok(mut p) = state.lock() {
            *p = Progress::Running(Phase::SeqCache, 0.0);
        }
        crate::spawn("bench", move || {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x9E37_79B9_7F4A_7C15);
            let set = |p: Progress| {
                if let Ok(mut s) = state.lock() {
                    *s = p;
                }
                repaint();
            };
            let result = run_test(
                &letter,
                &cached,
                seed,
                TIME_CAP,
                &mut |phase, f| set(Progress::Running(phase, f)),
                &|| !stop.load(Ordering::Relaxed),
            );
            set(match result {
                Ok(report) => Progress::Done(report),
                Err(Failure::Stopped) => Progress::Idle,
                Err(e) => Progress::Failed(e),
            });
        });
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates() {
        let p = Pass { bytes: 500_000_000, ops: 1000, secs: 2.0 };
        assert_eq!(p.mbps(), 250.0);
        assert_eq!(p.iops(), 500.0);
        assert_eq!(Pass::default().mbps(), 0.0);
        let row = Row { cache: Pass { bytes: 4_000_000, ops: 1, secs: 1.0 }, disk: Pass { bytes: 1_000_000, ops: 1, secs: 1.0 } };
        assert_eq!(row.gain(), Some(4.0));
        assert_eq!(Row::default().gain(), None);
    }

    #[test]
    fn buffer_is_aligned() {
        let mut b = Buffer::new();
        assert_eq!(b.slice(CHUNK as usize).as_ptr() as usize % BLOCK as usize, 0);
        assert_eq!(b.slice(CHUNK as usize).len(), CHUNK as usize);
    }

    #[test]
    fn measures_a_sample() {
        let dir = std::env::temp_dir().join(format!("tunecache-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let name = |n: &str| -> Arc<str> { dir.join(n).to_string_lossy().as_ref().into() };
        // 20,5 fragmentu: ostatni, niepełny, nie wchodzi do próbki.
        let big = name("big.bin");
        std::fs::write(&*big, vec![3u8; (20 * CHUNK + CHUNK / 2) as usize]).unwrap();
        let cached = vec![(big.clone(), (0..=20).collect::<Vec<u32>>()), (name("gone.bin"), vec![0, 1])];
        let prefix = &big[..2];
        let sample = Sample::pick(&cached, prefix, 7);
        assert_eq!(sample.files, vec![(big.clone(), (0..20).collect::<Vec<u32>>())]);
        // Inny dysk: nic.
        assert_eq!(Sample::pick(&cached, "?:", 7).chunks(), 0);

        let mut phases = Vec::new();
        let report = measure(prefix, &sample, 7, Duration::from_secs(5), &mut |p, _| phases.push(p), &|| true).unwrap();
        assert_eq!((report.sample, report.files), (20 * CHUNK, 1));
        for pass in [report.seq.cache, report.seq.disk] {
            assert_eq!((pass.bytes, pass.ops), (20 * CHUNK, 20));
        }
        for pass in [report.rnd.cache, report.rnd.disk] {
            assert_eq!((pass.bytes, pass.ops), (RANDOM_READS as u64 * BLOCK, RANDOM_READS as u64));
        }
        assert!(report.seq.gain().is_some() && report.rnd.gain().is_some());

        // Za mała próbka i przerwanie.
        let small = Sample { files: vec![(big.clone(), vec![0, 1])] };
        assert_eq!(measure(prefix, &small, 7, TIME_CAP, &mut |_, _| {}, &|| true), Err(Failure::NoData));
        assert_eq!(measure(prefix, &sample, 7, TIME_CAP, &mut |_, _| {}, &|| false), Err(Failure::Stopped));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_file_is_written_measured_and_removed() {
        let dir = std::env::temp_dir().join(format!("tunecache-testfile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(TEST_FILE_NAME);
        {
            let guard = TestFile(path.clone());
            write_test_file(&path, 16, &mut Rng(5), &mut |_| {}, &|| true).unwrap();
            assert_eq!(std::fs::metadata(&path).unwrap().len(), 16 * CHUNK);
            // Dane losowe: dwa fragmenty się różnią.
            let data = std::fs::read(&path).unwrap();
            assert_ne!(data[..CHUNK as usize], data[CHUNK as usize..2 * CHUNK as usize]);
            let name: Arc<str> = path.to_string_lossy().as_ref().into();
            let sample = Sample { files: vec![(name, (0..16).collect())] };
            let report = measure("?:", &sample, 5, TIME_CAP, &mut |_, _| {}, &|| true).unwrap();
            assert_eq!(report.sample, 16 * CHUNK);
            drop(guard);
        }
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
