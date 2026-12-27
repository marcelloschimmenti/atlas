/**
 * ATLAS Frontend — Scanner QR Nativo a Zero Dipendenze (Fase 47)
 *
 * Usa l'API Web `BarcodeDetector` (disponibile su Chromium/Android WebView/Edge)
 * per leggere codici QR **Matter (`MT:...`)**, Wi-Fi ospiti o link da un file
 * immagine o fotogramma fotocamera, senza installare librerie esterne a pagamento.
 */

// ============================================================================
// 1. Tipi & Rilevamento Supporto Browser
// ============================================================================

interface BarcodeDetectorResult {
  rawValue?: string;
}

interface BarcodeDetectorLike {
  detect(source: ImageBitmapSource): Promise<BarcodeDetectorResult[]>;
}

type BarcodeDetectorCtor = new (opts?: { formats?: string[] }) => BarcodeDetectorLike;

/** Restituisce `true` se il runtime corrente espone l'API nativa `BarcodeDetector`. */
export function isBarcodeScannerSupported(): boolean {
  return (
    typeof window !== "undefined" &&
    "BarcodeDetector" in window &&
    typeof (window as unknown as { BarcodeDetector?: BarcodeDetectorCtor }).BarcodeDetector ===
      "function"
  );
}

// ============================================================================
// 2. Decodifica QR da Immagine
// ============================================================================

/**
 * Decodifica il primo codice QR leggibile da un `File` o `Blob` immagine.
 * Restituisce `null` se non trovato o se il browser non supporta `BarcodeDetector`.
 */
export async function scanQrFromImageFile(file: File | Blob): Promise<string | null> {
  if (!isBarcodeScannerSupported()) {
    return null;
  }
  const Ctor = (window as unknown as { BarcodeDetector: BarcodeDetectorCtor }).BarcodeDetector;
  const detector = new Ctor({ formats: ["qr_code"] });
  const bitmap = await createImageBitmap(file);
  try {
    const results = await detector.detect(bitmap);
    const val = results.find((r) => typeof r.rawValue === "string" && r.rawValue.trim().length > 0);
    return val?.rawValue?.trim() ?? null;
  } finally {
    bitmap.close();
  }
}
