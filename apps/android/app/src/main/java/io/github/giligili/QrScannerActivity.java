package io.github.giligili;

import android.Manifest;
import android.app.Activity;
import android.content.ContentResolver;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.graphics.ImageFormat;
import android.graphics.Matrix;
import android.graphics.SurfaceTexture;
import android.graphics.drawable.GradientDrawable;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.media.Image;
import android.media.ImageReader;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.SystemClock;
import android.util.Size;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.Surface;
import android.view.TextureView;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import com.google.zxing.BinaryBitmap;
import com.google.zxing.DecodeHintType;
import com.google.zxing.LuminanceSource;
import com.google.zxing.PlanarYUVLuminanceSource;
import com.google.zxing.RGBLuminanceSource;
import com.google.zxing.ReaderException;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.Collections;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;

public final class QrScannerActivity extends Activity {
    public static final int RESULT_PASTE = RESULT_FIRST_USER;
    public static final String EXTRA_RESULT = "qr_result";
    private static final int REQUEST_CAMERA = 1001;
    private static final int REQUEST_ALBUM = 1002;
    private static final int MAX_IMAGE_BYTES = 20 * 1024 * 1024;
    private static final int MAX_IMAGE_SIDE = 2048;
    private static final int SCREEN_LUMA_THRESHOLD = 100;
    private static final long SCAN_INTERVAL_MS = 120;
    private final ExecutorService decoder = Executors.newSingleThreadExecutor(
            work -> new Thread(work, "giligili-qr-decode"));
    private long lastScan;

    private TextureView previewView;
    private TextView hintView;
    private TextView torchButton;
    private LinearLayout topBar;
    private LinearLayout bottomBar;

    private HandlerThread cameraThread;
    private Handler cameraHandler;
    private CameraDevice cameraDevice;
    private CameraCaptureSession captureSession;
    private ImageReader imageReader;
    private CaptureRequest.Builder previewRequest;
    private Size previewSize;
    private int sensorOrientation;
    private boolean flashAvailable;
    private boolean torchEnabled;
    private final AtomicBoolean decoding = new AtomicBoolean(false);
    private final AtomicBoolean finished = new AtomicBoolean(false);
    private volatile boolean resumed;
    private volatile boolean decodingAlbum;
    private boolean permissionRequested;

    @Override protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        getWindow().setStatusBarColor(Color.TRANSPARENT);
        getWindow().setNavigationBarColor(Color.TRANSPARENT);
        getWindow().setDecorFitsSystemWindows(false);
        setContentView(buildContent());
    }

    private View buildContent() {
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(Color.BLACK);

        previewView = new TextureView(this);
        previewView.setSurfaceTextureListener(surfaceListener);
        root.addView(previewView, new FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT));

        View reticle = new View(this);
        GradientDrawable reticleBg = new GradientDrawable();
        reticleBg.setColor(Color.TRANSPARENT);
        reticleBg.setCornerRadius(dp(12));
        reticleBg.setStroke(dp(2), Color.argb(220, 251, 114, 153));
        reticle.setBackground(reticleBg);
        int box = dp(248);
        FrameLayout.LayoutParams reticleParams = new FrameLayout.LayoutParams(box, box);
        reticleParams.gravity = Gravity.CENTER;
        root.addView(reticle, reticleParams);

        hintView = new TextView(this);
        hintView.setText("对准登录二维码");
        hintView.setTextColor(Color.argb(230, 245, 245, 247));
        hintView.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        hintView.setGravity(Gravity.CENTER);
        hintView.setPadding(dp(20), dp(8), dp(20), dp(8));
        GradientDrawable hintBg = new GradientDrawable();
        hintBg.setColor(Color.argb(145, 16, 17, 20));
        hintBg.setCornerRadius(dp(16));
        hintView.setBackground(hintBg);
        FrameLayout.LayoutParams hintParams = new FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT);
        hintParams.gravity = Gravity.CENTER;
        hintParams.topMargin = dp(164);
        root.addView(hintView, hintParams);

        topBar = new LinearLayout(this);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(16), dp(12), dp(16), dp(12));
        topBar.setBackgroundColor(Color.argb(135, 12, 13, 16));

        TextView closeBtn = actionPill("返回");
        closeBtn.setOnClickListener(v -> finishCancelled());
        topBar.addView(closeBtn);

        TextView title = new TextView(this);
        title.setText("扫码授权");
        title.setTextColor(Color.WHITE);
        title.setTextSize(TypedValue.COMPLEX_UNIT_SP, 17);
        LinearLayout.LayoutParams titleParams = new LinearLayout.LayoutParams(
                0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
        titleParams.leftMargin = dp(12);
        topBar.addView(title, titleParams);

        FrameLayout.LayoutParams topParams = new FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT);
        topParams.gravity = Gravity.TOP;
        root.addView(topBar, topParams);

        bottomBar = new LinearLayout(this);
        bottomBar.setOrientation(LinearLayout.HORIZONTAL);
        bottomBar.setGravity(Gravity.CENTER);
        bottomBar.setPadding(dp(20), dp(16), dp(20), dp(20));
        bottomBar.setBackgroundColor(Color.argb(150, 12, 13, 16));

        TextView albumBtn = actionPill("相册");
        albumBtn.setOnClickListener(v -> openAlbumPicker());
        bottomBar.addView(albumBtn);

        TextView pasteButton = actionPill("粘贴");
        pasteButton.setOnClickListener(v -> {
            if (!finished.compareAndSet(false, true)) return;
            setResult(RESULT_PASTE);
            finish();
        });
        LinearLayout.LayoutParams pasteParams = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        pasteParams.leftMargin = dp(14);
        bottomBar.addView(pasteButton, pasteParams);

        torchButton = actionPill("手电筒");
        LinearLayout.LayoutParams torchParams = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        torchParams.leftMargin = dp(14);
        torchButton.setVisibility(View.GONE);
        torchButton.setOnClickListener(v -> toggleTorch());
        bottomBar.addView(torchButton, torchParams);

        FrameLayout.LayoutParams bottomParams = new FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT);
        bottomParams.gravity = Gravity.BOTTOM;
        root.addView(bottomBar, bottomParams);

        root.setOnApplyWindowInsetsListener((view, insets) -> {
            android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars());
            topBar.setPadding(dp(16) + bars.left, dp(12) + bars.top, dp(16) + bars.right, dp(12));
            bottomBar.setPadding(dp(20) + bars.left, dp(16), dp(20) + bars.right, dp(20) + bars.bottom);
            return insets;
        });

        return root;
    }

    private TextView actionPill(String label) {
        TextView view = new TextView(this);
        view.setText(label);
        view.setTextColor(Color.WHITE);
        view.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        view.setGravity(Gravity.CENTER);
        view.setPadding(dp(18), dp(10), dp(18), dp(10));
        GradientDrawable bg = new GradientDrawable();
        bg.setCornerRadius(dp(20));
        bg.setColor(Color.argb(180, 38, 40, 48));
        view.setBackground(bg);
        return view;
    }

    private int dp(int value) {
        return Math.round(TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP, value, getResources().getDisplayMetrics()));
    }

    @Override protected void onResume() {
        super.onResume();
        resumed = true;
        if (decodingAlbum || finished.get()) return;
        startCameraThread();
        if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            if (previewView.isAvailable()) {
                openCamera();
            }
        } else if (!permissionRequested) {
            permissionRequested = true;
            requestPermissions(new String[]{Manifest.permission.CAMERA}, REQUEST_CAMERA);
        } else {
            hintView.setText("未开启相机权限，可从相册选择");
        }
    }

    @Override protected void onPause() {
        resumed = false;
        closeCamera();
        stopCameraThread();
        super.onPause();
    }

    @Override protected void onDestroy() {
        decoder.shutdownNow();
        super.onDestroy();
    }

    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (code != REQUEST_CAMERA) return;
        if (results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED) {
            hintView.setText("对准登录二维码");
            if (previewView.isAvailable()) {
                openCamera();
            }
        } else {
            hintView.setText("未开启相机权限，可从相册选择");
        }
    }

    private void openAlbumPicker() {
        Intent intent = new Intent(Intent.ACTION_GET_CONTENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("image/*");
        try {
            startActivityForResult(intent, REQUEST_ALBUM);
        } catch (RuntimeException ignored) {
            hintView.setText("无法打开系统相册");
        }
    }

    @Override protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != REQUEST_ALBUM || resultCode != RESULT_OK || data == null) return;
        Uri uri = data.getData();
        if (uri == null || !ContentResolver.SCHEME_CONTENT.equals(uri.getScheme())) return;
        hintView.setText("正在识别…");
        decodingAlbum = true;
        decoder.execute(() -> {
            byte[] bytes = readBounded(uri);
            String result = bytes == null ? null : decodeImageBytes(bytes);
            runOnUiThread(() -> {
                if (finished.get() || isDestroyed()) return;
                decodingAlbum = false;
                if (result != null && !result.isEmpty()) {
                    finishWithResult(result);
                } else {
                    hintView.setText("未识别到二维码，请换一张图片");
                    if (resumed && checkSelfPermission(Manifest.permission.CAMERA)
                            == PackageManager.PERMISSION_GRANTED && previewView.isAvailable()) {
                        startCameraThread();
                        openCamera();
                    }
                }
            });
        });
    }

    private byte[] readBounded(Uri uri) {
        try (InputStream input = getContentResolver().openInputStream(uri)) {
            if (input == null) return null;
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[16384];
            int total = 0;
            int read;
            while ((read = input.read(buf)) != -1) {
                total += read;
                if (total > MAX_IMAGE_BYTES) return null;
                out.write(buf, 0, read);
            }
            return out.toByteArray();
        } catch (IOException | RuntimeException ignored) {
            return null;
        }
    }

    private final TextureView.SurfaceTextureListener surfaceListener = new TextureView.SurfaceTextureListener() {
        @Override public void onSurfaceTextureAvailable(SurfaceTexture surface, int width, int height) {
            if (resumed && !decodingAlbum
                    && checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                openCamera();
            }
        }

        @Override public void onSurfaceTextureSizeChanged(SurfaceTexture surface, int width, int height) {
            configureTransform(width, height);
        }

        @Override public boolean onSurfaceTextureDestroyed(SurfaceTexture surface) {
            return true;
        }

        @Override public void onSurfaceTextureUpdated(SurfaceTexture surface) {}
    };

    private void startCameraThread() {
        if (cameraThread != null) return;
        cameraThread = new HandlerThread("giligili-qr-camera");
        cameraThread.start();
        cameraHandler = new Handler(cameraThread.getLooper());
    }

    private void stopCameraThread() {
        if (cameraThread == null) return;
        cameraThread.quitSafely();
        try {
            cameraThread.join(1000);
        } catch (InterruptedException ignored) {
            Thread.currentThread().interrupt();
        }
        cameraThread = null;
        cameraHandler = null;
    }

    private void openCamera() {
        if (cameraDevice != null || cameraHandler == null) return;
        CameraManager manager = getSystemService(CameraManager.class);
        if (manager == null) {
            hintView.setText("相机不可用，可从相册选择");
            return;
        }
        try {
            String cameraId = chooseCamera(manager);
            if (cameraId == null) {
                hintView.setText("相机不可用，可从相册选择");
                return;
            }
            CameraCharacteristics chars = manager.getCameraCharacteristics(cameraId);
            Integer orient = chars.get(CameraCharacteristics.SENSOR_ORIENTATION);
            sensorOrientation = orient == null ? 90 : orient;
            Boolean hasFlash = chars.get(CameraCharacteristics.FLASH_INFO_AVAILABLE);
            flashAvailable = Boolean.TRUE.equals(hasFlash);
            runOnUiThread(() -> torchButton.setVisibility(flashAvailable ? View.VISIBLE : View.GONE));

            StreamConfigurationMap map = chars.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
            if (map == null) {
                hintView.setText("相机不可用，可从相册选择");
                return;
            }
            previewSize = chooseSize(map.getOutputSizes(SurfaceTexture.class), 1280, 720);
            Size analysisSize = chooseSize(map.getOutputSizes(ImageFormat.YUV_420_888), 1920, 1080);
            runOnUiThread(() -> configureTransform(previewView.getWidth(), previewView.getHeight()));

            imageReader = ImageReader.newInstance(
                    analysisSize.getWidth(), analysisSize.getHeight(), ImageFormat.YUV_420_888, 2);
            imageReader.setOnImageAvailableListener(onImageAvailable, cameraHandler);
            ImageReader activeReader = imageReader;
            hintView.setText("对准登录二维码");
            hintView.postDelayed(() -> {
                if (resumed && imageReader == activeReader && captureSession != null && !finished.get()) {
                    hintView.setText("请靠近二维码，保持画面清晰");
                }
            }, 3000);

            manager.openCamera(cameraId, stateCallback, cameraHandler);
        } catch (CameraAccessException | RuntimeException ignored) {
            hintView.setText("相机不可用，可从相册选择");
        }
    }

    private String chooseCamera(CameraManager manager) throws CameraAccessException {
        String fallback = null;
        for (String id : manager.getCameraIdList()) {
            CameraCharacteristics chars = manager.getCameraCharacteristics(id);
            Integer facing = chars.get(CameraCharacteristics.LENS_FACING);
            if (facing != null && facing == CameraCharacteristics.LENS_FACING_BACK) {
                return id;
            }
            if (fallback == null) fallback = id;
        }
        return fallback;
    }

    private static Size chooseSize(Size[] choices, int targetW, int targetH) {
        if (choices == null || choices.length == 0) return new Size(targetW, targetH);
        Size best = choices[0];
        long bestDiff = Long.MAX_VALUE;
        for (Size option : choices) {
            long diff = Math.abs(option.getWidth() - targetW) + Math.abs(option.getHeight() - targetH);
            if (diff < bestDiff) {
                best = option;
                bestDiff = diff;
            }
        }
        return best;
    }

    private void configureTransform(int viewWidth, int viewHeight) {
        if (previewSize == null || viewWidth <= 0 || viewHeight <= 0) return;
        boolean rotated = sensorOrientation == 90 || sensorOrientation == 270;
        float bufferWidth = rotated ? previewSize.getHeight() : previewSize.getWidth();
        float bufferHeight = rotated ? previewSize.getWidth() : previewSize.getHeight();
        float scaleX = viewWidth / bufferWidth;
        float scaleY = viewHeight / bufferHeight;
        float scale = Math.max(scaleX, scaleY);
        float scaledWidth = bufferWidth * scale;
        float scaledHeight = bufferHeight * scale;
        Matrix matrix = new Matrix();
        matrix.setScale(scaledWidth / viewWidth, scaledHeight / viewHeight,
                viewWidth / 2f, viewHeight / 2f);
        previewView.setTransform(matrix);
    }

    private final CameraDevice.StateCallback stateCallback = new CameraDevice.StateCallback() {
        @Override public void onOpened(CameraDevice camera) {
            if (!resumed || finished.get() || isFinishing() || isDestroyed()) {
                camera.close();
                return;
            }
            cameraDevice = camera;
            startPreviewSession();
        }

        @Override public void onDisconnected(CameraDevice camera) {
            camera.close();
            if (cameraDevice == camera) cameraDevice = null;
        }

        @Override public void onError(CameraDevice camera, int error) {
            camera.close();
            if (cameraDevice == camera) cameraDevice = null;
            runOnUiThread(() -> hintView.setText("相机不可用，可从相册选择"));
        }
    };

    private void startPreviewSession() {
        if (cameraDevice == null || imageReader == null || !previewView.isAvailable()) return;
        SurfaceTexture texture = previewView.getSurfaceTexture();
        if (texture == null) return;
        if (previewSize != null) {
            texture.setDefaultBufferSize(previewSize.getWidth(), previewSize.getHeight());
        }
        Surface previewSurface = new Surface(texture);
        Surface analysisSurface = imageReader.getSurface();
        try {
            previewRequest = cameraDevice.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
            previewRequest.addTarget(previewSurface);
            previewRequest.addTarget(analysisSurface);
            previewRequest.set(CaptureRequest.CONTROL_AF_MODE,
                    CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE);
            previewRequest.set(CaptureRequest.FLASH_MODE,
                    torchEnabled ? CaptureRequest.FLASH_MODE_TORCH : CaptureRequest.FLASH_MODE_OFF);
            cameraDevice.createCaptureSession(
                    Arrays.asList(previewSurface, analysisSurface),
                    new CameraCaptureSession.StateCallback() {
                        @Override public void onConfigured(CameraCaptureSession session) {
                            if (cameraDevice == null) return;
                            captureSession = session;
                            try {
                                session.setRepeatingRequest(previewRequest.build(), null, cameraHandler);
                            } catch (CameraAccessException | IllegalStateException ignored) {
                                runOnUiThread(() -> hintView.setText("相机不可用，可从相册选择"));
                            }
                        }

                        @Override public void onConfigureFailed(CameraCaptureSession session) {
                            runOnUiThread(() -> hintView.setText("相机不可用，可从相册选择"));
                        }
                    },
                    cameraHandler);
        } catch (CameraAccessException | IllegalStateException ignored) {
            runOnUiThread(() -> hintView.setText("相机不可用，可从相册选择"));
        }
    }

    private void toggleTorch() {
        if (!flashAvailable || captureSession == null || previewRequest == null) return;
        torchEnabled = !torchEnabled;
        previewRequest.set(CaptureRequest.FLASH_MODE,
                torchEnabled ? CaptureRequest.FLASH_MODE_TORCH : CaptureRequest.FLASH_MODE_OFF);
        try {
            captureSession.setRepeatingRequest(previewRequest.build(), null, cameraHandler);
            torchButton.setText(torchEnabled ? "关闭手电" : "手电筒");
        } catch (CameraAccessException | IllegalStateException ignored) {}
    }

    private static String decode(LuminanceSource source) {
        String decoded = readCode(source);
        if (decoded != null) return decoded;
        int width = source.getWidth();
        int height = source.getHeight();
        byte[] pixels = source.getMatrix();
        byte[] contrast = new byte[width * height];
        for (int i = 0; i < contrast.length; i++) {
            contrast[i] = (byte) ((pixels[i] & 255) < SCREEN_LUMA_THRESHOLD ? 0 : 255);
        }
        return readCode(new PlanarYUVLuminanceSource(contrast, width, height, 0, 0, width, height, false));
    }

    private static String readCode(LuminanceSource source) {
        try {
            BinaryBitmap bitmap = new BinaryBitmap(new HybridBinarizer(source));
            return new QRCodeReader().decode(bitmap,
                    Collections.singletonMap(DecodeHintType.TRY_HARDER, true)).getText();
        } catch (ReaderException | RuntimeException ignored) {
            return null;
        }
    }

    private static String decodeImageBytes(byte[] bytes) {
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inJustDecodeBounds = true;
        BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
        if (options.outWidth <= 0 || options.outHeight <= 0) return null;
        options.inJustDecodeBounds = false;
        options.inSampleSize = 1;
        while (Math.max(options.outWidth, options.outHeight) / options.inSampleSize > MAX_IMAGE_SIDE) {
            options.inSampleSize *= 2;
        }
        Bitmap bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
        if (bitmap == null) return null;
        int width = bitmap.getWidth();
        int height = bitmap.getHeight();
        int[] pixels = new int[width * height];
        bitmap.getPixels(pixels, 0, width, 0, 0, width, height);
        bitmap.recycle();
        return decode(new RGBLuminanceSource(width, height, pixels));
    }

    private static PlanarYUVLuminanceSource centerLuma(Image image) {
        int side = Math.min(image.getWidth(), image.getHeight());
        Image.Plane plane = image.getPlanes()[0];
        ByteBuffer buffer = plane.getBuffer();
        int rowStride = plane.getRowStride();
        int pixelStride = plane.getPixelStride();
        int start = buffer.position() + (image.getHeight() - side) / 2 * rowStride
                + (image.getWidth() - side) / 2 * pixelStride;
        byte[] luma = new byte[side * side];
        for (int y = 0; y < side; y++) {
            int offset = start + y * rowStride;
            if (pixelStride == 1) {
                buffer.position(offset);
                buffer.get(luma, y * side, side);
            } else {
                for (int x = 0; x < side; x++) {
                    luma[y * side + x] = buffer.get(offset + x * pixelStride);
                }
            }
        }
        return new PlanarYUVLuminanceSource(luma, side, side, 0, 0, side, side, false);
    }

    private final ImageReader.OnImageAvailableListener onImageAvailable = reader -> {
        PlanarYUVLuminanceSource frame;
        try (Image image = reader.acquireLatestImage()) {
            long now = SystemClock.elapsedRealtime();
            if (image == null || !resumed || finished.get() || decodingAlbum
                    || now - lastScan < SCAN_INTERVAL_MS || decoding.get()) return;
            lastScan = now;
            frame = centerLuma(image);
        } catch (IllegalStateException ignored) {
            return;
        }
        decoding.set(true);
        decoder.execute(() -> {
            try {
                String result = decode(frame);
                if (result != null && !result.isEmpty()) {
                    runOnUiThread(() -> {
                        if (resumed && reader == imageReader && !decodingAlbum) finishWithResult(result);
                    });
                }
            } finally {
                decoding.set(false);
            }
        });
    };

    private void closeCamera() {
        if (captureSession != null) {
            captureSession.close();
            captureSession = null;
        }
        if (cameraDevice != null) {
            cameraDevice.close();
            cameraDevice = null;
        }
        if (imageReader != null) {
            imageReader.close();
            imageReader = null;
        }
        torchEnabled = false;
    }

    private void finishWithResult(String value) {
        if (!finished.compareAndSet(false, true)) return;
        setResult(RESULT_OK, new Intent().putExtra(EXTRA_RESULT, value));
        finish();
    }

    private void finishCancelled() {
        if (!finished.compareAndSet(false, true)) return;
        setResult(RESULT_CANCELED);
        finish();
    }

    @Override @SuppressWarnings("deprecation")
    public void onBackPressed() {
        finishCancelled();
    }
}
