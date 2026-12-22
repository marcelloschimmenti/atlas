# ATLAS — Script Multipiattaforma & Automazione CI/CD (`scripts/`)

Questa cartella raccoglie tutti gli script operativi di **ATLAS** suddivisi per responsabilità logica. Gli stessi script vengono usati sia in locale (Windows, Linux, macOS) sia nelle pipeline GitHub Actions ([`tauri-check.yml`](../.github/workflows/tauri-check.yml) e [`release.yml`](../.github/workflows/release.yml)), eliminando duplicazioni tra YAML e ambienti di sviluppo.

> **Line ending:** tutti i file `.sh` e `.mjs` usano `LF` (`\n`), mentre `.ps1` e `.bat` usano `CRLF` (`\r\n`) come imposto da [`.gitattributes`](../.gitattributes).

---

## 1. Struttura delle Cartelle

```text
scripts/
├── start/         Avvio rapido dell'ambiente di sviluppo
├── check/         Verifiche di qualità, lint, test Rust/Apple/E2E
├── build/         Compilazione pacchetti nativi multipiattaforma
├── release/       Gestione SemVer e pubblicazione GitHub Release
└── maintenance/   Diagnostica ambiente, pulizia sicura e utility ADB
```

---

## 2. Guida Rapida

### Avvio Sviluppo (`scripts/start/`)

| Script | Piattaforme | Scopo |
| :--- | :--- | :--- |
| `dev.mjs` | Win / Linux / macOS | Launcher unificato (`--mode tauri\|ui\|preview\|android\|ios`). |
| `start.sh` | Linux / macOS | Wrapper POSIX rapido per `dev.mjs`. |
| `start.ps1` | Windows PowerShell | Wrapper PowerShell (`-Mode tauri\|ui\|preview\|android`). |
| `start.bat` | Windows doppio-click | Avvio immediato con un doppio clic. |

Esempi: `npm start`, `npm run start:ui`, `node scripts/start/dev.mjs --mode preview`.

### Verifiche & Test (`scripts/check/`)

| Script | Usato in CI | Scopo |
| :--- | :---: | :--- |
| `check-all.mjs` | Locale | Runner multipiattaforma (`--all`, `--frontend`, `--rust`, `--e2e`, `--install`, `--skip-slm`). |
| `frontend.sh` | Sì | `npm ci`, `tsc --noEmit`, build UI Tauri e dry-run Android / iOS. |
| `rust.sh` | Sì | Dipendenze Linux opzionali, `clippy --all-targets -- -D warnings`, check `embedded-slm` e `cargo test`. |
| `apple.sh` | Sì | `clippy` desktop macOS + staticlib `aarch64-apple-ios`. |
| `e2e.sh` | Sì | Build UI, installazione opzionale Chromium (`ATLAS_INSTALL_BROWSERS=1`) e test Playwright. |

Esempi: `npm run check:all`, `npm run check:frontend`, `npm run check:rust`.

### Build Nativi (`scripts/build/`)

| Script | Piattaforma | Output |
| :--- | :--- | :--- |
| `windows.ps1` | Windows | `dists/windows/Atlas-Windows-v<VER>-Setup.{exe,msi}` |
| `linux.sh` | Linux | `dists/linux/Atlas-Linux-v<VER>-{amd64.deb,x86_64.rpm,x86_64.AppImage}` |
| `apple.sh` | macOS | `dists/macos/Atlas-macOS-v<VER>-arm64.dmg` e `dists/ios/Atlas-iOS-unsigned-v<VER>.ipa` |
| `android.sh` | Linux / CI | Setup SDK/NDK + `dists/android/Atlas-Android-FireTV-Auto-v<VER>.apk` firmato |
| `vega.sh` | Linux / CI | `dists/vega/Atlas-VegaOS-Kit-v<VER>.tar.gz` (ARM64 + bridge C++17 + UI) |

> **Regola ATLAS:** in sviluppo non generare pacchetti locali in `dists/`; le distribuzioni ufficiali vengono compilate da GitHub Actions al push di un singolo tag SemVer `vX.Y.Z`.

### Release & Versioning (`scripts/release/`)

| Script | Usato in CI | Scopo |
| :--- | :---: | :--- |
| `set-version.mjs` | Sì | `--tauri-only --github-output` in CI, oppure `--all` per allineare tutti i manifest del repository. |
| `prepare-release.sh` | Sì | Libera artefatti scaduti e crea la bozza GitHub Release per il tag. |
| `upload-assets.sh` | Sì | Upload su GitHub Release con retry automatico (3 tentativi + backoff). |
| `publish-release.sh` | Sì | Verifica presenza asset e pubblica la release come `latest`. |

### Manutenzione & Android ADB (`scripts/maintenance/`)

| Script | Scopo |
| :--- | :--- |
| `doctor.mjs` | Verifica strumenti obbligatori/opzionali (`node`, `npm`, `git`, `rustc`, `cargo`, `gh`, `actionlint`, `adb`, `java`, `ollama` + API `:11434`). |
| `clean.mjs` | Pulizia sicura di cartelle rigenerabili (`--dry-run`, `--target`, `--deps`, `--all`). |
| `android-adb.mjs` | Azioni rapide su dispositivo Android/Fire TV/Auto (`devices`, `info`, `install`, `start`, `logs`, `screenshot`). |

Esempi: `npm run doctor`, `node scripts/maintenance/clean.mjs --dry-run`, `npm run adb -- devices`.
