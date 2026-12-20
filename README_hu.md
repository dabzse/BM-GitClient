# BM::GitClient

**Nyelv:** [English](README.md) | Magyar (Hungarian)

Gyors, egyszerű, nyílt forráskódú, többplatformos grafikus Git kliens Rust nyelven, `eframe`/`egui` (`glow`) és `git2` (`libgit2`) alapokon.

A **Gittyup / GitAhead** és a **GitKraken** ihlette — letisztult commit-gráf vizualizációval, gyors napi Git munkafolyamatokkal, GitHub/GitLab integrációval és valódi hordozható (portable) működéssel egyetlen natív binárisban.

---

## Főbb funkciók

- **Interaktív Commit Gráf és Előzmények**: Folyamatos Bézier-görbés ág- és merge-sávok (`Graph` kapcsoló, `⌖ HEAD` ugrás), branch/tag/HEAD jelvények, commit csillagozás, élő előzményszűrő (All / Message / Author / SHA / Starred, valamint `author:`, `msg:`, `sha:` előtagok), `Load +500` lapozás és commit-összehasonlítás (`Set Compare Base`).
- **Working Tree, Stage és Ütközéskezelés**: Lista és tömörített Fa nézet (mappaszintű `+` / `−` gombokkal), fájl-, mappa-, hunk- és sorszintű stage / unstage / discard, `.gitignore` gyorsfelvétel, jobb oldali Commit és Leírás panel (`Ctrl+Enter`, 72 karakteres címsor-jelző, Amend), valamint blokkonkénti `Ours` / `Theirs` / `Both` konfliktusfeloldás.
- **Diff, Kép-Diff és Blame**: Szintaxiskiemelt (`syntect`) Egységes (Unified) és Osztott (Split) diff szónézeti kiemeléssel, PNG/JPEG/TIFF kép-összehasonlítás, valamint commit-kor alapú Blame hőtérkép.
- **Ágak, Tagek, Stash és Interaktív Rebase**: Ágak létrehozása, checkout, átnevezés, törlés, merge, távoli ág checkout, tagek/stashek/almodulok/remote-ok kezelése, fájl-előzmények, Repository Insights grafikon, és vizuális Reorder / Reword / Squash / Fixup / Drop műveletek.
- **GitHub és GitLab Integráció**: Felhős vagy saját hosztolt GitHub / GitLab fiókok csatlakoztatása PAT tokennel, távoli tárolók böngészése és klónozása a Clone ablakból, Pull Request / Merge Request lista és létrehozás, egykattintásos **Fetch & Checkout**, helyi tároló **Publish** (létrehozás + push), böngészős megnyitás (commit/ág/issue/pipeline), és SSH publikus kulcs feltöltés közvetlenül a felületről.
- **Többtárolós Fülek, Workspace-ek és Testreszabás**: Több repository nyitása füleken, Workspace projektcsoportok, mappák behúzása (drag-and-drop), Sötét/Világos téma, egyedi UI és kód betűtípus/méret választó, Bal/Jobb/Rendszer ablakgombok, valamint az ablak- és panelméretek automatikus megjegyzése.
- **Portable (hordozható) mód**: Futtatás pendrive-ról vagy szinkronizált mappából a gazdagép konfigurációjának módosítása nélkül.

---

## Telepítés és csomagok

Minden címkézett kiadáshoz (`v*`) a [GitHub Actions](.github/workflows/release.yml) automatikusan elkészíti a telepítő és hordozható csomagokat:

### Fedora (`.rpm`)

```bash
sudo dnf install ./bm-git-client-*.rpm
```

### Debian / Linux Mint / Ubuntu (`.deb`)

```bash
sudo apt update
sudo apt install ./bm-git-client_*.deb
```

### Arch Linux (`.pkg.tar.zst`)

Kész csomag telepítése:

```bash
sudo pacman -U ./bm-git-client-*.pkg.tar.zst
```

Vagy saját fordítás a [`packaging/arch/PKGBUILD`](packaging/arch/PKGBUILD) fájllal:

```bash
mkdir -p /tmp/bm-arch && cp packaging/arch/PKGBUILD /tmp/bm-arch/
cd /tmp/bm-arch && BM_SRC_ROOT=/eleresi/ut/git-client makepkg -si
```

### `.tar.xz` (Normál és Portable)

```bash
tar -xf bm-git-client-*-linux-x86_64.tar.xz
cd bm-git-client-*-linux-x86_64
./scripts/install-desktop.sh ./bm-git-client
```

### `.AppImage`

```bash
chmod +x BM_GitClient-*.AppImage
./BM_GitClient-*.AppImage
```

### Windows (`.zip`)

Csomagold ki a `bm-git-client-*-windows-x86_64.zip` fájlt és indítsd el a `bm-git-client.exe` programot (vagy használd a `-portable.zip` változatot).

### macOS (`.dmg`)

Nyisd meg a `BM_GitClient-*-macos-universal.dmg` képfájlt, és húzd a `BM::GitClient.app` alkalmazást az `/Applications` mappába (vagy használd a `-portable.zip` változatot).

---

## Portable (hordozható) verzió

A `BM::GitClient` beépítetten támogatja a hordozható működést, így minden beállítás a program mellett tárolódik a rendszer felhasználói konfigurációs mappája helyett:

- **Előre csomagolt portable kiadások**:
  - Linux: `bm-git-client-*-linux-x86_64-portable.tar.xz`
  - Windows: `bm-git-client-*-windows-x86_64-portable.zip`
  - macOS: `BM_GitClient-*-macos-universal-portable.zip`
- **A portable mód aktiválási sorrendje**:
  1. `--config-dir <útvonal>` (vagy `--config-dir=<útvonal>`) parancssori kapcsoló
  2. `--portable` parancssori kapcsoló (a futtatható fájl melletti `bm-git-client-data/` mappát használja)
  3. `BM_GIT_CLIENT_CONFIG_DIR=<útvonal>` környezeti változó
  4. `bm-git-client.portable` jelzőfájl vagy `bm-git-client-data/` mappa megléte a futtatható fájl mellett (macOS `.app` esetén a `Contents/MacOS/` mappában)
- Meglévő telepítésből is létrehozható a **Settings → Portable → Create Portable Folder Beside Binary** gombbal, illetve a beállítások és workspace-ek exportálhatók/importálhatók JSON fájlba.
- A tárolt fájlok (`settings.json`, `workspaces.json`, `recent.json`, `accounts.json`, `host_tokens.json`) az útvonalakat hordozható módon (`${PORTABLE_ROOT}/...` és `~/...`) kódolják.

---

## Fejlesztői környezet kialakítása és függőségek

### Általános előfeltételek

- **Rust eszközlánc** (`rustup`, `cargo`, `rustc`, Rust 2024 edition): <https://rustup.rs>
- **Git** CLI (opcionális futási időben LFS / credential helper esetén; a `libgit2` a `git2` crate része)
- **curl** (futási időben a GitHub/GitLab REST API hívásokhoz)

### Fedora

```bash
sudo dnf install -y \
  gcc gcc-c++ cmake pkgconf-pkg-config \
  openssl-devel zlib-devel \
  libxcb-devel libxkbcommon-devel wayland-devel \
  mesa-libGL-devel gtk3-devel \
  git curl rpm-build
```

### Debian / Linux Mint / Ubuntu

```bash
sudo apt update
sudo apt install -y \
  build-essential cmake pkg-config \
  libssl-dev zlib1g-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libxkbcommon-dev libwayland-dev libgl-dev libgtk-3-dev \
  git curl
```

### Arch Linux

```bash
sudo pacman -S --needed \
  base-devel rustup cmake pkgconf \
  openssl zlib libxcb libxkbcommon wayland \
  mesa gtk3 git curl
```

Ha `rustup`-ot használsz, állítsd be az alapértelmezett stabil eszközláncot:

```bash
rustup default stable
```

### Windows

1. Telepítsd a **Visual Studio Build Tools 2022** (vagy Visual Studio) csomagot a **"Desktop development with C++"** (MSVC v143+ és Windows 10/11 SDK) komponenssel.
2. Telepítsd a **Rust**-ot a `rustup-init.exe` segítségével (`x86_64-pc-windows-msvc` target).
3. Telepítsd a **Git for Windows** csomagot (Windows 10/11 alatt a `curl.exe` és az OpenSSH alapból elérhető).

### macOS

1. Telepítsd az **Xcode Command Line Tools** csomagot:

   ```bash
   xcode-select --install
   ```

2. Telepítsd a **Rust**-ot `rustup` segítségével:

   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

3. Opcionális (Univerzális ARM64 + x86_64 bináris készítéséhez):

   ```bash
   rustup target add aarch64-apple-darwin x86_64-apple-darwin
   ```

---

## Fordítás, tesztelés és helyi csomagolás

```bash
# Tesztek futtatása
cargo test

# Release bináris fordítása
cargo build --release

# Közvetlen indítás (opcionálisan repo útvonallal és/vagy --portable kapcsolóval)
cargo run --release -- /eleresi/ut/repo
```

Meglévő helyi Cargo gyorsítótárral offline módban is fordítható:

```bash
cargo test --offline
cargo build --offline --release
```

Helyi Linux csomagok készítése (`.tar.xz`, portable `.tar.xz`, `.deb`, `.rpm`, valamint `appimagetool` megléte esetén `.AppImage`):

```bash
cargo build --release
./scripts/package-linux.sh
```

Az elkészült csomagok a `dist/` mappába kerülnek.

---

## Kísérő szerkesztő / IDE bővítmény: `dabzse/OmniGit`

Ha közvetlenül a kódszerkesztődben vagy IDE-dben is szinte ugyanazt a Git-élményt szeretnéd, nézd meg a **[dabzse/OmniGit](https://github.com/dabzse/OmniGit)** testvérprojektet (amely a **[BM_codium](https://github.com/dabzse/BM_codium)**-ban is megtalálható):

- **Interaktív SVG Git Gráf**: topológiai Bézier ág-sávok, virtualizált megjelenítés 10 000+ commithoz, és commit-részletek.
- **GitLens-stílusú kódelemzés**: beágyazott (inline) blame annotációk, sor melletti (gutter) commit-kor hőtérkép, részletes hover kártyák és CodeLens szerzői összesítés.
- **Diff és részleges stage**: egységes és egymás melletti (side-by-side) diff, fájl-, hunk- és sorszintű stage.
- **Vizuális Interaktív Rebase**: fogd-és-vidd (drag-and-drop) commit-átrendezés `pick`, `reword`, `edit`, `squash`, `fixup` és `drop` műveletekkel.
- **Stash, Branch és Tag kezelés**: vizuális stash lista és patch-előnézet (apply, pop, drop), valamint ág/tag műveletek.
- **Közreműködői statisztikák és keresés**: szerzői aktivitás és azonnali szűrés üzenet, hash, szerző vagy branch alapján.

**Támogatott szerkesztők és platformok a `dabzse/OmniGit`-ben:**

- **VSCodium / [BM_codium](https://github.com/dabzse/BM_codium) / VS Code / Cursor / Devin / Antigravity** (TypeScript Extension & Webview)
- **JetBrains IDE-k** — IntelliJ IDEA, PyCharm, RustRover stb. (Kotlin / JCEF)
- **Visual Studio** — 2017, 2019, 2022+ (C# / WPF / WebView2)
- **Zed** (Rust / Wasm)
- **Eclipse** (Java / SWT Browser)
- **Sublime Text** 3 & 4 (Python)
- **Notepad++** (C++ / Win32)
- **Lapce** (Rust / WASI)
- **Lite-XL** (Lua)

---

## Szerző és licenc

Szerző: **Mihaly Nyilas**

Kettős licencelésű: **AGPL-3.0-or-later** vagy **kereskedelmi licenc** — lásd a [LICENSE.md](LICENSE.md) fájlt.
