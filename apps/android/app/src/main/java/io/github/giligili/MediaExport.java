package io.github.giligili;

import android.app.Application;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.net.Uri;
import android.os.Environment;
import android.provider.MediaStore;
import android.util.Log;
import java.io.File;
import java.io.FileInputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;

public final class MediaExport {
    private static final ExecutorService IO = Executors.newSingleThreadExecutor();

    private MediaExport() {}

    public static void save(Application application, Object value, Consumer<Map<String, Object>> callback) {
        if (!(value instanceof Map<?, ?> map)
                || !(map.get("path") instanceof String rawPath)
                || rawPath.isEmpty()) {
            callback.accept(result(false, "导出参数无效"));
            return;
        }
        String rawFilename = map.get("filename") instanceof String s && !s.isBlank() ? s : "media";
        String filename = rawFilename.replaceAll("[\\\\/:*?\"<>|\\p{Cntrl}]", "_").trim();
        if (filename.isEmpty()) filename = "media";
        boolean isVideo = Boolean.TRUE.equals(map.get("video"));
        String mime = map.get("mime") instanceof String s && !s.isBlank()
                ? s
                : (isVideo ? "video/mp4" : "image/png");
        String finalName = filename;
        IO.execute(() -> {
            try {
                File source = new File(rawPath).getCanonicalFile();
                File allowedRoot = application.getFilesDir().getCanonicalFile();
                if (!source.isFile() || !source.getPath().startsWith(allowedRoot.getPath() + File.separator)) {
                    callback.accept(result(false, "导出文件路径无效"));
                    return;
                }
                ContentResolver resolver = application.getContentResolver();
                ContentValues values = new ContentValues();
                Uri collection;
                String album;
                if (isVideo) {
                    collection = MediaStore.Video.Media.EXTERNAL_CONTENT_URI;
                    album = Environment.DIRECTORY_MOVIES + "/GiliGili";
                    values.put(MediaStore.Video.Media.DISPLAY_NAME, finalName);
                    values.put(MediaStore.Video.Media.MIME_TYPE, mime);
                    values.put(MediaStore.Video.Media.RELATIVE_PATH, album);
                    values.put(MediaStore.Video.Media.IS_PENDING, 1);
                } else {
                    collection = MediaStore.Images.Media.EXTERNAL_CONTENT_URI;
                    album = Environment.DIRECTORY_PICTURES + "/GiliGili";
                    values.put(MediaStore.Images.Media.DISPLAY_NAME, finalName);
                    values.put(MediaStore.Images.Media.MIME_TYPE, mime);
                    values.put(MediaStore.Images.Media.RELATIVE_PATH, album);
                    values.put(MediaStore.Images.Media.IS_PENDING, 1);
                }
                Uri uri = resolver.insert(collection, values);
                if (uri == null) {
                    callback.accept(result(false, "无法写入系统相册"));
                    return;
                }
                try (InputStream in = new FileInputStream(source);
                     OutputStream out = resolver.openOutputStream(uri)) {
                    if (out == null) {
                        resolver.delete(uri, null, null);
                        callback.accept(result(false, "无法打开相册输出流"));
                        return;
                    }
                    byte[] buffer = new byte[16 * 1024];
                    int read;
                    while ((read = in.read(buffer)) != -1) {
                        out.write(buffer, 0, read);
                    }
                    out.flush();
                } catch (Exception e) {
                    resolver.delete(uri, null, null);
                    throw e;
                }
                ContentValues done = new ContentValues();
                done.put(isVideo ? MediaStore.Video.Media.IS_PENDING : MediaStore.Images.Media.IS_PENDING, 0);
                resolver.update(uri, done, null, null);
                String label = isVideo ? "实况照片已保存到相册 " : "原图已保存到相册 ";
                callback.accept(result(true, label + album));
            } catch (Exception e) {
                Log.w("GiliGiliMedia", "media export failed", e);
                callback.accept(result(false, "保存到相册失败"));
            }
        });
    }

    private static Map<String, Object> result(boolean ok, String message) {
        Map<String, Object> map = new HashMap<>();
        map.put("ok", ok);
        map.put("message", message);
        return map;
    }
}
