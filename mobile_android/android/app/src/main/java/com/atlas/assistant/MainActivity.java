/**
 * ATLAS HUD - Activity Principale Android & Bridge JavaScript Nativo
 *
 * Estende Capacitor {@link BridgeActivity} per integrare nella WebView:
 * - Sintesi vocale nativa Android (`TextToSpeech`) con callback eventi verso JS
 * - Telemetria hardware locale (`AtlasNative.getSystemStats`)
 * - Geolocalizzazione nativa con permessi runtime (`AtlasNative.getLocation`)
 */
package com.atlas.assistant;

import android.Manifest;
import android.app.ActivityManager;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.location.Location;
import android.location.LocationManager;
import android.os.BatteryManager;
import android.os.Bundle;
import android.os.Environment;
import android.os.StatFs;
import android.speech.tts.TextToSpeech;
import android.speech.tts.UtteranceProgressListener;
import android.webkit.JavascriptInterface;
import android.webkit.WebSettings;
import android.webkit.WebView;
import androidx.core.content.ContextCompat;
import com.getcapacitor.BridgeActivity;
import java.io.BufferedReader;
import java.io.File;
import java.io.FileReader;
import java.util.Locale;
import org.json.JSONObject;

// ============================================================================
// 1. MainActivity & Ciclo di Vita Bridge Capacitor
// ============================================================================

/** Activity ospite della WebView ATLAS HUD e del bridge nativo `AtlasNative`. */
public class MainActivity extends BridgeActivity {
    private TextToSpeech tts;
    private volatile boolean ttsReady = false;
    private String pendingSpeakText = null;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        initTts();
        if (this.bridge != null && this.bridge.getWebView() != null) {
            WebSettings ws = this.bridge.getWebView().getSettings();
            ws.setGeolocationEnabled(true);
            this.bridge.getWebView().addJavascriptInterface(new AtlasNative(this), "AtlasNative");
        }
    }

    // ========================================================================
    // 2. Motore Text-to-Speech Nativo & Eventi verso WebView
    // ========================================================================

    /** Inizializza `TextToSpeech` in italiano con fallback alla lingua di sistema. */
    private void initTts() {
        tts = new TextToSpeech(getApplicationContext(), status -> {
            if (status == TextToSpeech.SUCCESS) {
                int res = tts.setLanguage(Locale.ITALIAN);
                if (res == TextToSpeech.LANG_MISSING_DATA || res == TextToSpeech.LANG_NOT_SUPPORTED) {
                    tts.setLanguage(Locale.getDefault());
                }
                tts.setOnUtteranceProgressListener(new UtteranceProgressListener() {
                    @Override
                    public void onStart(String utteranceId) {
                        notifyTtsJs("start");
                    }

                    @Override
                    public void onDone(String utteranceId) {
                        notifyTtsJs("done");
                    }

                    @Override
                    @Deprecated
                    public void onError(String utteranceId) {
                        notifyTtsJs("done");
                    }

                    @Override
                    public void onError(String utteranceId, int errorCode) {
                        notifyTtsJs("done");
                    }
                });
                ttsReady = true;
                if (pendingSpeakText != null) {
                    String txt = pendingSpeakText;
                    pendingSpeakText = null;
                    speakInternal(txt);
                }
            }
        });
    }

    /** Inoltra al contesto JS WebView lo stato della sintesi vocale (`start`/`done`). */
    private void notifyTtsJs(String evt) {
        runOnUiThread(() -> {
            if (this.bridge != null && this.bridge.getWebView() != null) {
                WebView wv = this.bridge.getWebView();
                wv.evaluateJavascript("window.__atlasTtsEvent && window.__atlasTtsEvent('" + evt + "');", null);
            }
        });
    }

    private boolean speakInternal(String text) {
        if (text == null || text.trim().isEmpty()) return false;
        if (!ttsReady || tts == null) {
            pendingSpeakText = text;
            return true;
        }
        tts.speak(text, TextToSpeech.QUEUE_FLUSH, null, "atlas_utt_" + System.currentTimeMillis());
        return true;
    }

    private void stopSpeakInternal() {
        pendingSpeakText = null;
        if (tts != null && ttsReady) {
            tts.stop();
        }
    }

    @Override
    public void onDestroy() {
        if (tts != null) {
            tts.stop();
            tts.shutdown();
            tts = null;
        }
        super.onDestroy();
    }

    // ========================================================================
    // 3. Bridge JavaScript Nativo (`window.AtlasNative`)
    // ========================================================================

    /** Espone alla WebView le API native per TTS, telemetria e GPS Android. */
    public class AtlasNative {
        private final Context ctx;
        private long prevProcTotal = -1;
        private long prevProcIdle = -1;
        private long prevAppCpuMs = -1;
        private long prevWallMs = -1;

        AtlasNative(Context ctx) {
            this.ctx = ctx.getApplicationContext();
        }

        /** Avvia la sintesi vocale nativa del testo passato dal frontend HUD. */
        @JavascriptInterface
        public boolean speak(String text) {
            return speakInternal(text);
        }

        /** Interrompe immediatamente la sintesi vocale nativa in corso. */
        @JavascriptInterface
        public void stopSpeak() {
            stopSpeakInternal();
        }

        private long readLongFile(String path) {
            try (BufferedReader br = new BufferedReader(new FileReader(path))) {
                String line = br.readLine();
                if (line != null) return Long.parseLong(line.trim());
            } catch (Exception ignored) {}
            return -1;
        }

        private int readProcStatCpu() {
            try (BufferedReader br = new BufferedReader(new FileReader("/proc/stat"))) {
                String line = br.readLine();
                if (line != null && line.startsWith("cpu ")) {
                    String[] parts = line.trim().split("\\s+");
                    if (parts.length >= 5) {
                        long user = Long.parseLong(parts[1]);
                        long nice = Long.parseLong(parts[2]);
                        long sys = Long.parseLong(parts[3]);
                        long idle = Long.parseLong(parts[4]);
                        long iowait = parts.length > 5 ? Long.parseLong(parts[5]) : 0;
                        long irq = parts.length > 6 ? Long.parseLong(parts[6]) : 0;
                        long softirq = parts.length > 7 ? Long.parseLong(parts[7]) : 0;
                        long steal = parts.length > 8 ? Long.parseLong(parts[8]) : 0;
                        long idleAll = idle + iowait;
                        long total = user + nice + sys + idleAll + irq + softirq + steal;
                        if (prevProcTotal >= 0 && total > prevProcTotal) {
                            long dTotal = total - prevProcTotal;
                            long dIdle = Math.max(0, idleAll - prevProcIdle);
                            prevProcTotal = total;
                            prevProcIdle = idleAll;
                            int pct = (int) Math.round(((dTotal - dIdle) * 100.0) / dTotal);
                            return Math.max(0, Math.min(100, pct));
                        }
                        prevProcTotal = total;
                        prevProcIdle = idleAll;
                        return 0;
                    }
                }
            } catch (Exception ignored) {}
            return -1;
        }

        private int readNormalizedFreqCpu() {
            int cores = Runtime.getRuntime().availableProcessors();
            double ratioSum = 0.0;
            int valid = 0;
            for (int i = 0; i < Math.max(cores, 8); i++) {
                File onlineFile = new File("/sys/devices/system/cpu/cpu" + i + "/online");
                if (onlineFile.exists() && readLongFile(onlineFile.getPath()) == 0) {
                    continue;
                }
                String base = "/sys/devices/system/cpu/cpu" + i + "/cpufreq/";
                if (!new File(base).exists()) continue;
                long cur = readLongFile(base + "scaling_cur_freq");
                long max = readLongFile(base + "cpuinfo_max_freq");
                if (max <= 0) max = readLongFile(base + "scaling_max_freq");
                long min = readLongFile(base + "cpuinfo_min_freq");
                if (min < 0) min = readLongFile(base + "scaling_min_freq");
                if (min < 0) min = 0;
                if (cur > 0 && max > min) {
                    double norm = (double) (cur - min) / (double) (max - min);
                    norm = Math.max(0.0, Math.min(1.0, norm));
                    ratioSum += norm;
                    valid++;
                }
            }
            if (valid > 0) {
                int pct = (int) Math.round((ratioSum / valid) * 100.0);
                return Math.max(1, Math.min(100, pct));
            }
            return -1;
        }

        private int readAppProcessCpu() {
            long nowWall = System.currentTimeMillis();
            long nowCpu = android.os.Process.getElapsedCpuTime();
            int cores = Math.max(1, Runtime.getRuntime().availableProcessors());
            if (prevWallMs > 0 && nowWall > prevWallMs && nowCpu >= prevAppCpuMs) {
                long dWall = nowWall - prevWallMs;
                long dCpu = nowCpu - prevAppCpuMs;
                prevWallMs = nowWall;
                prevAppCpuMs = nowCpu;
                int pct = (int) Math.round((dCpu * 100.0) / (dWall * cores));
                return Math.max(1, Math.min(100, pct));
            }
            prevWallMs = nowWall;
            prevAppCpuMs = nowCpu;
            return 1;
        }

        /** Raccoglie RAM, spazio disco, carico CPU e livello batteria in JSON. */
        @JavascriptInterface
        public String getSystemStats() {
            JSONObject obj = new JSONObject();
            try {
                ActivityManager am = (ActivityManager) ctx.getSystemService(Context.ACTIVITY_SERVICE);
                ActivityManager.MemoryInfo mi = new ActivityManager.MemoryInfo();
                if (am != null) {
                    am.getMemoryInfo(mi);
                    double totalGb = mi.totalMem / (1024.0 * 1024.0 * 1024.0);
                    double usedGb = (mi.totalMem - mi.availMem) / (1024.0 * 1024.0 * 1024.0);
                    int ramPct = mi.totalMem > 0 ? (int) Math.round(((mi.totalMem - mi.availMem) * 100.0) / mi.totalMem) : 0;
                    obj.put("ram_total_gb", Double.parseDouble(String.format(Locale.US, "%.1f", totalGb)));
                    obj.put("ram_used_gb", Double.parseDouble(String.format(Locale.US, "%.1f", usedGb)));
                    obj.put("ram_percent", ramPct);
                }

                StatFs sf = new StatFs(Environment.getDataDirectory().getPath());
                long totalBytes = sf.getTotalBytes();
                long availBytes = sf.getAvailableBytes();
                double diskTotalGb = totalBytes / (1024.0 * 1024.0 * 1024.0);
                double diskUsedGb = (totalBytes - availBytes) / (1024.0 * 1024.0 * 1024.0);
                obj.put("disk_total_gb", Double.parseDouble(String.format(Locale.US, "%.1f", diskTotalGb)));
                obj.put("disk_used_gb", Double.parseDouble(String.format(Locale.US, "%.1f", diskUsedGb)));

                int sysCpu = readProcStatCpu();
                if (sysCpu >= 0) {
                    obj.put("cpu", sysCpu);
                    obj.put("cpu_mode", "system");
                } else {
                    int freqCpu = readNormalizedFreqCpu();
                    if (freqCpu >= 0) {
                        obj.put("cpu", freqCpu);
                        obj.put("cpu_mode", "freq");
                    } else {
                        obj.put("cpu", readAppProcessCpu());
                        obj.put("cpu_mode", "app");
                    }
                }

                Intent battIntent = ctx.registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
                if (battIntent != null) {
                    int level = battIntent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
                    int scale = battIntent.getIntExtra(BatteryManager.EXTRA_SCALE, 100);
                    int status = battIntent.getIntExtra(BatteryManager.EXTRA_STATUS, -1);
                    int pct = (level >= 0 && scale > 0) ? Math.round((level * 100f) / scale) : -1;
                    boolean plugged = status == BatteryManager.BATTERY_STATUS_CHARGING || status == BatteryManager.BATTERY_STATUS_FULL;
                    if (pct >= 0) obj.put("battery_percent", pct);
                    obj.put("battery_plugged", plugged);
                }
            } catch (Exception ignored) {}
            return obj.toString();
        }

        /** Restituisce l'ultima posizione GPS/Network nota in JSON (se autorizzata). */
        @JavascriptInterface
        public String getLocation() {
            JSONObject obj = new JSONObject();
            try {
                boolean hasFine = ContextCompat.checkSelfPermission(ctx, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED;
                boolean hasCoarse = ContextCompat.checkSelfPermission(ctx, Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED;
                if (!hasFine && !hasCoarse) return "{}";
                LocationManager lm = (LocationManager) ctx.getSystemService(Context.LOCATION_SERVICE);
                if (lm == null) return "{}";
                Location best = null;
                String[] providers = new String[]{LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER, LocationManager.PASSIVE_PROVIDER};
                for (String p : providers) {
                    try {
                        if (!lm.isProviderEnabled(p)) continue;
                        Location l = lm.getLastKnownLocation(p);
                        if (l != null && (best == null || l.getTime() > best.getTime())) {
                            best = l;
                        }
                    } catch (SecurityException ignored) {}
                }
                if (best != null) {
                    obj.put("lat", best.getLatitude());
                    obj.put("lon", best.getLongitude());
                }
            } catch (Exception ignored) {}
            return obj.toString();
        }
    }
}
