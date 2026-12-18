# ATLAS su Amazon Vega OS (Kepler)

Questa cartella contiene il bridge nativo C++17 e il manifest per eseguire **ATLAS** sui dispositivi Amazon di nuova generazione basati su **Vega OS** (Fire TV Stick e Fire TV basati su Linux/Kepler, senza runtime Android).

## Architettura Condivisa (100% Gratuita, Zero CORS)

- **UI Web / TV 10-foot:** riutilizza direttamente il bundle `frontend/dist` (React 19 + TypeScript + `mode-tv` D-pad auto-attivata da [tvNavigation.ts](../../frontend/src/core/tvNavigation.ts)).
- **Trasporto Frontend:** [vegaTransport.ts](../../frontend/src/core/vegaTransport.ts) intercetta automaticamente `window.__ATLAS_VEGA_BRIDGE__` / User-Agent `Kepler` / `VegaOS`.
- **Motore Condiviso:** il crate Rust [`atlas-ffi`](../../src-tauri/crates/atlas-ffi/Cargo.toml) espone [`atlas_ffi.h`](../../src-tauri/crates/atlas-ffi/include/atlas_ffi.h) e compila la libreria statica `libatlas_ffi.a`, collegata dal wrapper RAII [`AtlasVegaTurboModule.cpp`](cpp/AtlasVegaTurboModule.cpp).

## Prerequisiti

1. Toolchain Rust con target ARM64 Vega/Linux:

   ```bash
   rustup target add aarch64-unknown-linux-gnu
   ```

2. Amazon **Vega SDK / Kepler CLI** (gratuito su Amazon Developer Portal).

## Compilazione del Core Statico e Collegamento

1. Compilare la UI e la libreria statica Rust:

   ```bash
   npm run build:ui:tauri
   cargo build --manifest-path src-tauri/crates/atlas-ffi/Cargo.toml --release --target aarch64-unknown-linux-gnu
   ```

2. Nel progetto Kepler SDK, includere:
   - `frontend/dist/` come asset WebView/UI.
   - `src-tauri/crates/atlas-ffi/include/atlas_ffi.h` negli include path C++.
   - `integrations/vega-os/cpp/AtlasVegaTurboModule.h` e `AtlasVegaTurboModule.cpp`.
   - `target/aarch64-unknown-linux-gnu/release/libatlas_ffi.a` nel linker CMake del TurboModule.
3. Registrare `window.__ATLAS_VEGA_BRIDGE__` nella WebView Vega delegando ciascuna chiamata JSON ai metodi di `atlas::vega::AtlasVegaTurboModule`.
