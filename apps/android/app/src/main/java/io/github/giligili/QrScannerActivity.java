package io.github.giligili;

import android.Manifest;
import android.app.Activity;
import android.content.ContentResolver;
import android.content.Intent;
import android.content.pm.PackageManager;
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
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.concurrent.atomic.AtomicBoolean;

public final class QrScannerActivity extends Activity {
    public static final String EXTRA_RESULT = "qr_result";
    private static final int REQUEST_CAMERA = 1001;
    private static final int REQUEST_ALBUM = 1002;
    private static final int MAX_IMAGE_BYTES = 20 * 1024 * 1024;

    private static native String decodeLuma(int width, int height, byte[] luma);
    private static native String decodeImageBytes(byte[] bytes);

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
        hintView.setText("对准桌面端、TV 或网页端的登录二维码");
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

        TextView closeBtn = actionPill("返回", false);
        closeBtn.setOnClickListener(v -> finishCancelled());
        topBar.addView(closeBtn);

        TextView title = new TextView(this);
        title.setText("扫码授权登录");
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

        TextView albumBtn = actionPill("从相册选择", true);
        albumBtn.setOnClickListener(v -> openAlbumPicker());
        bottomBar.addView(albumBtn);

        torchButton = actionPill("手电筒", false);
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

    private TextView actionPill(String label, boolean accent) {
        TextView view = new TextView(this);
        view.setText(label);
        view.setTextColor(Color.WHITE);
        view.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        view.setGravity(Gravity.CENTER);
        view.setPadding(dp(18), dp(10), dp(18), dp(10));
        GradientDrawable bg = new GradientDrawable();
        bg.setCornerRadius(dp(20));
        bg.setColor(accent ? Color.rgb(251, 114, 153) : Color.argb(180, 38, 40, 48));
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
            hintView.setText("未授予相机权限，可点击下方「从相册选择」识别二维码");
        }
    }

    @Override protected void onPause() {
        resumed = false;
        closeCamera();
        stopCameraThread();
        super.onPause();
    }

    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (code != REQUEST_CAMERA) return;
        if (results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED) {
            hintView.setText("对准桌面端、TV 或网页端的登录二维码");
            if (previewView.isAvailable()) {
                openCamera();
            }
        } else {
            hintView.setText("未授予相机权限，可点击下方「从相册选择」识别二维码");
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
        hintView.setText("正在识别图片中的二维码…");
        decodingAlbum = true;
        new Thread(() -> {
            byte[] bytes = readBounded(uri);
            String result = bytes == null ? null : decodeImageBytes(bytes);
            runOnUiThread(() -> {
                decodingAlbum = false;
                if (result != null && !result.isEmpty()) {
                    finishWithResult(result);
                } else {
                    hintView.setText("未在所选图片中识别到二维码");
                    if (resumed && checkSelfPermission(Manifest.permission.CAMERA)
                            == PackageManager.PERMISSION_GRANTED && previewView.isAvailable()) {
                        startCameraThread();
                        openCamera();
                    }
                }
            });
        }, "giligili-qr-album").start();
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
            if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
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
            hintView.setText("当前设备相机不可用，可点击「从相册选择」");
            return;
        }
        try {
            String cameraId = chooseCamera(manager);
            if (cameraId == null) {
                hintView.setText("未找到可用相机，可点击「从相册选择」");
                return;
            }
            CameraCharacteristics chars = manager.getCameraCharacteristics(cameraId);
            Integer orient = chars.get(CameraCharacteristics.SENSOR_ORIENTATION);
            sensorOrientation = orient == null ? 90 : orient;
            Boolean hasFlash = chars.get(CameraCharacteristics.FLASH_INFO_AVAILABLE);
            flashAvailable = Boolean.TRUE.equals(hasFlash);
            runOnUiThread(() -> torchButton.setVisibility(flashAvailable ? View.VISIBLE : View.GONE));

            StreamConfigurationMap map = chars.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
            if (map == null) return;
            previewSize = chooseSize(map.getOutputSizes(SurfaceTexture.class), 1280, 720);
            Size analysisSize = chooseSize(map.getOutputSizes(ImageFormat.YUV_420_888), 960, 720);
            runOnUiThread(() -> configureTransform(previewView.getWidth(), previewView.getHeight()));

            imageReader = ImageReader.newInstance(
                    analysisSize.getWidth(), analysisSize.getHeight(), ImageFormat.YUV_420_888, 2);
            imageReader.setOnImageAvailableListener(onImageAvailable, cameraHandler);

            manager.openCamera(cameraId, stateCallback, cameraHandler);
        } catch (CameraAccessException | RuntimeException ignored) {
            hintView.setText("无法启动相机，可点击「从相册选择」");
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
        long targetArea = (long) targetW * targetH;
        long bestDiff = Long.MAX_VALUE;
        for (Size option : choices) {
            long area = (long) option.getWidth() * option.getHeight();
            long diff = Math.abs(area - targetArea);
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
            runOnUiThread(() -> hintView.setText("相机启动异常，可点击「从相册选择」"));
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
                            } catch (CameraAccessException | IllegalStateException ignored) {}
                        }

                        @Override public void onConfigureFailed(CameraCaptureSession session) {
                            runOnUiThread(() -> hintView.setText("相机预览初始化失败，可点击「从相册选择」"));
                        }
                    },
                    cameraHandler);
        } catch (CameraAccessException | IllegalStateException ignored) {}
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

    private final ImageReader.OnImageAvailableListener onImageAvailable = reader -> {
        Image image = reader.acquireLatestImage();
        if (image == null) return;
        if (finished.get() || !decoding.compareAndSet(false, true)) {
            image.close();
            return;
        }
        try {
            int width = image.getWidth();
            int height = image.getHeight();
            Image.Plane yPlane = image.getPlanes()[0];
            ByteBuffer buffer = yPlane.getBuffer();
            int rowStride = yPlane.getRowStride();
            int pixelStride = yPlane.getPixelStride();
            byte[] luma = new byte[width * height];
            if (pixelStride == 1 && rowStride == width) {
                buffer.get(luma);
            } else {
                byte[] row = new byte[rowStride];
                for (int y = 0; y < height; y++) {
                    int remaining = buffer.remaining();
                    if (remaining <= 0) break;
                    int toRead = Math.min(rowStride, remaining);
                    buffer.get(row, 0, toRead);
                    if (pixelStride == 1) {
                        System.arraycopy(row, 0, luma, y * width, Math.min(width, toRead));
                    } else {
                        for (int x = 0; x < width && x * pixelStride < toRead; x++) {
                            luma[y * width + x] = row[x * pixelStride];
                        }
                    }
                }
            }
            String decoded = decodeLuma(width, height, luma);
            if (decoded != null && !decoded.isEmpty()) {
                runOnUiThread(() -> finishWithResult(decoded));
            }
        } catch (RuntimeException ignored) {
        } finally {
            image.close();
            decoding.set(false);
        }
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
