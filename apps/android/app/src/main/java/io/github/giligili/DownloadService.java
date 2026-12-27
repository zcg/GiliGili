package io.github.giligili;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ServiceInfo;
import android.content.res.Configuration;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import com.longbridge.nsh.MainActivity;
import java.util.Map;

public final class DownloadService extends Service {
    private static final String CHANNEL = "downloads";
    private static final String ACTION_PAUSE = "pause";
    private static final int NOTIFICATION = 3;
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    public record Snapshot(
            boolean active,
            boolean waitingForWifi,
            int activeCount,
            String title,
            long bytes,
            long total) {
        public static final Snapshot IDLE = new Snapshot(false, false, 0, null, 0L, 0L);

        public static Snapshot fromMap(Object value) {
            if (!(value instanceof Map<?, ?> map)) {
                return IDLE;
            }
            boolean active = Boolean.TRUE.equals(map.get("active"));
            boolean waiting = Boolean.TRUE.equals(map.get("waitingForWifi"));
            int count = map.get("activeCount") instanceof Number n ? Math.max(0, n.intValue()) : 0;
            String title = map.get("title") instanceof String s && !s.isEmpty() ? s : null;
            long bytes = map.get("bytes") instanceof Number n ? Math.max(0L, n.longValue()) : 0L;
            long total = map.get("total") instanceof Number n ? Math.max(0L, n.longValue()) : 0L;
            return new Snapshot(active, waiting, count, title, bytes, total);
        }
    }

    private static Snapshot latest = Snapshot.IDLE;
    private static boolean inBackground;
    private static Runnable pauseCallback;
    private static DownloadService running;
    private int lastStart;

    public static boolean supported(Context context) {
        int mode = context.getResources().getConfiguration().uiMode & Configuration.UI_MODE_TYPE_MASK;
        return mode != Configuration.UI_MODE_TYPE_TELEVISION
                && !context.getPackageManager().hasSystemFeature(PackageManager.FEATURE_LEANBACK);
    }

    public static void update(Context context, Snapshot snapshot, Runnable onPauseRequested) {
        Snapshot next = snapshot == null ? Snapshot.IDLE : snapshot;
        MAIN.post(() -> {
            latest = next;
            if (onPauseRequested != null) {
                pauseCallback = onPauseRequested;
            }
            if (running != null) {
                if (!latest.active() || !inBackground) {
                    running.finishService();
                } else {
                    running.notifyProgress(latest);
                }
            }
        });
    }

    public static void onBackground(Context context, Runnable onPauseRequested) {
        Context appContext = context.getApplicationContext();
        MAIN.post(() -> {
            inBackground = true;
            if (onPauseRequested != null) {
                pauseCallback = onPauseRequested;
            }
            if (!latest.active() || !supported(appContext)) {
                return;
            }
            if (running != null) {
                running.notifyProgress(latest);
                return;
            }
            try {
                appContext.startForegroundService(new Intent(appContext, DownloadService.class));
            } catch (RuntimeException denied) {
                inBackground = false;
                if (pauseCallback != null) {
                    pauseCallback.run();
                }
            }
        });
    }

    public static void onForeground(Context context) {
        MAIN.post(() -> {
            inBackground = false;
            if (running != null) {
                running.finishService();
            }
        });
    }

    @Override public IBinder onBind(Intent intent) {
        return null;
    }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        lastStart = startId;
        String action = intent == null ? null : intent.getAction();
        if (ACTION_PAUSE.equals(action)) {
            latest = Snapshot.IDLE;
            Runnable callback = pauseCallback;
            if (callback != null) {
                callback.run();
            }
            finishService();
            return START_NOT_STICKY;
        }
        try {
            ensureChannel();
            startForeground(
                    NOTIFICATION,
                    buildNotification(latest),
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
            running = this;
            if (!latest.active() || !inBackground) {
                finishService();
            }
        } catch (RuntimeException denied) {
            running = null;
            Runnable callback = pauseCallback;
            if (callback != null) {
                callback.run();
            }
            stopSelfResult(startId);
        }
        return START_NOT_STICKY;
    }

    private void ensureChannel() {
        NotificationManager manager = getSystemService(NotificationManager.class);
        if (manager != null) {
            manager.createNotificationChannel(
                    new NotificationChannel(CHANNEL, "后台下载", NotificationManager.IMPORTANCE_LOW));
        }
    }

    private void notifyProgress(Snapshot snapshot) {
        try {
            NotificationManager manager = getSystemService(NotificationManager.class);
            if (manager != null) {
                manager.notify(NOTIFICATION, buildNotification(snapshot));
            }
        } catch (RuntimeException ignored) {
        }
    }

    private Notification buildNotification(Snapshot snapshot) {
        PendingIntent open = PendingIntent.getActivity(
                this,
                0,
                new Intent(this, MainActivity.class)
                        .setAction(Intent.ACTION_MAIN)
                        .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        PendingIntent pause = PendingIntent.getService(
                this,
                1,
                new Intent(this, DownloadService.class).setAction(ACTION_PAUSE),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        String heading = snapshot.title() != null ? snapshot.title() : "GiliGili 后台下载";
        String detail;
        if (snapshot.waitingForWifi()) {
            detail = "等待 Wi-Fi 连接 · 剩余 " + Math.max(1, snapshot.activeCount()) + " 项";
        } else if (snapshot.total() > 0L) {
            int percent = (int) Math.min(100L, (snapshot.bytes() * 100L) / snapshot.total());
            detail = "正在下载 · " + percent + "% · 剩余 " + Math.max(1, snapshot.activeCount()) + " 项";
        } else {
            detail = "正在下载 · 剩余 " + Math.max(1, snapshot.activeCount()) + " 项";
        }
        Notification.Builder builder = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.listening)
                .setContentTitle(heading)
                .setContentText(detail)
                .setContentIntent(open)
                .setCategory(Notification.CATEGORY_PROGRESS)
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .setOnlyAlertOnce(true)
                .setOngoing(snapshot.active())
                .setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
                .addAction(new Notification.Action.Builder(
                        android.graphics.drawable.Icon.createWithResource(
                                this, android.R.drawable.ic_media_pause),
                        "全部暂停",
                        pause)
                        .build());
        if (snapshot.waitingForWifi()) {
            builder.setProgress(0, 0, false);
        } else if (snapshot.total() > 0L) {
            int progress = (int) Math.min(1000L, (snapshot.bytes() * 1000L) / snapshot.total());
            builder.setProgress(1000, progress, false);
        } else {
            builder.setProgress(0, 0, true);
        }
        return builder.build();
    }

    private void finishService() {
        if (running == this) {
            running = null;
        }
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelfResult(lastStart);
    }

    @Override public void onDestroy() {
        if (running == this) {
            running = null;
        }
        super.onDestroy();
    }
}
