/**
 * ATLAS HUD Frontend - Suite Test End-to-End Playwright (Fase 19)
 *
 * Ruolo del modulo:
 * Verifica in browser Chromium reale (sia Desktop sia Mobile) i flussi utente chiave
 * dell'HUD ATLAS servito in isolamento con `BrowserPreviewTransport`:
 * 1. Onboarding guidato al primo avvio (4 passaggi fino alla scelta città meteo);
 * 2. Avvio HUD pulito, nucleo olografico, cambio tema Chiaro / Scuro / Auto in
 *    `AppearanceModal` e verifica della griglia responsive a 2 colonne su mobile;
 * 3. Abilitazione AI Locale (Ollama) in `ApiKeysModal`, sblocco chat, invio prompt,
 *    allineamento geometrico dei pulsanti input, minimizzazione (`btn-restore-chat`)
 *    e apertura delle tab evolutive (RAG Documenti, Tool MCP, Standard Aperti, Mesh/Plugin);
 * 4. Flussi quotidiani: Meteo HUD, Centro Notifiche, Voci TTS / Whisper STT, Studio e Backup.
 *
 * Dipendenze: `@playwright/test` (`expect`, `test`, `Page`).
 * Vincoli & isolamento:
 * - Non richiede chiavi API reali né backend Python/Tauri attivi grazie a `ATLAS_E2E_PREVIEW=1`.
 * - I test successivi al primo saltano l'onboarding iniettando `atlas_onboarding_done = "1"`
 *   prima del caricamento pagina per evitare interferenze tra scenari indipendenti.
 */

import { expect, test, type Page } from "@playwright/test";

// ============================================================================
// 1. Helper Modali & Menu HUD
// ============================================================================

/**
 * Inietta il flag di onboarding completato in `localStorage` prima del primo script di pagina.
 * Consente ai test non dedicati all'onboarding di aprire direttamente l'HUD principale.
 *
 * @param page - Istanza Playwright della scheda browser corrente.
 */
async function skipOnboardingForExistingSpecs(page: Page): Promise<void> {
  await page.addInitScript(() => {
    window.localStorage.setItem("atlas_onboarding_done", "1");
  });
}

/**
 * Chiude la modale Chiavi API che si apre automaticamente su un profilo privo di chiavi.
 * Attende esplicitamente la scomparsa dal DOM (`toHaveCount(0)`) prima di proseguire.
 *
 * @param page - Istanza Playwright della scheda browser corrente.
 */
async function dismissInitialSettingsOnCleanBoot(page: Page): Promise<void> {
  const modal = page.locator("#settings-modal");
  await expect(modal).toBeVisible({ timeout: 10_000 });
  await page.click("#btn-cancel-settings");
  await expect(modal).toHaveCount(0);
}

// ============================================================================
// 2. Suite E2E Interfaccia & Flussi Principali ATLAS
// ============================================================================

test.describe("ATLAS HUD E2E", () => {
  // Verifica la sequenza completa del wizard al primo avvio assoluto (nessun flag in localStorage).
  test("onboarding guidato al primo avvio", async ({ page }) => {
    await page.goto("/");
    const onboarding = page.locator("#onboarding-modal");
    await expect(onboarding).toBeVisible({ timeout: 10_000 });
    // Step 1 -> Step 2 (scelta provider/cervello AI)
    await page.click("#btn-onboarding-next");
    await expect(onboarding).toContainText("Configura il cervello AI");
    // Step 2 -> Step 3 (riconoscimento vocale Whisper STT offline)
    await page.click("#btn-onboarding-next");
    await expect(onboarding).toContainText("Whisper STT");
    // Step 3 -> Step 4 (configurazione città meteo) e chiusura definitiva
    await page.click("#btn-onboarding-next");
    await expect(page.locator("#onboarding-city-input")).toBeVisible();
    await page.click("#btn-onboarding-finish");
    await expect(onboarding).toHaveCount(0);
  });

  // Verifica rendering base dell'HUD, commutazione dei tre temi e layout responsive mobile.
  test("avvio HUD, tema Chiaro/Scuro/Auto e layout mobile", async ({ page, isMobile }) => {
    await skipOnboardingForExistingSpecs(page);
    await page.goto("/");
    await dismissInitialSettingsOnCleanBoot(page);

    // Nucleo animato e input inferiore presenti all'avvio senza chat espansa.
    await expect(page.locator(".orb-canvas")).toBeVisible();
    await expect(page.locator("#chat-input")).toBeVisible();

    // Pulsante Modalità TV spostato in alto a sinistra accanto a Live; sottomenu Sistema snellito.
    await expect(page.locator(".hud-left-sub-row #btn-toggle-tv-mode")).toBeVisible();

    // Apertura Aspetto da Menu Widget -> Sistema -> Impostazioni -> Aspetto.
    await page.click("#btn-widgets-menu");
    await page.click("#btn-system-submenu");
    await expect(page.locator("#system-submenu-dropdown")).toContainText("Configurazione");
    await expect(page.locator("#system-submenu-dropdown")).not.toContainText("Guida iniziale");
    await expect(page.locator("#system-submenu-dropdown")).not.toContainText("Modalità TV");
    await expect(page.locator("#system-submenu-dropdown")).not.toContainText("Richiamo rapido");
    await expect(page.locator("#system-submenu-dropdown")).not.toContainText("Avvio automatico PC");
    await expect(page.locator("#system-submenu-dropdown")).not.toContainText("Scorciatoia globale");
    await page.click("#btn-settings-submenu");
    await page.click("#btn-open-themes");
    await expect(page.locator("#theme-modal")).toBeVisible();
    // Controllo accessibilità ARIA sul dialog modale.
    await expect(page.locator("#theme-modal [role='dialog']")).toHaveAttribute("aria-modal", "true");

    if (isMobile) {
      // Su viewport <= 600px le card modalità tema devono risultare esattamente su 2 colonne CSS.
      const cols = await page.locator("#mode-grid").evaluate((el) => {
        return getComputedStyle(el).gridTemplateColumns.trim().split(/\s+/).length;
      });
      expect(cols).toBe(2);
    }

    // Commuta tema su Chiaro e salva (verifica presenza classe `mode-light` su `<body>`).
    await page.locator("#mode-grid .mode-card").filter({ has: page.locator("strong", { hasText: /^Chiaro$/ }) }).click();
    await expect(page.locator("body")).toHaveClass(/mode-light/);
    await page.click("#btn-save-themes");
    await expect(page.locator("#theme-modal")).toHaveCount(0);

    // Commuta su Auto e poi torna su Scuro verificando la rimozione di `mode-light`.
    await page.click("#btn-widgets-menu");
    await page.click("#btn-system-submenu");
    await page.click("#btn-settings-submenu");
    await page.click("#btn-open-themes");
    await page.locator("#mode-grid .mode-card").filter({ has: page.locator("strong", { hasText: /^Auto$/ }) }).click();
    await page.locator("#mode-grid .mode-card").filter({ has: page.locator("strong", { hasText: /^Scuro$/ }) }).click();
    await expect(page.locator("body")).not.toHaveClass(/mode-light/);
    await page.click("#btn-save-themes");
  });

  // Verifica percorso AI locale, ciclo di vita finestra chat, allineamento barra input e tab evolute.
  test("configurazione AI Locale, invio chat, riduci/ripristina e modali Fasi 15-19", async ({ page }) => {
    await skipOnboardingForExistingSpecs(page);
    await page.goto("/");

    // La modale Chiavi API si apre automaticamente al primo avvio senza chiavi.
    const settingsModal = page.locator("#settings-modal");
    await expect(settingsModal).toBeVisible({ timeout: 10_000 });

    // Abilita l'AI locale e lancia il probe connessione per mostrare guida e metadati diagnosi.
    await page.locator(".local-ai-toggle input[type='checkbox']").check();
    await page.click("button:has-text('Verifica Connessione')");
    await expect(page.locator(".local-ai-guide-box")).toBeVisible();
    await expect(page.locator(".local-ai-probe-meta").first()).toBeVisible();
    await page.click("#btn-save-settings");
    await expect(settingsModal).toHaveCount(0);

    // Invia un prompt in chat -> chat full-screen -> verifica badge stadio AI.
    const input = page.locator("#chat-input");
    await expect(input).toBeEnabled();
    await input.fill("Verifica stato sistema e documenti");
    await page.click("#btn-send-chat");
    await expect(page.locator("#chat-card")).toBeVisible();
    await expect(page.locator("#chat-messages")).toContainText("Verifica stato sistema e documenti");
    await expect(page.locator(".msg-ai-stage-badge").first()).toBeVisible();
    await expect(page.locator("#chat-ai-stage-pill")).toBeVisible();

    // Verifica allineamento e altezza uniforme dei 3 pulsanti barra chat (Studio, Microfono, Invia)
    // con tolleranza massima di 1px per assorbire arrotondamenti sub-pixel / DPR.
    const studioBox = await page.locator("#btn-studio-vision-inline").boundingBox();
    const micBox = await page.locator("#btn-mic-inline").boundingBox();
    const sendBox = await page.locator("#btn-send-chat").boundingBox();
    expect(studioBox && micBox && sendBox).toBeTruthy();
    expect(Math.abs(studioBox!.height - sendBox!.height)).toBeLessThanOrEqual(1);
    expect(Math.abs(micBox!.height - sendBox!.height)).toBeLessThanOrEqual(1);
    expect(Math.abs(studioBox!.y - sendBox!.y)).toBeLessThanOrEqual(1);
    expect(Math.abs(micBox!.y - sendBox!.y)).toBeLessThanOrEqual(1);

    // Ciclo riduci a pillola -> ripristina finestra chat -> chiudi chat.
    await page.click("#btn-minimize-chat");
    await expect(page.locator("#btn-restore-chat")).toBeVisible();
    await page.click("#btn-restore-chat");
    await expect(page.locator("#chat-card")).toBeVisible();
    await page.click("#btn-close-chat");

    // Verifica tab evolutivi principali dentro Strumenti (Hub Conoscenza -> RAG, Centro Ops -> Tool MCP, Workspace -> Standard Aperti).
    await page.click("#btn-widgets-menu");
    await page.click("#btn-tools-submenu");
    await page.locator("#tools-submenu-dropdown button").filter({ hasText: "Hub Conoscenza" }).click();
    await expect(page.locator("#knowledge-modal")).toBeVisible();
    await page.locator("#knowledge-modal button[role='tab']").filter({ hasText: "RAG Documenti" }).click();
    await expect(page.locator("#knowledge-modal")).toContainText("Indicizza Cartelle");
    await page.locator("#knowledge-modal button[aria-label='Chiudi']").click();

    await page.click("#btn-widgets-menu");
    await page.click("#btn-tools-submenu");
    await page.locator("#tools-submenu-dropdown button").filter({ hasText: "Centro Ops" }).click();
    await expect(page.locator("#ops-modal")).toBeVisible();
    await expect(page.locator("#ops-tailscale-card")).toBeVisible();
    await page.locator("#ops-modal button[role='tab']").filter({ hasText: "Tool MCP" }).click();
    await expect(page.locator("#ops-modal")).toContainText("Aggiungi Server MCP");
    await page.locator("#ops-modal button[aria-label='Chiudi']").click();

    await page.click("#btn-widgets-menu");
    await page.click("#btn-tools-submenu");
    await page.locator("#tools-submenu-dropdown button").filter({ hasText: "Workspace" }).click();
    await expect(page.locator("#workspace-modal")).toBeVisible();
    await page.locator("#workspace-modal button:has-text('Standard Aperti')").click();
    await expect(page.locator("#workspace-modal")).toContainText("CalDAV");
    await page.locator("#workspace-modal button[aria-label='Chiudi']").click();

    // Verifica Info -> ATLAS Mesh (scansione mDNS) & Plugin Utente Esterni JSON.
    await page.click("#btn-widgets-menu");
    await page.click("#btn-system-submenu");
    await page.click("#btn-open-info");
    await expect(page.locator("#system-modal")).toBeVisible();
    await expect(page.locator("#system-modal")).toContainText("ATLAS MESH");
    await expect(page.locator("#btn-scan-mesh-mdns")).toBeVisible();
    await expect(page.locator("#system-modal")).toContainText("PLUGIN UTENTE ESTERNI JSON");
    await page.locator("#system-modal button[aria-label='Chiudi']").click();
  });

  // Smoke test dei widget e delle impostazioni usate più frequentemente nell'uso quotidiano.
  test("flussi quotidiani: Meteo HUD, Notifiche, Voci, Studio e Backup", async ({ page }) => {
    await skipOnboardingForExistingSpecs(page);
    await page.goto("/");

    // Sblocca rapidamente l'HUD abilitando l'AI locale.
    const settingsModal = page.locator("#settings-modal");
    await expect(settingsModal).toBeVisible({ timeout: 10_000 });
    await page.locator(".local-ai-toggle input[type='checkbox']").check();
    await page.click("#btn-save-settings");
    await expect(settingsModal).toHaveCount(0);

    // 1. Pillola Meteo HUD -> modale Meteo con ricerca città e refresh.
    const weatherMini = page.locator("#weather-mini");
    await expect(weatherMini).toBeVisible();
    await weatherMini.click();
    await expect(page.locator("#weather-modal")).toBeVisible();
    await page.click("#btn-toggle-weather-search");
    await expect(page.locator("#weather-city-input")).toBeVisible();
    await page.click("#btn-weather-refresh");
    await page.locator("#weather-modal button[aria-label='Chiudi']").click();

    // 2. Centro Notifiche (apertura e richiusura menu a tendina).
    await page.click("#btn-notifications");
    await expect(page.locator("#notif-dropdown")).toBeVisible();
    await page.click("#btn-notifications");

    // 3. Modale Voci TTS (Sistema -> Impostazioni -> Voci) con verifica riquadro voce locale Whisper STT.
    await page.click("#btn-widgets-menu");
    await page.click("#btn-system-submenu");
    await page.click("#btn-settings-submenu");
    await page.click("#btn-open-voices");
    await expect(page.locator("#voice-modal")).toBeVisible();
    await expect(page.locator("#voice-list")).toContainText("Attiva");
    await expect(page.locator("#local-voice-box")).toBeVisible();
    await expect(page.locator("#local-voice-box")).toContainText("Whisper STT");
    await expect(page.locator("#local-voice-models-catalog")).toBeVisible();
    await expect(page.locator("#local-voice-models-catalog")).toContainText("Whisper Base");
    await page.locator("#voice-modal button[aria-label='Chiudi']").click();

    // 4. Modale Studio (Widget -> Strumenti -> Studio).
    await page.click("#btn-widgets-menu");
    await page.click("#btn-tools-submenu");
    await page.locator("#tools-submenu-dropdown button").filter({ hasText: "Studio" }).click();
    await expect(page.locator("#studio-modal")).toBeVisible();
    await expect(page.locator("#studio-modal")).toContainText(/Visione/i);
    await page.locator("#studio-modal button[aria-label='Chiudi']").click();

    // 5. Modale Backup (Sistema -> Impostazioni -> Backup).
    await page.click("#btn-widgets-menu");
    await page.click("#btn-system-submenu");
    await page.click("#btn-settings-submenu");
    await page.click("#btn-open-storage");
    await expect(page.locator("#storage-modal")).toBeVisible();
    await expect(page.locator("#storage-modal")).toContainText("ARCHIVIO & SICUREZZA LOCALE");
    await expect(page.locator("#storage-webdav-card")).toBeVisible();
    await page.locator("#storage-modal button[aria-label='Chiudi']").click();
  });

  // Verifica E2E delle funzionalità domotica v7.1–v7.5 (dashboard kWh, modelli, temp amb/disp, rinomina, connettori).
  test("domotica v7.5: dashboard kWh, modelli, temp amb/disp, rinomina e catalogo connettori", async ({ page }) => {
    await skipOnboardingForExistingSpecs(page);
    await page.goto("/");

    const settingsModal = page.locator("#settings-modal");
    await expect(settingsModal).toBeVisible({ timeout: 10_000 });
    await page.locator(".local-ai-toggle input[type='checkbox']").check();
    await page.click("#btn-save-settings");
    await expect(settingsModal).toHaveCount(0);

    await page.click("#btn-widgets-menu");
    await page.click("#btn-tools-submenu");
    await page.locator("#tools-submenu-dropdown button").filter({ hasText: "Domotica" }).click();
    const modal = page.locator("#smarthomeModal");
    await expect(modal).toBeVisible();

    // Dashboard energia kWh + grafico SVG 7 giorni + barra carico contatore
    const energyBox = page.locator("#smarthome-energy-dashboard");
    await expect(energyBox).toBeVisible();
    await expect(energyBox).toContainText("Oggi:");
    await expect(energyBox).toContainText("7gg:");
    await expect(energyBox).toContainText("Carico contatore");
    await expect(energyBox.locator(".smarthome-energy-chart svg")).toBeVisible();

    // Modello esatto + distinzione Temp. disp. vs Temp. amb.
    await expect(modal).toContainText("Shelly 1PM Gen3");
    await expect(modal).toContainText("Temp. disp.: 41.4°C");
    await expect(modal).toContainText("Temp. amb.: 20.5°C");

    // Rinomina inline dispositivo
    await modal.locator("button[aria-label='Rinomina Luce Soggiorno']").click();
    const renameInput = modal.locator(".smarthome-rename-form input[type='text']").first();
    await expect(renameInput).toBeVisible();
    await renameInput.fill("Sala Principale");
    await modal.locator(".smarthome-rename-form button[type='submit']").click();
    await expect(modal).toContainText("Sala Principale");

    // Tab Dispositivi & Hub -> Modalità Semplice 1-clic, soglie energia & connettori avanzati collassabili
    await modal.locator("button").filter({ hasText: "Dispositivi & Hub" }).click();
    await expect(page.locator("#smarthome-easy-setup")).toBeVisible();
    await expect(page.locator("#smarthome-easy-setup")).toContainText("Collega Hue");
    await expect(page.locator("#smarthome-easy-setup")).toContainText("Apri Login HA");
    await expect(page.locator("#smarthome-matter-card")).toBeVisible();
    await expect(page.locator("#smarthome-matter-card")).toContainText("Collega Matter");
    await expect(page.locator("#smarthome-solar-3em-card")).toBeVisible();
    await expect(page.locator("#smarthome-media-lan-card")).toBeVisible();
    await expect(modal).toContainText("Soglia contatore");
    await expect(modal).toContainText("Tariffa energia");
    await expect(modal).toContainText("Alert temp. chip");
    await modal.locator("button").filter({ hasText: "Connettori Cloud Avanzati" }).click();
    await expect(page.locator("#smarthome-connectors-section")).toBeVisible();

    await page.locator("#smarthomeModal button[aria-label='Chiudi']").click();
  });

  // Verifica E2E della card OpenRouter OAuth PKCE (v7.8.1): link fallback e feedback inline senza scroll.
  test("openrouter oauth card: avvio, link fallback e feedback inline", async ({ page }) => {
    await skipOnboardingForExistingSpecs(page);
    await page.goto("/");

    const settingsModal = page.locator("#settings-modal");
    await expect(settingsModal).toBeVisible({ timeout: 10_000 });
    await expect(page.locator("#searxng-config-card")).toBeVisible();
    const orCard = page.locator("#openrouter-oauth-card");
    await expect(orCard).toBeVisible();
    await expect(orCard).toContainText("Accedi con OpenRouter");

    // In BrowserPreviewTransport non si apre una tab reale bloccata: verifichiamo
    // l'apparizione immediata del link di fallback e del messaggio inline nella card.
    await page.evaluate(() => {
      window.open = () => null;
    });
    await orCard.getByRole("button", { name: /Accedi con OpenRouter/i }).click();
    await expect(orCard.getByRole("link", { name: /openrouter\.ai\/auth/i })).toBeVisible();
    await expect(orCard).toContainText(/incolla qui sotto/i);

    const codeInput = orCard.locator("input[placeholder*='URL ritorno']");
    await codeInput.fill("http://127.0.0.1:47821/?code=demo_e2e_123");
    await orCard.getByRole("button", { name: /Completa Accesso/i }).click();
    await expect(orCard).toContainText(/Connesso/i);
  });

  // Verifica E2E estesa Fase 48: Routine & Focus e Hub Conoscenza si aprono senza errori.
  test("routine & focus e hub conoscenza: apertura modali e controlli base", async ({ page }) => {
    await skipOnboardingForExistingSpecs(page);
    await page.goto("/");

    const settingsModal = page.locator("#settings-modal");
    await expect(settingsModal).toBeVisible({ timeout: 10_000 });
    await page.locator(".local-ai-toggle input[type='checkbox']").check();
    await page.click("#btn-save-settings");
    await expect(settingsModal).toHaveCount(0);

    await page.click("#btn-widgets-menu");
    await page.click("#btn-tools-submenu");
    await page.locator("#tools-submenu-dropdown button").filter({ hasText: /Routine/i }).click();
    const routineModal = page.locator("#routines-modal");
    await expect(routineModal).toBeVisible();
    await routineModal.locator("button[aria-label='Chiudi']").click();

    await page.click("#btn-widgets-menu");
    await page.click("#btn-tools-submenu");
    await page.locator("#tools-submenu-dropdown button").filter({ hasText: /Hub Conoscenza/i }).click();
    const hubModal = page.locator("#knowledge-modal");
    await expect(hubModal).toBeVisible();
    await expect(page.locator("#obsidian-vault-card")).toBeVisible();
    await expect(page.locator("#paperless-docs-card")).toBeVisible();
    await hubModal.locator("button[aria-label='Chiudi']").click();
  });
});
