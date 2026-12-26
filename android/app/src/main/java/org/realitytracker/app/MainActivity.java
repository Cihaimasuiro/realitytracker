package org.realitytracker.app;

import android.app.Activity;
import android.app.NativeActivity;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.view.DisplayCutout;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;

public class MainActivity extends NativeActivity {
    private static final int REQ_OPEN_DEMO = 4107;
    private static final int MAX_DEMO_BYTES = 64 * 1024 * 1024;

    static {
        System.loadLibrary("realitytracker");
    }

    private static native void nativeSetSafeInsets(int top, int right, int bottom, int left);
    private static native void nativeOnPause();
    private static native void nativeOnResume();
    private static native void nativeOnDemoBytes(String displayName, byte[] data);

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        configureWindow();
        attachInsetsListener();
        handleIncomingIntent(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleIncomingIntent(intent);
    }

    @Override
    protected void onPause() {
        nativeOnPause();
        super.onPause();
    }

    @Override
    protected void onResume() {
        super.onResume();
        nativeOnResume();
        View decor = getWindow().getDecorView();
        decor.requestApplyInsets();
    }

    /** Invoked via JNI from Rust when the user taps OPEN LOCAL .PRDEMO FILE. */
    @SuppressWarnings("unused")
    public void openDocumentPicker() {
        runOnUiThread(() -> {
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("*/*");
            try {
                startActivityForResult(intent, REQ_OPEN_DEMO);
            } catch (Exception ignored) {
                // Device without DocumentsUI; ignore gracefully.
            }
        });
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == REQ_OPEN_DEMO && resultCode == Activity.RESULT_OK && data != null) {
            Uri uri = data.getData();
            if (uri != null) {
                loadUriAsync(uri);
            }
        }
    }

    private void handleIncomingIntent(Intent intent) {
        if (intent == null) {
            return;
        }
        String action = intent.getAction();
        if (Intent.ACTION_VIEW.equals(action)) {
            Uri uri = intent.getData();
            if (uri != null) {
                loadUriAsync(uri);
            }
        }
    }

    private void loadUriAsync(Uri uri) {
        new Thread(() -> {
            String name = queryDisplayName(uri);
            try (InputStream in = getContentResolver().openInputStream(uri)) {
                if (in == null) {
                    return;
                }
                ByteArrayOutputStream out = new ByteArrayOutputStream(65536);
                byte[] buf = new byte[16384];
                int total = 0;
                int n;
                while ((n = in.read(buf)) > 0) {
                    if (total + n > MAX_DEMO_BYTES) {
                        return;
                    }
                    out.write(buf, 0, n);
                    total += n;
                }
                if (total > 0) {
                    nativeOnDemoBytes(name, out.toByteArray());
                }
            } catch (Exception ignored) {
                // Unreadable URI; leave current state intact.
            }
        }, "prdemo-uri-reader").start();
    }

    private String queryDisplayName(Uri uri) {
        try (Cursor c = getContentResolver().query(
                uri,
                new String[]{OpenableColumns.DISPLAY_NAME},
                null,
                null,
                null
        )) {
            if (c != null && c.moveToFirst()) {
                int idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (idx >= 0) {
                    String s = c.getString(idx);
                    if (s != null && !s.isEmpty()) {
                        return s;
                    }
                }
            }
        } catch (Exception ignored) {
        }
        String last = uri.getLastPathSegment();
        return (last != null && !last.isEmpty()) ? last : "replay.PRdemo";
    }

    @SuppressWarnings("deprecation")
    private void configureWindow() {
        Window window = getWindow();
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            WindowManager.LayoutParams lp = window.getAttributes();
            lp.layoutInDisplayCutoutMode =
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            window.setAttributes(lp);
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            WindowInsetsController controller = window.getInsetsController();
            if (controller != null) {
                controller.setSystemBarsAppearance(
                        0,
                        WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                                | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
                );
            }
        } else {
            window.setStatusBarColor(0xFF080B0E);
            window.setNavigationBarColor(0xFF080B0E);
        }
    }

    @SuppressWarnings("deprecation")
    private void attachInsetsListener() {
        View decor = getWindow().getDecorView();
        decor.setOnApplyWindowInsetsListener((view, insets) -> {
            int top;
            int right;
            int bottom;
            int left;
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                Insets bars = insets.getInsets(
                        WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout()
                );
                top = bars.top;
                right = bars.right;
                bottom = bars.bottom;
                left = bars.left;
            } else {
                top = insets.getSystemWindowInsetTop();
                right = insets.getSystemWindowInsetRight();
                bottom = insets.getSystemWindowInsetBottom();
                left = insets.getSystemWindowInsetLeft();
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                    DisplayCutout cutout = insets.getDisplayCutout();
                    if (cutout != null) {
                        top = Math.max(top, cutout.getSafeInsetTop());
                        right = Math.max(right, cutout.getSafeInsetRight());
                        bottom = Math.max(bottom, cutout.getSafeInsetBottom());
                        left = Math.max(left, cutout.getSafeInsetLeft());
                    }
                }
            }
            nativeSetSafeInsets(top, right, bottom, left);
            return view.onApplyWindowInsets(insets);
        });
        decor.requestApplyInsets();
    }
}
