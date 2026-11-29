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
                    public void onError(String utteranceId) {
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

    public class AtlasNative {
        private final Context ctx;

        AtlasNative(Context ctx) {
            this.ctx = ctx.getApplicationContext();
        }

        @JavascriptInterface
        public boolean speak(String text) {
            return speakInternal(text);
        }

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

        private int readCpuPercent() {
            int cores = Runtime.getRuntime().availableProcessors();
            long curSum = 0;
            long maxSum = 0;
            int valid = 0;
            for (int i = 0; i < Math.max(cores, 8); i++) {
                String base = "/sys/devices/system/cpu/cpu" + i + "/cpufreq/";
                if (!new File(base).exists()) continue;
                long cur = readLongFile(base + "scaling_cur_freq");
                long max = readLongFile(base + "cpuinfo_max_freq");
                if (max <= 0) max = readLongFile(base + "scaling_max_freq");
                if (cur > 0 && max > 0) {
                    curSum += cur;
                    maxSum += max;
                    valid++;
                }
            }
            if (valid > 0 && maxSum > 0) {
                int pct = (int) Math.round((curSum * 100.0) / maxSum);
                return Math.max(1, Math.min(100, pct));
            }
            return 0;
        }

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

                obj.put("cpu", readCpuPercent());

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
