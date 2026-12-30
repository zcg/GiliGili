package com.longbridge.nsh;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.util.Log;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicInteger;

final class AppUpdateInstaller {
    static final int REQUEST_UNKNOWN_SOURCES = 0x4750;
    private static final String TAG = "GiliGiliUpdate";
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final ExecutorService IO = Executors.newSingleThreadExecutor();
    private static final AtomicInteger SEQUENCE = new AtomicInteger(1);

    private record PendingInstall(File apk, NshHostReply reply) {}

    private Activity activity;
    private PendingInstall pendingPermission;
    private PendingInstall activeInstall;
    private BroadcastReceiver activeReceiver;
    private Context receiverContext;

    void attach(Activity host) {
        activity = host;
    }

    void detach(Activity host) {
        if (activity == host) {
            activity = null;
        }
    }

    void install(Activity host, Object value, NshHostReply reply) {
        activity = host;
        if (pendingPermission != null || activeInstall != null) {
            reply.resolve(result("failed", "已有安装任务正在进行。"));
            return;
        }
        if (!(value instanceof Map<?, ?> map)
                || !(map.get("path") instanceof String rawPath)
                || rawPath.isEmpty()) {
            reply.resolve(result("failed", "安装包路径无效。"));
            return;
        }
        File apk = resolveAllowedApk(host, rawPath);
        if (apk == null) {
            reply.resolve(result("failed", "找不到有效的更新安装包。"));
            return;
        }
        PackageManager pm = host.getPackageManager();
        if (!pm.canRequestPackageInstalls()) {
            Intent permissionIntent = new Intent(
                    Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:" + host.getPackageName()));
            pendingPermission = new PendingInstall(apk, reply);
            try {
                host.startActivityForResult(permissionIntent, REQUEST_UNKNOWN_SOURCES);
            } catch (RuntimeException unavailable) {
                pendingPermission = null;
                reply.resolve(result("cancelled", "请在系统设置中允许 GiliGili 安装未知应用。"));
            }
            return;
        }
        commitInstall(host, new PendingInstall(apk, reply));
    }

    void finishPermission(Activity host) {
        activity = host;
        PendingInstall job = pendingPermission;
        pendingPermission = null;
        if (job == null) return;
        if (!host.getPackageManager().canRequestPackageInstalls()) {
            job.reply().resolve(result("cancelled", "未授予安装未知应用权限。"));
            return;
        }
        if (!job.apk().isFile()) {
            job.reply().resolve(result("failed", "更新安装包已不存在，请重新下载。"));
            return;
        }
        commitInstall(host, job);
    }

    void dispose() {
        unregisterReceiver();
        PendingInstall pending = pendingPermission;
        pendingPermission = null;
        if (pending != null) {
            pending.reply().resolve(result("cancelled", null));
        }
        PendingInstall active = activeInstall;
        activeInstall = null;
        if (active != null) {
            active.reply().resolve(result("cancelled", null));
        }
        activity = null;
    }

    private void commitInstall(Activity host, PendingInstall job) {
        Context appContext = host.getApplicationContext();
        int token = SEQUENCE.getAndIncrement();
        String action = appContext.getPackageName() + ".action.APP_UPDATE_INSTALL." + token;
        activeInstall = job;

        BroadcastReceiver receiver = new BroadcastReceiver() {
            @Override public void onReceive(Context context, Intent intent) {
                handleInstallStatus(intent);
            }
        };
        registerReceiver(appContext, receiver, action);

        IO.execute(() -> {
            PackageInstaller installer = appContext.getPackageManager().getPackageInstaller();
            PackageInstaller.Session session = null;
            int sessionId = -1;
            try {
                PackageInstaller.SessionParams params =
                        new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
                params.setAppPackageName(appContext.getPackageName());
                params.setSize(job.apk().length());
                params.setInstallReason(PackageManager.INSTALL_REASON_USER);
                sessionId = installer.createSession(params);
                session = installer.openSession(sessionId);
                try (InputStream in = new FileInputStream(job.apk());
                     OutputStream out = session.openWrite("base.apk", 0, job.apk().length())) {
                    byte[] buffer = new byte[64 * 1024];
                    int read;
                    while ((read = in.read(buffer)) != -1) {
                        out.write(buffer, 0, read);
                    }
                    session.fsync(out);
                }
                Intent callbackIntent = new Intent(action).setPackage(appContext.getPackageName());
                PendingIntent sender = PendingIntent.getBroadcast(
                        appContext,
                        token,
                        callbackIntent,
                        PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_MUTABLE);
                session.commit(sender.getIntentSender());
                session.close();
                session = null;
            } catch (IOException | RuntimeException error) {
                Log.w(TAG, "package installer commit failed", error);
                if (session != null) {
                    try {
                        session.abandon();
                    } catch (RuntimeException ignored) {
                    }
                    session.close();
                } else if (sessionId >= 0) {
                    try {
                        installer.abandonSession(sessionId);
                    } catch (RuntimeException ignored) {
                    }
                }
                MAIN.post(() -> finishActive(result("failed", "无法启动系统安装程序。")));
            }
        });
    }

    private void handleInstallStatus(Intent intent) {
        if (intent == null) return;
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent confirm = readConfirmIntent(intent);
            if (confirm == null) {
                finishActive(result("failed", "系统未返回安装确认界面。"));
                return;
            }
            try {
                Activity current = activity;
                if (current != null && !current.isFinishing() && !current.isDestroyed()) {
                    current.startActivity(confirm);
                } else if (receiverContext != null) {
                    confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    receiverContext.startActivity(confirm);
                } else {
                    finishActive(result("failed", "无法打开安装确认界面。"));
                }
            } catch (RuntimeException error) {
                Log.w(TAG, "failed to launch confirmation activity", error);
                finishActive(result("failed", "无法打开系统安装确认界面。"));
            }
            return;
        }
        if (status == PackageInstaller.STATUS_SUCCESS) {
            finishActive(result("installed", null));
            return;
        }
        if (status == PackageInstaller.STATUS_FAILURE_ABORTED) {
            finishActive(result("cancelled", null));
            return;
        }
        String message = switch (status) {
            case PackageInstaller.STATUS_FAILURE_BLOCKED -> "安装被系统策略阻止。";
            case PackageInstaller.STATUS_FAILURE_CONFLICT -> "安装包签名与当前应用不一致。";
            case PackageInstaller.STATUS_FAILURE_INCOMPATIBLE -> "安装包与当前设备不兼容。";
            case PackageInstaller.STATUS_FAILURE_INVALID -> "安装包无效或已损坏。";
            case PackageInstaller.STATUS_FAILURE_STORAGE -> "设备存储空间不足，无法安装。";
            default -> "系统安装失败。";
        };
        finishActive(result("failed", message));
    }

    @SuppressWarnings("deprecation")
    private static Intent readConfirmIntent(Intent intent) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            return intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent.class);
        }
        return intent.getParcelableExtra(Intent.EXTRA_INTENT);
    }

    private void registerReceiver(Context appContext, BroadcastReceiver receiver, String action) {
        unregisterReceiver();
        IntentFilter filter = new IntentFilter(action);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            appContext.registerReceiver(receiver, filter, Context.RECEIVER_NOT_EXPORTED);
        } else {
            appContext.registerReceiver(receiver, filter);
        }
        activeReceiver = receiver;
        receiverContext = appContext;
    }

    private void unregisterReceiver() {
        BroadcastReceiver receiver = activeReceiver;
        Context context = receiverContext;
        activeReceiver = null;
        receiverContext = null;
        if (receiver != null && context != null) {
            try {
                context.unregisterReceiver(receiver);
            } catch (IllegalArgumentException ignored) {
            }
        }
    }

    private void finishActive(Map<String, Object> payload) {
        unregisterReceiver();
        PendingInstall job = activeInstall;
        activeInstall = null;
        if (job != null) {
            job.reply().resolve(payload);
        }
    }

    private static File resolveAllowedApk(Activity host, String rawPath) {
        try {
            File target = new File(rawPath).getCanonicalFile();
            File allowedRoot = new File(new File(host.getCacheDir(), "giligili"), "updates").getCanonicalFile();
            String prefix = allowedRoot.getPath() + File.separator;
            if (!target.isFile()
                    || !target.canRead()
                    || target.length() <= 0
                    || !target.getName().endsWith(".apk")
                    || !target.getPath().startsWith(prefix)) {
                return null;
            }
            return target;
        } catch (IOException | RuntimeException error) {
            return null;
        }
    }

    private static Map<String, Object> result(String status, String message) {
        Map<String, Object> map = new HashMap<>();
        map.put("status", status);
        if (message != null && !message.isEmpty()) {
            map.put("message", message);
        }
        return map;
    }
}
