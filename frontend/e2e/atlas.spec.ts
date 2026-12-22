/**
 * ATLAS HUD Frontend - Suite Test End-to-End Playwright (Fase 19)
 *
 * Verifica in browser reale:
 * 1) Avvio HUD, nucleo animato, saluto iniziale e barra prompt inferiore;
 * 2) Cambio tema Chiaro / Scuro / Auto in `AppearanceModal` e griglia a 2 colonne su mobile;
 * 3) Abilitazione AI Locale (Ollama) in `ApiKeysModal`, sblocco chat, invio prompt,
 *    minimizzazione (`chat-restore-pill`) e chiusura chat;
 * 4) Apertura modali evolutive (RAG Documenti, Tool MCP, Standard Aperti, Domotica, Info Mesh & Plugin).
 */

import { expect, test, type Page } from "@playwright/test";

// ============================================================================
// 1. Helper Modali & Menu HUD
// ============================================================================

async function skipOnboardingForExistingSpecs(page: Page): Promise<void> {
  await page.addInitScript(() => {
    window.localStorage.setItem("atlas_onboarding_done", "1");
  });
}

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
  test("onboarding guidato al primo avvio", async ({ page }) => {
    await page.goto("/");
    const onboarding = page.locator("#onboarding-modal");
    await expect(onboarding).toBeVisible({ timeout: 10_000 });
    await page.click("#btn-onboarding-next");
    await expect(onboarding).toContainText("Configura il cervello AI");
    await page.click("#btn-onboarding-next");
    await expect(onboarding).toContainText("Whisper STT");
    await page.click("#btn-onboarding-next");
    await expect(page.locator("#onboarding-city-input")).toBeVisible();
    await page.click("#btn-onboarding-finish");
    await expect(onboarding).toHaveCount(0);
  });

  test("avvio HUD, tema Chiaro/Scuro/Auto e layout mobile", async ({ page, isMobile }) => {
    await skipOnboardingForExistingSpecs(page);
    await page.goto("/");
    await dismissInitialSettingsOnCleanBoot(page);

    // Nucleo animato e input inferiore presenti all'avvio senza chat espansa
    await expect(page.locator(".orb-canvas")).toBeVisible();
    await expect(page.locator("#chat-input")).toBeVisible();

    // Apertura Aspetto da Menu Widget -> Sistema -> Aspetto
    await page.click("#btn-widgets-menu");
    await page.click("#btn-system-submenu");
    await page.click("#btn-open-themes");
    await expect(page.locator("#theme-modal")).toBeVisible();
    await expect(page.locator("#theme-modal [role='dialog']")).toHaveAttribute("aria-modal", "true");

    if (isMobile) {
      // Su viewport <= 600px le card modalità tema devono risultare su 2 colonne
      const cols = await page.locator("#mode-grid").evaluate((el) => {
        return getComputedStyle(el).gridTemplateColumns.trim().split(/\s+/).length;
      });
      expect(cols).toBe(2);
    }

    // Commuta tema su Chiaro e salva
    await page.locator("#mode-grid .mode-card").filter({ has: page.locator("strong", { hasText: /^Chiaro$/ }) }).click();
    await expect(page.locator("body")).toHaveClass(/mode-light/);
    await page.click("#btn-save-themes");
    await expect(page.locator("#theme-modal")).toHaveCount(0);

    // Commuta su Auto e poi torna su Scuro
    await page.click("#btn-widgets-menu");
    await page.click("#btn-system-submenu");
    await page.click("#btn-open-themes");
    await page.locator("#mode-grid .mode-card").filter({ has: page.locator("strong", { hasText: /^Auto$/ }) }).click();
    await page.locator("#mode-grid .mode-card").filter({ has: page.locator("strong", { hasText: /^Scuro$/ }) }).click();
    await expect(page.locator("body")).not.toHaveClass(/mode-light/);
    await page.click("#btn-save-themes");
  });

  test("configurazione AI Locale, invio chat, riduci/ripristina e modali Fasi 15-19", async ({ page }) => {
    await skipOnboardingForExistingSpecs(page);
    await page.goto("/");

    // La modale Chiavi API si apre automaticamente al primo avvio senza chiavi
    const settingsModal = page.locator("#settings-modal");
    await expect(settingsModal).toBeVisible({ timeout: 10_000 });

    await page.locator(".local-ai-toggle input[type='checkbox']").check();
    await page.click("button:has-text('Verifica Connessione')");
    await expect(page.locator(".local-ai-guide-box")).toBeVisible();
    await expect(page.locator(".local-ai-probe-meta").first()).toBeVisible();
    await page.click("#btn-save-settings");
    await expect(settingsModal).toHaveCount(0);

    // Invia un prompt in chat -> chat full-screen -> riduci a icona -> ripristina -> chiudi
    const input = page.locator("#chat-input");
    await expect(input).toBeEnabled();
    await input.fill("Verifica stato sistema e documenti");
    await page.click("#btn-send-chat");
    await expect(page.locator("#chat-card")).toBeVisible();
    await expect(page.locator("#chat-messages")).toContainText("Verifica stato sistema e documenti");
    await expect(page.locator(".msg-ai-stage-badge").first()).toBeVisible();
    await expect(page.locator("#chat-ai-stage-pill")).toBeVisible();

    // Verifica allineamento e altezza uniforme dei 3 pulsanti barra chat (Studio, Microfono, Invia)
    const studioBox = await page.locator("#btn-studio-vision-inline").boundingBox();
    const micBox = await page.locator("#btn-mic-inline").boundingBox();
    const sendBox = await page.locator("#btn-send-chat").boundingBox();
    expect(studioBox && micBox && sendBox).toBeTruthy();
    expect(Math.abs(studioBox!.height - sendBox!.height)).toBeLessThanOrEqual(1);
    expect(Math.abs(micBox!.height - sendBox!.height)).toBeLessThanOrEqual(1);
    expect(Math.abs(studioBox!.y - sendBox!.y)).toBeLessThanOrEqual(1);
    expect(Math.abs(micBox!.y - sendBox!.y)).toBeLessThanOrEqual(1);

    await page.click("#btn-minimize-chat");
    await expect(page.locator("#btn-restore-chat")).toBeVisible();
    await page.click("#btn-restore-chat");
    await expect(page.locator("#chat-card")).toBeVisible();
    await page.click("#btn-close-chat");

    // Verifica tab evolutivi principali (Hub Conoscenza -> RAG, Centro Ops -> Tool MCP, Workspace -> Standard Aperti)
    await page.click("#btn-widgets-menu");
    await page.locator("#widgets-menu-dropdown button").filter({ hasText: "Hub Conoscenza" }).click();
    await expect(page.locator("#knowledge-modal")).toBeVisible();
    await page.locator("#knowledge-modal button[role='tab']").filter({ hasText: "RAG Documenti" }).click();
    await expect(page.locator("#knowledge-modal")).toContainText("Indicizza Cartelle");
    await page.locator("#knowledge-modal button[aria-label='Chiudi']").click();

    await page.click("#btn-widgets-menu");
    await page.locator("#widgets-menu-dropdown button").filter({ hasText: "Centro Ops" }).click();
    await expect(page.locator("#ops-modal")).toBeVisible();
    await page.locator("#ops-modal button[role='tab']").filter({ hasText: "Tool MCP" }).click();
    await expect(page.locator("#ops-modal")).toContainText("Aggiungi Server MCP");
    await page.locator("#ops-modal button[aria-label='Chiudi']").click();

    await page.click("#btn-widgets-menu");
    await page.locator("#widgets-menu-dropdown button").filter({ hasText: "Workspace" }).click();
    await expect(page.locator("#workspace-modal")).toBeVisible();
    await page.locator("#workspace-modal button:has-text('Standard Aperti')").click();
    await expect(page.locator("#workspace-modal")).toContainText("CalDAV");
    await page.locator("#workspace-modal button[aria-label='Chiudi']").click();

    // Verifica Info -> ATLAS Mesh & Plugin Utente Esterni JSON
    await page.click("#btn-widgets-menu");
    await page.click("#btn-system-submenu");
    await page.click("#btn-open-info");
    await expect(page.locator("#system-modal")).toBeVisible();
    await expect(page.locator("#system-modal")).toContainText("ATLAS MESH");
    await expect(page.locator("#btn-scan-mesh-mdns")).toBeVisible();
    await expect(page.locator("#system-modal")).toContainText("PLUGIN UTENTE ESTERNI JSON");
    await page.locator("#system-modal button[aria-label='Chiudi']").click();
  });

  test("flussi quotidiani: Meteo HUD, Notifiche, Voci, Studio e Backup", async ({ page }) => {
    await skipOnboardingForExistingSpecs(page);
    await page.goto("/");

    const settingsModal = page.locator("#settings-modal");
    await expect(settingsModal).toBeVisible({ timeout: 10_000 });
    await page.locator(".local-ai-toggle input[type='checkbox']").check();
    await page.click("#btn-save-settings");
    await expect(settingsModal).toHaveCount(0);

    // 1. Pillola Meteo HUD -> modale Meteo con ricerca citta' e refresh
    const weatherMini = page.locator("#weather-mini");
    await expect(weatherMini).toBeVisible();
    await weatherMini.click();
    await expect(page.locator("#weather-modal")).toBeVisible();
    await page.click("#btn-toggle-weather-search");
    await expect(page.locator("#weather-city-input")).toBeVisible();
    await page.click("#btn-weather-refresh");
    await page.locator("#weather-modal button[aria-label='Chiudi']").click();

    // 2. Centro Notifiche
    await page.click("#btn-notifications");
    await expect(page.locator("#notif-dropdown")).toBeVisible();
    await page.click("#btn-notifications");

    // 3. Modale Voci TTS (Sistema -> Voci)
    await page.click("#btn-widgets-menu");
    await page.click("#btn-system-submenu");
    await page.click("#btn-open-voices");
    await expect(page.locator("#voice-modal")).toBeVisible();
    await expect(page.locator("#voice-list")).toContainText("Attiva");
    await expect(page.locator("#local-voice-box")).toBeVisible();
    await expect(page.locator("#local-voice-box")).toContainText("Whisper STT");
    await page.locator("#voice-modal button[aria-label='Chiudi']").click();

    // 4. Modale Studio (Widget -> Studio)
    await page.click("#btn-widgets-menu");
    await page.locator("#widgets-menu-dropdown button").filter({ hasText: "Studio" }).click();
    await expect(page.locator("#studio-modal")).toBeVisible();
    await expect(page.locator("#studio-modal")).toContainText(/Visione/i);
    await page.locator("#studio-modal button[aria-label='Chiudi']").click();

    // 5. Modale Backup (Sistema -> Backup)
    await page.click("#btn-widgets-menu");
    await page.click("#btn-system-submenu");
    await page.click("#btn-open-storage");
    await expect(page.locator("#storage-modal")).toBeVisible();
    await expect(page.locator("#storage-modal")).toContainText("ARCHIVIO & SICUREZZA LOCALE");
    await page.locator("#storage-modal button[aria-label='Chiudi']").click();
  });
});
