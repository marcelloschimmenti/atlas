/**
 * ATLAS iOS — Bridge Nativo Swift CoreML / Foundation Models (`window.AtlasIos`)
 *
 * Ruolo del file:
 *   Collega il frontend React in esecuzione dentro `WKWebView` (Tauri iOS) alle
 *   capacita' AI on-device di iOS senza dipendenze esterne, esponendo le Promise
 *   `window.AtlasIos.getOnDeviceLlmStatus()` e `window.AtlasIos.generateOnDeviceLlm(prompt, systemPrompt)`.
 *
 * Architettura e flusso dati:
 *   1. `attach(to:)` registra il `WKScriptMessageHandler` chiamato `"atlasIosSlm"`
 *      e inietta uno `WKUserScript` a `.atDocumentStart` (`bootstrapUserScriptSource`).
 *   2. Il codice JS crea una Promise associata a un ID progressivo e invia un messaggio
 *      via `window.webkit.messageHandlers.atlasIosSlm.postMessage(...)`.
 *   3. `userContentController(_:didReceive:)` smista `"status"` (sincrono) e
 *      `"generate"` (asincrono dentro un `Task`), quindi risolve la Promise JS
 *      sul `MainActor` tramite `window.__ATLAS_IOS_SLM_RESOLVE__`.
 *
 * Dipendenze rilevanti:
 *   `Foundation`, `WebKit` e import condizionali `#if canImport(CoreML)` e
 *   `#if canImport(FoundationModels)` (Apple Intelligence su iOS 26+).
 *
 * Vincoli di sicurezza e memoria:
 *   - `webView` e' `weak` per prevenire retain cycle tra `WKWebView`,
 *     `WKUserContentController` e `AtlasIosSlmBridge`.
 *   - Tutti i parametri passati a `evaluateJavaScript` sono serializzati con
 *     `JSONSerialization` (`jsQuote`) per impedire injection JavaScript.
 */

import Foundation
import WebKit
#if canImport(CoreML)
import CoreML
#endif
#if canImport(FoundationModels)
import FoundationModels
#endif

// ============================================================================
// 1. Classe Ponte Nativo iOS (`AtlasIosSlmBridge`)
// ============================================================================

/**
 * Handler `WKScriptMessageHandler` esposto anche a Objective-C per l'aggancio
 * dall'AppDelegate / ViewController host di Tauri iOS.
 */
@objc(AtlasIosSlmBridge)
public final class AtlasIosSlmBridge: NSObject, WKScriptMessageHandler {
    /** Nome del canale registrato in `WKUserContentController` e richiamato dal JS. */
    private static let handlerName = "atlasIosSlm"

    /** Riferimento debole alla WebView per evitare retain cycle con il controller. */
    private weak var webView: WKWebView?

    /**
     * Script JS iniettato a document-start per esporre `window.AtlasIos`.
     * Mantiene una mappa locale `pending` di callback Promise indicizzate per ID
     * e risolve sempre le Promise come stringa JSON compatibile con il bridge Android.
     */
    public static let bootstrapUserScriptSource = """
    (function() {
      if (window.AtlasIos) return;
      var pending = Object.create(null);
      var seq = 0;
      window.__ATLAS_IOS_SLM_RESOLVE__ = function(id, payloadJson) {
        var entry = pending[id];
        if (!entry) return;
        delete pending[id];
        entry.resolve(typeof payloadJson === 'string' ? payloadJson : JSON.stringify(payloadJson));
      };
      function callNative(action, payload) {
        return new Promise(function(resolve) {
          var id = 'ios_slm_' + (++seq);
          pending[id] = { resolve: resolve };
          try {
            window.webkit.messageHandlers.atlasIosSlm.postMessage({
              id: id,
              action: action,
              prompt: payload && payload.prompt ? String(payload.prompt) : '',
              systemPrompt: payload && payload.systemPrompt ? String(payload.systemPrompt) : ''
            });
          } catch (err) {
            delete pending[id];
            resolve(JSON.stringify({ ok: false, supported: false, reason: String(err) }));
          }
        });
      }
      window.AtlasIos = {
        getOnDeviceLlmStatus: function() {
          return callNative('status', {});
        },
        generateOnDeviceLlm: function(prompt, systemPrompt) {
          return callNative('generate', { prompt: prompt, systemPrompt: systemPrompt });
        }
      };
    })();
    """

    /**
     * Collega il bridge al `WKUserContentController` di una WebView Tauri iOS.
     *
     * Effetti collaterali: rimuove eventuali handler omonimi precedenti (evitando
     * eccezioni su ri-attach), registra `self` e inietta `bootstrapUserScriptSource`
     * solo nel frame principale (`forMainFrameOnly: true`).
     */
    @objc public func attach(to webView: WKWebView) {
        self.webView = webView
        let controller = webView.configuration.userContentController
        // Rimuove prima l'handler omonimo per rendere `attach` sicuro se invocato piu' volte.
        controller.removeScriptMessageHandler(forName: Self.handlerName)
        controller.add(self, name: Self.handlerName)
        let userScript = WKUserScript(
            source: Self.bootstrapUserScriptSource,
            injectionTime: .atDocumentStart,
            forMainFrameOnly: true
        )
        controller.addUserScript(userScript)
    }

    /**
     * Riceve i messaggi dal JavaScript sul canale `atlasIosSlm` e smista l'azione richiesta.
     *
     * Azioni supportate:
     * - `"status"`: risponde subito con il JSON di capacita' hardware e backend AI disponibili.
     * - `"generate"`: avvia un `Task` asincrono per non bloccare il thread principale WebKit
     *   e risolve la callback sul `MainActor`.
     *
     * Messaggi malformati privi di `id` o `action` vengono ignorati silenziosamente.
     */
    public func userContentController(
        _ userContentController: WKUserContentController,
        didReceive message: WKScriptMessage
    ) {
        guard let body = message.body as? [String: Any],
              let callbackId = body["id"] as? String,
              let action = body["action"] as? String else {
            return
        }

        if action == "status" {
            let statusJson = self.buildStatusJson()
            self.resolveCallback(id: callbackId, json: statusJson)
            return
        }

        if action == "generate" {
            let prompt = (body["prompt"] as? String) ?? ""
            let systemPrompt = (body["systemPrompt"] as? String) ?? ""
            Task {
                let resJson = await self.generateOnDeviceJson(prompt: prompt, systemPrompt: systemPrompt)
                await MainActor.run {
                    self.resolveCallback(id: callbackId, json: resJson)
                }
            }
        }
    }

    // ========================================================================
    // 2. Telemetria RAM Hardware, Rilevamento CoreML & Inferenza FoundationModels
    // ========================================================================

    /**
     * Restituisce la RAM fisica totale del dispositivo iOS in GiB arrotondata a 1 decimale.
     */
    private func hardwareRamGb() -> Double {
        let bytes = Double(ProcessInfo.processInfo.physicalMemory)
        return (bytes / (1024.0 * 1024.0 * 1024.0) * 10.0).rounded() / 10.0
    }

    /**
     * Cerca il primo modello locale compatibile nella cartella `Documents/atlas_slm`.
     *
     * @return URL del primo file `.mlmodelc`, `.mlpackage` o `.gguf` trovato, oppure `nil`.
     */
    private func findLocalCoreMlModelUrl() -> URL? {
        guard let docs = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first else {
            return nil
        }
        let dir = docs.appendingPathComponent("atlas_slm", isDirectory: true)
        guard let items = try? FileManager.default.contentsOfDirectory(
            at: dir,
            includingPropertiesForKeys: nil
        ) else {
            return nil
        }
        return items.first { url in
            let ext = url.pathExtension.lowercased()
            return ext == "mlmodelc" || ext == "mlpackage" || ext == "gguf"
        }
    }

    /**
     * Costruisce il JSON di stato on-device (`supported`, `backend`, `ram_total_gb`,
     * `eligible_for_slm`, `has_foundation_models`, `local_model_path`).
     *
     * Privilegia Apple Foundation Models (iOS 26+) quando disponibile; in alternativa
     * segnala la presenza di un modello CoreML/GGUF locale o la sola idoneita' hardware.
     */
    private func buildStatusJson() -> String {
        let ramGb = hardwareRamGb()
        // Soglia prudenziale di memoria fisica per considerare il dispositivo idoneo a modelli locali.
        let eligible = ramGb >= 5.5
        let localModel = findLocalCoreMlModelUrl()
        var foundationAvailable = false
        var backend = "unavailable"

        #if canImport(FoundationModels)
        if #available(iOS 26.0, *) {
            if SystemLanguageModel.default.isAvailable {
                foundationAvailable = true
                backend = "ios_foundation_models"
            }
        }
        #endif

        if !foundationAvailable && localModel != nil {
            backend = "ios_coreml_local"
        }

        let supported = foundationAvailable || localModel != nil || eligible
        return Self.encodeJson([
            "supported": supported,
            "backend": backend,
            "ram_total_gb": ramGb,
            "eligible_for_slm": eligible,
            "has_foundation_models": foundationAvailable,
            "local_model_path": localModel?.path ?? ""
        ])
    }

    /**
     * Esegue l'inferenza LLM on-device in ordine di priorita':
     * 1. Apple `FoundationModels` (`LanguageModelSession`) su iOS 26+;
     * 2. Verifica presenza/caricabilita' del modello `CoreML` compilato (`.mlmodelc`),
     *    restituendo al momento un messaggio diagnostico perche' serve un tokenizer dedicato;
     * 3. Risposta controllata `{ ok: false, reason }` se nessun backend e' utilizzabile.
     *
     * @param prompt Testo utente da inviare al modello locale.
     * @param systemPrompt Istruzioni di sistema opzionali (`instructions`).
     * @return Stringa JSON `{ ok, text?, backend?, reason? }`.
     */
    private func generateOnDeviceJson(prompt: String, systemPrompt: String) async -> String {
        let cleanPrompt = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanPrompt.isEmpty else {
            return Self.encodeJson(["ok": false, "reason": "Prompt vuoto."])
        }

        #if canImport(FoundationModels)
        if #available(iOS 26.0, *) {
            if SystemLanguageModel.default.isAvailable {
                do {
                    let instr = systemPrompt.trimmingCharacters(in: .whitespacesAndNewlines)
                    // Usa il costruttore senza parametri se non sono state fornite istruzioni di sistema.
                    let session = instr.isEmpty
                        ? LanguageModelSession()
                        : LanguageModelSession(instructions: instr)
                    let response = try await session.respond(to: cleanPrompt)
                    let txt = response.content.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !txt.isEmpty {
                        return Self.encodeJson([
                            "ok": true,
                            "text": txt,
                            "backend": "ios_foundation_models"
                        ])
                    }
                } catch {
                    return Self.encodeJson([
                        "ok": false,
                        "reason": "Errore Foundation Models: \(error.localizedDescription)"
                    ])
                }
            }
        }
        #endif

        if let modelUrl = findLocalCoreMlModelUrl() {
            #if canImport(CoreML)
            // Verifica che il modello `.mlmodelc` sia valido; la tokenizzazione resta demandata al fallback.
            if modelUrl.pathExtension.lowercased() == "mlmodelc",
               (try? MLModel(contentsOf: modelUrl)) != nil {
                return Self.encodeJson([
                    "ok": false,
                    "reason": "Modello CoreML caricato ma tokenizer iOS dedicato richiesto; usa fallback locale."
                ])
            }
            #endif
        }

        return Self.encodeJson([
            "ok": false,
            "reason": "Apple Foundation Models non disponibile su questa versione iOS."
        ])
    }

    /**
     * Risolve la Promise JavaScript associata a `id` passando il payload JSON sul main thread.
     *
     * Effetti collaterali: invoca `WKWebView.evaluateJavaScript` utilizzando stringhe
     * opportunamente quotate con [jsQuote].
     */
    private func resolveCallback(id: String, json: String) {
        let escapedId = Self.jsQuote(id)
        let escapedJson = Self.jsQuote(json)
        let js = "window.__ATLAS_IOS_SLM_RESOLVE__ && window.__ATLAS_IOS_SLM_RESOLVE__(\(escapedId), \(escapedJson));"
        // `[weak self]` evita di trattenere in vita il bridge se la WebView e' stata chiusa.
        DispatchQueue.main.async { [weak self] in
            self?.webView?.evaluateJavaScript(js, completionHandler: nil)
        }
    }

    /**
     * Serializza una stringa Swift come letterale stringa JSON/JS sicuro.
     *
     * Trucco standard: incapsula `raw` in un array JSON `[raw]` (perche' JSONSerialization
     * richiede un container top-level array/dict) e rimuove le parentesi quadre esterne.
     */
    private static func jsQuote(_ raw: String) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: [raw], options: []),
              var arr = String(data: data, encoding: .utf8),
              arr.count >= 2 else {
            return "\"\""
        }
        arr.removeFirst()
        arr.removeLast()
        return arr
    }

    /**
     * Codifica un dizionario Swift in stringa JSON compatta, ripiegando su `{"ok":false}`.
     */
    private static func encodeJson(_ dict: [String: Any]) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: dict, options: []),
              let str = String(data: data, encoding: .utf8) else {
            return "{\"ok\":false}"
        }
        return str
    }
}
