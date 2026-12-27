//! ATLAS Shell Nativa — Icone Vettoriali Rasterizzate per il Menu System Tray (Desktop)
//!
//! ## Ruolo del modulo
//! Genera a runtime icone PNG/RGBA8 nitide **24×24 pixel** con anti-aliasing SDF
//! (Signed Distance Field) direttamente in memoria, senza aggiungere crate esterni
//! (`image`/`png`) né dipendere da file su disco.
//!
//! ## Compatibilità temi OS
//! - **Azioni neutre** (`Richiamo Rapido`, `Mostra / Nascondi`, `Riavvia`): grigio-blu
//!   bilanciato ad alto contrasto (`#2b5d73` / `#1b7ea1`) ben leggibile sia su menu
//!   chiari Windows 10/11 sia su temi scuri Linux/macOS.
//! - **Stati toggle** (`Avvio automatico PC`, `Scorciatoia globale`): ciano acceso
//!   (`#0ea5b7`) con pallino/segno attivo quando `enabled == true`, ardesia tenue
//!   (`#64748b`) quando `enabled == false`.
//! - **Uscita** (`Esci da ATLAS`): rosso corallo discreto (`#dc4a4a`).

use tauri::image::Image;

// ============================================================================
// 1. Costanti Tavolozza & Dimensione Canvas
// ============================================================================

/// Lato in pixel (quadrato 24×24) delle icone rasterizzate per i menu OS nativi.
const ICON_SIZE: usize = 24;

/// Colore RGBA di default (ciano profondo leggibile su temi chiari e scuri).
const COL_ACCENT: [u8; 4] = [14, 148, 172, 255];
/// Colore RGBA per toggle attivi (`ON`).
const COL_ON: [u8; 4] = [10, 168, 178, 255];
/// Colore RGBA per toggle disattivi (`OFF`).
const COL_OFF: [u8; 4] = [110, 128, 146, 255];
/// Colore RGBA per azione di chiusura definitiva (`Esci da ATLAS`).
const COL_DANGER: [u8; 4] = [218, 72, 72, 255];

// ============================================================================
// 2. Primitive Geometriche SDF con Anti-Aliasing
// ============================================================================

/// Canvas RGBA8 24×24 su cui sovrapporre tratti, cerchi e segmenti smussati.
struct IconCanvas {
    pixels: Vec<u8>,
}

impl IconCanvas {
    /// Crea una tela completamente trasparente.
    fn new() -> Self {
        Self {
            pixels: vec![0u8; ICON_SIZE * ICON_SIZE * 4],
        }
    }

    /// Compone un pixel con alpha blending src-over rispettando i bordi del canvas.
    fn blend_px(&mut self, x: usize, y: usize, color: [u8; 4], coverage: f32) {
        let a = (coverage.clamp(0.0, 1.0) * (color[3] as f32 / 255.0)).clamp(0.0, 1.0);
        if a <= 0.001 {
            return;
        }
        let idx = (y * ICON_SIZE + x) * 4;
        let dst_r = self.pixels[idx] as f32 / 255.0;
        let dst_g = self.pixels[idx + 1] as f32 / 255.0;
        let dst_b = self.pixels[idx + 2] as f32 / 255.0;
        let dst_a = self.pixels[idx + 3] as f32 / 255.0;

        let out_a = a + dst_a * (1.0 - a);
        if out_a <= 0.0001 {
            return;
        }
        let src_r = color[0] as f32 / 255.0;
        let src_g = color[1] as f32 / 255.0;
        let src_b = color[2] as f32 / 255.0;

        let out_r = (src_r * a + dst_r * dst_a * (1.0 - a)) / out_a;
        let out_g = (src_g * a + dst_g * dst_a * (1.0 - a)) / out_a;
        let out_b = (src_b * a + dst_b * dst_a * (1.0 - a)) / out_a;

        self.pixels[idx] = (out_r * 255.0).round().clamp(0.0, 255.0) as u8;
        self.pixels[idx + 1] = (out_g * 255.0).round().clamp(0.0, 255.0) as u8;
        self.pixels[idx + 2] = (out_b * 255.0).round().clamp(0.0, 255.0) as u8;
        self.pixels[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    /// Converte una distanza SDF al contorno in copertura pixel smussata (1 px AA).
    fn stroke_sdf(&mut self, color: [u8; 4], dist_fn: impl Fn(f32, f32) -> f32) {
        for y in 0..ICON_SIZE {
            for x in 0..ICON_SIZE {
                let d = dist_fn(x as f32 + 0.5, y as f32 + 0.5);
                let cov = (0.75 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_px(x, y, color, cov);
                }
            }
        }
    }

    /// Disegna un segmento anti-aliased da `(x1, y1)` a `(x2, y2)` con raggio `radius`.
    fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, radius: f32, color: [u8; 4]) {
        self.stroke_sdf(color, |px, py| {
            let dx = x2 - x1;
            let dy = y2 - y1;
            let len_sq = dx * dx + dy * dy;
            let t = if len_sq > 1e-6 {
                (((px - x1) * dx + (py - y1) * dy) / len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cx = x1 + t * dx;
            let cy = y1 + t * dy;
            ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - radius
        });
    }

    /// Disegna un arco circolare centrato in `center` con raggio `r` e angoli `angles = (a0, a1)`.
    fn arc(&mut self, center: (f32, f32), r: f32, angles: (f32, f32), thickness: f32, color: [u8; 4]) {
        let (cx, cy) = center;
        let (a0, a1) = angles;
        let steps = 28usize;
        let mut prev_x = cx + r * a0.cos();
        let mut prev_y = cy + r * a0.sin();
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let ang = a0 + (a1 - a0) * t;
            let nx = cx + r * ang.cos();
            let ny = cy + r * ang.sin();
            self.line(prev_x, prev_y, nx, ny, thickness, color);
            prev_x = nx;
            prev_y = ny;
        }
    }

    /// Disegna un rettangolo arrotondato vuoto con `rect = [x, y, w, h]`, raggio `rad` e bordo `thickness`.
    fn round_rect(&mut self, rect: [f32; 4], rad: f32, thickness: f32, color: [u8; 4]) {
        let [x, y, w, h] = rect;
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let hx = w * 0.5 - rad;
        let hy = h * 0.5 - rad;
        self.stroke_sdf(color, |px, py| {
            let qx = (px - cx).abs() - hx;
            let qy = (py - cy).abs() - hy;
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            let inside = qx.max(qy).min(0.0);
            (outside + inside - rad).abs() - thickness
        });
    }

    /// Disegna un cerchio pieno centrato in `(cx, cy)` di raggio `r`.
    fn dot(&mut self, cx: f32, cy: f32, r: f32, color: [u8; 4]) {
        self.stroke_sdf(color, |px, py| ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r);
    }

    /// Converte il buffer RGBA in un'immagine `tauri::image::Image` autonoma.
    fn into_image(self) -> Image<'static> {
        Image::new_owned(self.pixels, ICON_SIZE as u32, ICON_SIZE as u32)
    }
}

// ============================================================================
// 3. Costruttori Pubblici delle Icone Tray
// ============================================================================

/// Icona fulmine/scintilla per **`Richiamo Rapido (Overlay)`**.
pub(crate) fn overlay_icon() -> Image<'static> {
    let mut c = IconCanvas::new();
    // Fulmine stilizzato coerente con il comando di apertura istantanea.
    c.line(13.5, 3.0, 6.5, 13.0, 0.85, COL_ACCENT);
    c.line(6.5, 13.0, 12.2, 13.0, 0.85, COL_ACCENT);
    c.line(12.2, 13.0, 10.5, 21.0, 0.85, COL_ACCENT);
    c.line(10.5, 21.0, 17.5, 10.8, 0.85, COL_ACCENT);
    c.line(17.5, 10.8, 12.0, 10.8, 0.85, COL_ACCENT);
    c.line(12.0, 10.8, 13.5, 3.0, 0.85, COL_ACCENT);
    c.into_image()
}

/// Icona finestra applicativa per **`Mostra / Nascondi ATLAS`**.
pub(crate) fn toggle_window_icon() -> Image<'static> {
    let mut c = IconCanvas::new();
    c.round_rect([3.5, 5.0, 17.0, 14.0], 2.5, 0.75, COL_ACCENT);
    c.line(3.5, 9.0, 20.5, 9.0, 0.65, COL_ACCENT);
    c.dot(7.0, 7.0, 0.85, COL_ACCENT);
    c.dot(10.0, 7.0, 0.85, COL_ACCENT);
    c.dot(12.0, 14.0, 2.2, COL_ACCENT);
    c.into_image()
}

/// Icona razzo/spunta per **`Avvio automatico PC`** (ciano se attivo, ardesia se spento).
pub(crate) fn autostart_icon(enabled: bool) -> Image<'static> {
    let mut c = IconCanvas::new();
    let col = if enabled { COL_ON } else { COL_OFF };
    c.arc((12.0, 12.0), 7.2, (0.0, std::f32::consts::TAU), 0.7, col);
    if enabled {
        // Segno di spunta interno quando l'avvio automatico è attivo.
        c.line(8.6, 12.3, 11.0, 14.8, 0.85, col);
        c.line(11.0, 14.8, 15.8, 9.6, 0.85, col);
    } else {
        // Freccia di avvio verticale discreta quando disattivato.
        c.line(12.0, 8.2, 12.0, 15.8, 0.75, col);
        c.line(9.0, 11.2, 12.0, 8.2, 0.75, col);
        c.line(15.0, 11.2, 12.0, 8.2, 0.75, col);
    }
    c.into_image()
}

/// Icona tastiera per **`Scorciatoia globale`** (ciano con spunta se attiva, ardesia se spenta).
pub(crate) fn hotkey_icon(enabled: bool) -> Image<'static> {
    let mut c = IconCanvas::new();
    let col = if enabled { COL_ON } else { COL_OFF };
    c.round_rect([3.0, 6.0, 18.0, 12.0], 2.2, 0.75, col);
    // Riga superiore di tasti.
    for x in [6.5, 9.5, 12.5, 15.5, 17.8] {
        c.dot(x, 10.0, 0.7, col);
    }
    // Barra spaziatrice inferiore.
    c.line(7.5, 14.2, 16.5, 14.2, 0.75, col);
    if enabled {
        c.dot(18.5, 6.5, 2.1, col);
    }
    c.into_image()
}

/// Icona freccia circolare per **`Riavvia / Reset cache`**.
pub(crate) fn restart_icon() -> Image<'static> {
    let mut c = IconCanvas::new();
    let pi = std::f32::consts::PI;
    c.arc((12.0, 12.0), 6.8, (-pi * 0.75, pi * 0.9), 0.85, COL_ACCENT);
    // Punta della freccia in alto a sinistra.
    let tip_x = 12.0 + 6.8 * (-pi * 0.75).cos();
    let tip_y = 12.0 + 6.8 * (-pi * 0.75).sin();
    c.line(tip_x, tip_y, tip_x + 3.8, tip_y + 0.3, 0.8, COL_ACCENT);
    c.line(tip_x, tip_y, tip_x + 0.4, tip_y + 3.8, 0.8, COL_ACCENT);
    c.into_image()
}

/// Icona pulsante power in rosso corallo per **`Esci da ATLAS`**.
pub(crate) fn quit_icon() -> Image<'static> {
    let mut c = IconCanvas::new();
    let pi = std::f32::consts::PI;
    c.arc((12.0, 12.5), 6.5, (-pi * 0.25, pi * 1.25), 0.85, COL_DANGER);
    c.line(12.0, 4.5, 12.0, 11.5, 0.85, COL_DANGER);
    c.into_image()
}
