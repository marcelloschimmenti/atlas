/**
 * ATLAS HUD Frontend - Esportazione Report PDF Impaginati (Fase 25)
 *
 * Genera documenti HTML A4 pronti per stampa/salvataggio PDF 100% gratuiti
 * e senza librerie esterne per Briefing del Giorno, Timeline Giornaliera e
 * Verbali Riunioni, eseguendo sempre escaping HTML anti-XSS.
 */

import type { MeetingRecord, MorningBriefingSnapshot, ProactiveAlert, WeatherData } from "./types";

// ============================================================================
// 1. Tipi & Helper Escaping HTML
// ============================================================================

export interface TimelinePdfEntry {
  time: string;
  category: string;
  title: string;
  detail: string;
}

function escapeHtml(raw: string): string {
  return String(raw || "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/** Apre una finestra di stampa/PDF formattata in A4 con fallback `iframe` nascosto. */
export function openPrintableReport(docTitle: string, bodyHtml: string): boolean {
  const nowStr = new Date().toLocaleString("it-IT");
  const fullHtml = `<!DOCTYPE html>
<html lang="it">
<head>
  <meta charset="UTF-8" />
  <title>${escapeHtml(docTitle)}</title>
  <style>
    @page { size: A4; margin: 16mm; }
    * { box-sizing: border-box; }
    body {
      font-family: "Segoe UI", -apple-system, BlinkMacSystemFont, Roboto, Arial, sans-serif;
      color: #0f172a;
      line-height: 1.48;
      margin: 0;
      padding: 0;
      font-size: 11pt;
    }
    header {
      border-bottom: 2px solid #0369a1;
      padding-bottom: 10px;
      margin-bottom: 18px;
      display: flex;
      justify-content: space-between;
      align-items: baseline;
      gap: 12px;
    }
    .brand { font-size: 15pt; font-weight: 800; letter-spacing: 0.12em; color: #0369a1; }
    .meta { font-size: 9pt; color: #475569; }
    h1 { font-size: 14pt; margin: 0 0 10px; color: #0f172a; }
    h2 { font-size: 11pt; margin: 16px 0 8px; color: #0369a1; text-transform: uppercase; letter-spacing: 0.05em; }
    .card {
      border: 1px solid #cbd5e1;
      border-radius: 8px;
      padding: 10px 12px;
      margin-bottom: 10px;
      background: #f8fafc;
      page-break-inside: avoid;
    }
    .chips { display: flex; flex-wrap: wrap; gap: 6px; margin: 8px 0 12px; }
    .chip {
      border: 1px solid #94a3b8;
      border-radius: 999px;
      padding: 2px 10px;
      font-size: 9pt;
      background: #e2e8f0;
    }
    ul { margin: 6px 0 0; padding-left: 18px; }
    li { margin-bottom: 4px; }
    table { width: 100%; border-collapse: collapse; margin-top: 8px; }
    th, td { border: 1px solid #cbd5e1; padding: 6px 8px; text-align: left; vertical-align: top; font-size: 9.5pt; }
    th { background: #e0f2fe; color: #0c4a6e; }
    footer {
      margin-top: 22px;
      padding-top: 8px;
      border-top: 1px solid #cbd5e1;
      font-size: 8.5pt;
      color: #64748b;
      text-align: right;
    }
  </style>
</head>
<body>
  <header>
    <div class="brand">ATLAS</div>
    <div class="meta">Report generato il ${escapeHtml(nowStr)}</div>
  </header>
  ${bodyHtml}
  <footer>ATLAS — Assistente Personale Olografico · Esportazione Locale PDF</footer>
</body>
</html>`;

  const win = window.open("", "_blank", "width=860,height=720");
  if (win) {
    win.document.open();
    win.document.write(fullHtml);
    win.document.close();
    win.focus();
    window.setTimeout(() => {
      win.print();
    }, 180);
    return true;
  }

  // Fallback iframe per WebView dove `window.open` può essere bloccato
  const iframe = document.createElement("iframe");
  iframe.style.position = "fixed";
  iframe.style.right = "0";
  iframe.style.bottom = "0";
  iframe.style.width = "0";
  iframe.style.height = "0";
  iframe.style.border = "0";
  document.body.appendChild(iframe);
  const idoc = iframe.contentDocument || iframe.contentWindow?.document;
  if (!idoc) {
    iframe.remove();
    return false;
  }
  idoc.open();
  idoc.write(fullHtml);
  idoc.close();
  window.setTimeout(() => {
    iframe.contentWindow?.focus();
    iframe.contentWindow?.print();
    window.setTimeout(() => iframe.remove(), 1000);
  }, 180);
  return true;
}

// ============================================================================
// 2. Generatori Report Specifici (Briefing, Timeline, Riunioni)
// ============================================================================

/** Esporta in PDF il Briefing del Giorno con meteo, alert proattivi ed email urgenti. */
export function exportBriefingPdfReport(
  briefing: MorningBriefingSnapshot,
  alerts: ProactiveAlert[],
  weather: WeatherData | null,
): boolean {
  const weatherLine = weather?.ok
    ? `${weather.citta}: ${weather.temp_c}°C, ${weather.desc} (vento ${weather.wind_kmph} km/h, umidità ${weather.humidity}%)`
    : briefing.weather_summary || "Meteo non disponibile";

  const highlightsHtml = briefing.highlights
    .map((h) => `<li>${escapeHtml(h)}</li>`)
    .join("");
  const alertsHtml = alerts.length
    ? alerts
        .map(
          (a) =>
            `<div class="card"><strong>${escapeHtml(a.title)}</strong> <span class="chip">${escapeHtml(a.kind)}</span><p>${escapeHtml(a.body)}</p></div>`,
        )
        .join("")
    : `<p class="meta">Nessun alert proattivo urgente in sospeso.</p>`;
  const urgentHtml = (briefing.urgent_emails?.length ?? 0) > 0
    ? `<h2>Email prioritarie</h2><ul>${briefing.urgent_emails
        ?.map((em) => `<li><strong>${escapeHtml(em.from)}</strong> — ${escapeHtml(em.subject)} (${escapeHtml(em.reason)})</li>`)
        .join("")}</ul>`
    : "";

  return openPrintableReport(
    `ATLAS — Briefing ${briefing.date || "Oggi"}`,
    `<h1>${escapeHtml(briefing.greeting)}</h1>
     <div class="card"><strong>Meteo:</strong> ${escapeHtml(weatherLine)}</div>
     <div class="chips">
       <span class="chip">Agenda: ${briefing.events_count}</span>
       <span class="chip">Attività: ${briefing.tasks_count}</span>
       <span class="chip">Email non lette: ${briefing.unread_emails_count}</span>
       <span class="chip">Appunti: ${briefing.notes_count}</span>
     </div>
     <h2>Punti principali</h2>
     <ul>${highlightsHtml || "<li>Nessun punto registrato.</li>"}</ul>
     ${urgentHtml}
     <h2>Alert proattivi (${alerts.length})</h2>
     ${alertsHtml}`,
  );
}

/** Esporta in PDF la Timeline giornaliera unificata. */
export function exportTimelinePdfReport(items: TimelinePdfEntry[], dateLabel: string): boolean {
  const rows = items.length
    ? items
        .map(
          (it) =>
            `<tr><td><strong>${escapeHtml(it.time)}</strong></td><td>${escapeHtml(it.category)}</td><td><strong>${escapeHtml(it.title)}</strong><br/>${escapeHtml(it.detail)}</td></tr>`,
        )
        .join("")
    : `<tr><td colspan="3">Nessun elemento registrato nella timeline odierna.</td></tr>`;

  return openPrintableReport(
    `ATLAS — Timeline ${dateLabel}`,
    `<h1>Timeline Giornaliera — ${escapeHtml(dateLabel)}</h1>
     <table>
       <thead><tr><th style="width:72px">Ora</th><th style="width:120px">Categoria</th><th>Dettaglio</th></tr></thead>
       <tbody>${rows}</tbody>
     </table>`,
  );
}

/** Esporta in PDF il verbale di una riunione con decisioni e punti d'azione. */
export function exportMeetingPdfReport(meeting: MeetingRecord): boolean {
  const decisions = meeting.decisions.length
    ? `<h2>Decisioni</h2><ul>${meeting.decisions.map((d) => `<li>${escapeHtml(d)}</li>`).join("")}</ul>`
    : "";
  const actions = meeting.action_items.length
    ? `<h2>Punti d'azione</h2><table><thead><tr><th>Attività</th><th style="width:120px">Responsabile</th><th style="width:100px">Scadenza</th></tr></thead><tbody>${meeting.action_items
        .map(
          (a) =>
            `<tr><td>${escapeHtml(a.text)}</td><td>${escapeHtml(a.owner || "—")}</td><td>${escapeHtml(a.due_hint || "—")}</td></tr>`,
        )
        .join("")}</tbody></table>`
    : "";

  return openPrintableReport(
    `ATLAS — Verbale ${meeting.title}`,
    `<h1>${escapeHtml(meeting.title)}</h1>
     <p class="meta">Data: ${escapeHtml(meeting.created_at)}</p>
     <div class="card"><h2>Sintesi</h2><p>${escapeHtml(meeting.summary)}</p></div>
     ${decisions}
     ${actions}`,
  );
}
