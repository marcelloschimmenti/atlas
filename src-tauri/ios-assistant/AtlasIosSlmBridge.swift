// ============================================================================
// ATLAS iOS — Bridge Nativo Swift CoreML / Foundation Models (`window.AtlasIos`)
// Espone `getOnDeviceLlmStatus()` e `generateOnDeviceLlm(prompt, systemPrompt)`
// al frontend React via WebKit (`WKScriptMessageHandler`) senza dipendenze esterne.
// ============================================================================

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

@objc(AtlasIosSlmBridge)
public final class AtlasIosSlmBridge: NSObject, WKScriptMessageHandler {
    private static let handlerName = "atlasIosSlm"
    private weak var webView: WKWebView?

    /// Script JS iniettato a document-start per esporre `window.AtlasIos`.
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

    /** Collega il bridge al `WKUserContentController` di una WebView Tauri iOS. */
    @objc public func attach(to webView: WKWebView) {
        self.webView = webView
        let controller = webView.configuration.userContentController
        controller.removeScriptMessageHandler(forName: Self.handlerName)
        controller.add(self, name: Self.handlerName)
        let userScript = WKUserScript(
            source: Self.bootstrapUserScriptSource,
            injectionTime: .atDocumentStart,
            forMainFrameOnly: true
        )
        controller.addUserScript(userScript)
    }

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

    private func hardwareRamGb() -> Double {
        let bytes = Double(ProcessInfo.processInfo.physicalMemory)
        return (bytes / (1024.0 * 1024.0 * 1024.0) * 10.0).rounded() / 10.0
    }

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

    private func buildStatusJson() -> String {
        let ramGb = hardwareRamGb()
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

    private func resolveCallback(id: String, json: String) {
        let escapedId = Self.jsQuote(id)
        let escapedJson = Self.jsQuote(json)
        let js = "window.__ATLAS_IOS_SLM_RESOLVE__ && window.__ATLAS_IOS_SLM_RESOLVE__(\(escapedId), \(escapedJson));"
        DispatchQueue.main.async { [weak self] in
            self?.webView?.evaluateJavaScript(js, completionHandler: nil)
        }
    }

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

    private static func encodeJson(_ dict: [String: Any]) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: dict, options: []),
              let str = String(data: data, encoding: .utf8) else {
            return "{\"ok\":false}"
        }
        return str
    }
}
