# Tune Cache

**Pamięć RAM jako pamięć podręczna odczytów z dysku - bez sterownika.**
Program poznaje, które dane są najczęściej czytane z dysków, i trzyma je w
pamięci, także po ponownym uruchomieniu komputera.

[English: README.md](README.md)

Tune Cache robi to, co pamięć podręczna odczytów w PrimoCache: dane często
czytane z dysku trzyma w pamięci RAM, więc programy dostają je z pamięci
zamiast z dysku. Działa dla wszystkich programów, nie tylko gier. To program
bliźniaczy do [Tune Center](https://github.com/Atimaniac/tune-center) i
wygląda tak samo.

**Stan: pierwsze wydanie (1.0.0).** Program buduje się dla Windows, a jego
logika jest objęta testami, ale nie był jeszcze sprawdzony na wielu
komputerach. Po pierwszym uruchomieniu warto zajrzeć, czy *Śledzenie
odczytów* pokazuje "działa", a *Ostatnie odświeżenie* kilka GB/s.

## Jak to działa

1. **Poznawanie** (wymaga administratora): program obserwuje, które fragmenty
   plików są czytane z wybranych dysków - systemowym śledzeniem ETW (dostawca
   Microsoft-Windows-Kernel-File). Sama obserwacja: nic nie jest wstrzykiwane
   do innych programów. Zapamiętuje ścieżkę pliku i numery fragmentów po
   1 MB, bez zawartości.
2. **Wybór**: każdy fragment ma wynik - rośnie o 1 za każde 10 minut pracy,
   w których był czytany, i spada o połowę po ok. 83 godzinach pracy
   komputera bez odczytu. Do pamięci trafiają fragmenty o najwyższych
   wynikach, do limitu (domyślnie ćwierć RAM).
3. **Trzymanie w pamięci**: wybrane fragmenty są czytane zwykłym odczytem
   pliku - Windows zostawia je w swojej pamięci podręcznej. Co kilka minut
   (domyślnie 5) program czyta je ponownie; trwa to chwilę, bo dane są już w
   pamięci, a Windows dzięki temu nie usuwa ich jako dawno nieużywanych.
4. **Po restarcie**: poznane dane są zapisane w pliku
   `tunecache-state.json`. Z opcją *Uruchamiaj z Windows* program minutę po
   starcie systemu wczytuje je do pamięci, zanim będą potrzebne.

## Okno programu

- **Dane w pamięci RAM** - ile jest trzymane i jaki jest limit.
- **Odczyty z pamięci** - jaka część danych czytanych przez programy
  pochodziła z trzymanych fragmentów.
- **Poznane dane**, **Pamięć RAM**, czas i szybkość ostatniego odświeżenia
  (kilka GB/s oznacza, że dane były w pamięci).
- **Dyski** (HDD / SATA SSD / NVMe) do obserwowania i **wyłączone foldery**.
- **Ustawienia** - limit, odstęp odświeżania, start z Windows,
  minimalizowanie do zasobnika, wstrzymanie, wyczyszczenie poznanych danych.
- **Najczęściej czytane pliki** - co jest w pamięci i jak często używane.

## Test szybkości

Przycisk **Test szybkości** sprawdza, czy program faktycznie coś daje na tym komputerze. Bierze próbkę
(do 512 MB) danych, które Tune Cache trzyma w pamięci RAM dla wybranego dysku, i czyta te same miejsca
plików dwa razy, dwoma testami znanymi z CrystalDiskMark (SEQ1M Q1T1 i RND4K Q1T1, tylko odczyt):

- **Z dysku** - odczyt z pominięciem pamięci podręcznej Windows (`FILE_FLAG_NO_BUFFERING`), tak jak
  mierzy CrystalDiskMark. Tyle trwałby odczyt bez programu.
- **Z pamięci** - zwykły odczyt, taki jak w programach i grach.

Kolumna **Zysk** to stosunek obu wyników. Gdy program nie trzyma jeszcze danych z dysku (świeża instalacja), test tworzy na nim plik testowy 256 MB, mierzy go i usuwa.
Sam CrystalDiskMark nie pokaże różnicy: zawsze omija pamięć podręczną i mierzy goły dysk.

<img src="docs/screenshots/speedtest.png" width="820" alt="Okno testu szybkości">

## Bezpieczeństwo danych i pamięci

- **Bez sterownika.** Zapisy idą na dysk tak jak zwykle.
- Pliki są otwierane tylko do odczytu, z pełnym współdzieleniem - inne
  programy mogą je w tym czasie zapisywać, przenosić i usuwać.
- **Pamięć nie jest zarezerwowana na stałe.** Dane leżą w pamięci podręcznej
  Windows, którą system sam oddaje programom, gdy jej potrzebują. Program
  zostawia zapas (1/8 RAM, od 2 do 8 GB) i przy braku pamięci trzyma mniej.
- Pliki dostępne tylko w chmurze (OneDrive) są pomijane - odczyt ściągnąłby
  je z powrotem na dysk.
- Program nie łączy się z internetem i niczego nie wysyła. Poznane ścieżki
  plików zostają w `tunecache-state.json` obok programu; usuwa je przycisk
  *Wyczyść poznane dane*.

## Czym różni się od PrimoCache

PrimoCache to sterownik jądra, który przechwytuje każdy odczyt i zapis na
poziomie bloków dysku. Tune Cache działa bez sterownika, na pamięci
podręcznej Windows, dlatego:

- **nie pomaga** programom, które ją omijają (odczyt niebuforowany, gry z
  DirectStorage, część baz danych i maszyn wirtualnych),
- **nie ma opóźnionego zapisu** (Defer-Write) - wstrzymywanie zapisów w RAM
  wymaga sterownika i grozi utratą danych przy zaniku zasilania,
- nie ma drugiego poziomu na SSD (L2) - jest tylko pamięć RAM,
- odczyty są poznawane od chwili uruchomienia programu; plik otwarty
  wcześniej przez działający program jest widoczny dopiero po ponownym
  otwarciu.

Największy zysk jest na dyskach talerzowych (HDD) i SATA SSD; na szybkim
NVMe jest mały.

## Budowanie

W PowerShell, w katalogu projektu (Rust stable, MSVC):

    .\build.ps1

Gotowy program trafia do `dist\tunecache.exe`. Można też pobrać
`tunecache.exe` z [najnowszego wydania](https://github.com/Atimaniac/Tune-Cache/releases/latest) -
nie wymaga instalacji. Trzymaj go w folderze z prawem zapisu: ustawienia i
poznane dane są zapisywane obok programu. Bez uprawnień administratora
program trzyma w pamięci tylko dane poznane wcześniej; przycisk *Uruchom jako
administrator* włącza poznawanie.

Parametry: `--minimized` (start zminimalizowany, używa go autostart),
`--demo` (przykładowe dane w oknie, nic nie jest śledzone ani wczytywane).

Testy: `cargo test`. Testy oznaczone `#[ignore]` wymagają Windows (a
`trace_live` - administratora): `cargo test -- --ignored --nocapture`.

## Licencja

GPL-3.0-or-later - plik [LICENSE](LICENSE). Użyte składniki:
[THIRD-PARTY.md](THIRD-PARTY.md).
