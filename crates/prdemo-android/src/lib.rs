//! Android `NativeActivity` entry point (`librealitytracker.so`), APK `AssetManager` and
//! app-storage `MapLoader`, `WindowInsets` bridge, SAF `.PRdemo` picker / `ACTION_VIEW`
//! receiver, and OpenGL ES resume guard.
//!
//! Only compiles active code on `target_os = "android"`; non-Android workspace
//! checks stay instant and zero-overhead.

#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(target_os = "android")]
mod android_impl {
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::fs;
    use std::io::Read;
    use std::path::PathBuf;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
    use std::sync::{Arc, Mutex};

    use android_activity::AndroidApp;
    use eframe::egui::Ui;
    use jni_sys::{
        jbyte, jbyteArray, jclass, jint, jobject, jsize, jstring, JNIEnv, JavaVM, JNI_EDETACHED,
        JNI_OK, JNI_VERSION_1_6,
    };
    use prdemo_app::app::StartError;
    use prdemo_app::cli::LaunchArgs;
    use prdemo_app::{SafeInsets, TrackerApp};
    use prdemo_assets::maps::is_safe_map_name;
    use prdemo_assets::{decode_map_image, AssetError, MapLoader, RgbaTexture};

    /// Physical-pixel safe-area insets pushed from `MainActivity.java`.
    static INSET_TOP_PX: AtomicI32 = AtomicI32::new(0);
    static INSET_RIGHT_PX: AtomicI32 = AtomicI32::new(0);
    static INSET_BOTTOM_PX: AtomicI32 = AtomicI32::new(0);
    static INSET_LEFT_PX: AtomicI32 = AtomicI32::new(0);
    /// Set by `MainActivity.onResume()` after the first pause so GL textures are re-uploaded cleanly.
    static RESUME_PENDING: AtomicBool = AtomicBool::new(false);
    static HAS_PAUSED: AtomicBool = AtomicBool::new(false);
    /// Inbox for `.PRdemo` bytes opened via Android SAF (`ACTION_OPEN_DOCUMENT`) or `ACTION_VIEW` intent.
    static PENDING_DEMO: Mutex<Option<(String, Vec<u8>)>> = Mutex::new(None);

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_org_realitytracker_app_MainActivity_nativeSetSafeInsets(
        _env: *mut JNIEnv,
        _class: jclass,
        top: jint,
        right: jint,
        bottom: jint,
        left: jint,
    ) {
        INSET_TOP_PX.store(top.max(0), Ordering::Relaxed);
        INSET_RIGHT_PX.store(right.max(0), Ordering::Relaxed);
        INSET_BOTTOM_PX.store(bottom.max(0), Ordering::Relaxed);
        INSET_LEFT_PX.store(left.max(0), Ordering::Relaxed);
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_org_realitytracker_app_MainActivity_nativeOnPause(
        _env: *mut JNIEnv,
        _class: jclass,
    ) {
        HAS_PAUSED.store(true, Ordering::Release);
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_org_realitytracker_app_MainActivity_nativeOnResume(
        _env: *mut JNIEnv,
        _class: jclass,
    ) {
        if HAS_PAUSED.load(Ordering::Acquire) {
            RESUME_PENDING.store(true, Ordering::Release);
        }
    }

    /// Receives `.PRdemo` bytes selected via Android SAF or an `ACTION_VIEW` intent.
    ///
    /// # Safety
    /// Called exclusively by the ART/JVM JNI bridge for `MainActivity.nativeOnDemoBytes`:
    /// `env` must be a valid `JNIEnv*` for the calling thread, `name_jstr` must be null or
    /// a valid JNI `jstring` reference, and `data_arr` must be null or a valid `jbyteArray`.
    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn Java_org_realitytracker_app_MainActivity_nativeOnDemoBytes(
        env: *mut JNIEnv,
        _class: jclass,
        name_jstr: jstring,
        data_arr: jbyteArray,
    ) {
        if env.is_null() || data_arr.is_null() {
            return;
        }
        // SAFETY: `env` was checked non-null and points to a valid JNIEnv* table supplied by ART.
        let fns = unsafe { &(**env).v1_6 };

        let display_name = if name_jstr.is_null() {
            "replay.PRdemo".to_owned()
        } else {
            // SAFETY: `env` and `name_jstr` are valid non-null JNI references for this call frame.
            let chars = unsafe { (fns.GetStringUTFChars)(env, name_jstr, ptr::null_mut()) };
            if chars.is_null() {
                "replay.PRdemo".to_owned()
            } else {
                // SAFETY: `GetStringUTFChars` returns a NUL-terminated UTF-8 buffer valid until
                // `ReleaseStringUTFChars` is called immediately below.
                let s = unsafe { CStr::from_ptr(chars) }
                    .to_string_lossy()
                    .into_owned();
                // SAFETY: `chars` was returned by `GetStringUTFChars` for `(env, name_jstr)`.
                unsafe { (fns.ReleaseStringUTFChars)(env, name_jstr, chars) };
                s
            }
        };

        // SAFETY: `data_arr` was checked non-null and is a valid JNI `jbyteArray` reference.
        let len = unsafe { (fns.GetArrayLength)(env, data_arr) };
        if len <= 0 || len > 64 * 1024 * 1024 {
            return;
        }
        let mut buf = vec![0u8; len as usize];
        // SAFETY: `buf` has exact length `len` (`0 < len <= 64 MiB`), so writing `len` `jbyte`s
        // starting at offset 0 stays strictly within `buf`'s allocation.
        unsafe {
            (fns.GetByteArrayRegion)(
                env,
                data_arr,
                0 as jsize,
                len,
                buf.as_mut_ptr().cast::<jbyte>(),
            );
        }
        if let Ok(mut guard) = PENDING_DEMO.lock() {
            *guard = Some((display_name, buf));
        }
    }

    fn current_insets_px() -> [i32; 4] {
        [
            INSET_TOP_PX.load(Ordering::Relaxed),
            INSET_RIGHT_PX.load(Ordering::Relaxed),
            INSET_BOTTOM_PX.load(Ordering::Relaxed),
            INSET_LEFT_PX.load(Ordering::Relaxed),
        ]
    }

    /// Invokes `MainActivity.openDocumentPicker()` via JNI so Android's SAF picker opens cleanly.
    fn trigger_android_document_picker(app: &AndroidApp) {
        let vm_ptr = app.vm_as_ptr().cast::<JavaVM>();
        let activity_ptr = app.activity_as_ptr() as jobject;
        if vm_ptr.is_null() || activity_ptr.is_null() {
            return;
        }
        call_activity_void_method(vm_ptr, activity_ptr, c"openDocumentPicker", c"()V");
    }

    fn call_activity_void_method(
        vm_ptr: *mut JavaVM,
        activity: jobject,
        method_name: &CStr,
        sig: &CStr,
    ) {
        // SAFETY: `vm_ptr` and `activity` were checked non-null in the caller and come directly
        // from `AndroidApp::vm_as_ptr` / `activity_as_ptr` for the live NativeActivity process.
        // We attach the current thread if detached, clean up the local class ref, clear any
        // pending Java exception, and detach if we attached.
        unsafe {
            let vm_fns = &(**vm_ptr).v1_4;
            let mut raw_env: *mut c_void = ptr::null_mut();
            let mut attached = false;

            let rc = (vm_fns.GetEnv)(vm_ptr, &mut raw_env, JNI_VERSION_1_6);
            if rc == JNI_EDETACHED {
                if (vm_fns.AttachCurrentThread)(vm_ptr, &mut raw_env, ptr::null_mut()) != JNI_OK {
                    return;
                }
                attached = true;
            } else if rc != JNI_OK {
                return;
            }

            let env = raw_env.cast::<JNIEnv>();
            if !env.is_null() {
                let env_fns = &(**env).v1_6;
                let cls = (env_fns.GetObjectClass)(env, activity);
                if !cls.is_null() {
                    let mid = (env_fns.GetMethodID)(
                        env,
                        cls,
                        method_name.as_ptr().cast::<c_char>(),
                        sig.as_ptr().cast::<c_char>(),
                    );
                    if !mid.is_null() {
                        (env_fns.CallVoidMethodA)(env, activity, mid, ptr::null());
                    }
                    (env_fns.DeleteLocalRef)(env, cls);
                }
                if (env_fns.ExceptionCheck)(env) {
                    (env_fns.ExceptionClear)(env);
                }
            }

            if attached {
                let _ = (vm_fns.DetachCurrentThread)(vm_ptr);
            }
        }
    }

    /// Reads WebP/PNG minimaps from app-specific external/internal override storage first,
    /// falling back to uncompressed APK `assets/` (`packed_maps` bundled inside the APK).
    struct AndroidMapLoader {
        app: AndroidApp,
        storage_dirs: Vec<PathBuf>,
    }

    impl AndroidMapLoader {
        fn new(app: AndroidApp) -> Self {
            let mut storage_dirs = Vec::new();
            if let Some(ext) = app.external_data_path() {
                let dir = ext.join("packed_maps");
                let _ = fs::create_dir_all(&dir);
                storage_dirs.push(dir);
            }
            if let Some(internal) = app.internal_data_path() {
                let dir = internal.join("packed_maps");
                if !storage_dirs.contains(&dir) {
                    storage_dirs.push(dir);
                }
            }
            Self { app, storage_dirs }
        }
    }

    fn read_asset_bytes(app: &AndroidApp, rel_path: &str) -> Result<Vec<u8>, AssetError> {
        let c_path = CString::new(rel_path)
            .map_err(|e| AssetError::ImageDecode(format!("invalid asset path: {e}")))?;
        let manager = app.asset_manager();
        let mut asset = manager
            .open(&c_path)
            .ok_or_else(|| AssetError::MapNotFound {
                map_name: rel_path.to_owned(),
            })?;
        let mut bytes = Vec::new();
        asset.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    impl MapLoader for AndroidMapLoader {
        fn load_map(&self, map_name: &str) -> Result<(RgbaTexture, String), AssetError> {
            let lower = map_name.trim().to_ascii_lowercase();
            if !is_safe_map_name(&lower) {
                return Err(AssetError::MapNotFound { map_name: lower });
            }

            // 1. User per-map overrides in app-specific external / internal files dir
            for dir in &self.storage_dirs {
                for ext in ["webp", "png"] {
                    let candidate = dir.join(format!("{lower}.{ext}"));
                    if candidate.is_file() {
                        let bytes = fs::read(&candidate)?;
                        let tex = decode_map_image(&bytes)?;
                        return Ok((tex, candidate.display().to_string()));
                    }
                }
            }

            // 2. Bundled APK AssetManager (`assets/<map>.webp` or `assets/packed_maps/<map>.webp`)
            let direct = format!("{lower}.webp");
            let nested = format!("packed_maps/{lower}.webp");
            let bytes = read_asset_bytes(&self.app, &direct)
                .or_else(|_| read_asset_bytes(&self.app, &nested))?;
            let tex = decode_map_image(&bytes)?;
            Ok((tex, format!("apk://assets/{direct}")))
        }
    }

    struct AndroidTrackerApp {
        inner: TrackerApp,
        last_insets_px: [i32; 4],
        last_ppp: f32,
    }

    impl AndroidTrackerApp {
        fn new(cc: &eframe::CreationContext<'_>, app: AndroidApp) -> Result<Self, StartError> {
            let map_loader: Arc<dyn MapLoader> = Arc::new(AndroidMapLoader::new(app.clone()));
            let picker_app = app;
            let open_picker: Arc<dyn Fn() + Send + Sync> =
                Arc::new(move || trigger_android_document_picker(&picker_app));
            let inner =
                TrackerApp::with_android_hooks(cc, LaunchArgs::default(), map_loader, open_picker)?;
            Ok(Self {
                inner,
                last_insets_px: [-1; 4],
                last_ppp: 0.0,
            })
        }
    }

    impl eframe::App for AndroidTrackerApp {
        fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
            let ctx = ui.ctx().clone();
            let ppp = ctx.pixels_per_point().max(1.0);
            let raw = current_insets_px();
            if raw != self.last_insets_px || (ppp - self.last_ppp).abs() > 1e-3 {
                self.inner.set_safe_insets(SafeInsets {
                    top: raw[0] as f32 / ppp,
                    right: raw[1] as f32 / ppp,
                    bottom: raw[2] as f32 / ppp,
                    left: raw[3] as f32 / ppp,
                });
                self.last_insets_px = raw;
                self.last_ppp = ppp;
            }

            if RESUME_PENDING.swap(false, Ordering::AcqRel) {
                self.inner.reload_active_textures(&ctx);
            }

            if let Ok(mut guard) = PENDING_DEMO.lock() {
                if let Some((name, bytes)) = guard.take() {
                    self.inner.load_demo_bytes(name, bytes, &ctx);
                }
            }

            self.inner.ui(ui, frame);
        }

        fn save(&mut self, storage: &mut dyn eframe::Storage) {
            self.inner.save(storage);
        }

        fn persist_egui_memory(&self) -> bool {
            self.inner.persist_egui_memory()
        }
    }

    #[unsafe(no_mangle)]
    pub fn android_main(app: AndroidApp) {
        HAS_PAUSED.store(false, Ordering::Release);
        RESUME_PENDING.store(false, Ordering::Release);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let persistence_path = app.internal_data_path().map(|p| p.join("state.ron"));
            let options = eframe::NativeOptions {
                android_app: Some(app.clone()),
                persistence_path,
                ..Default::default()
            };
            let _ = eframe::run_native(
                "realitytracker",
                options,
                Box::new(move |cc| Ok(Box::new(AndroidTrackerApp::new(cc, app)?))),
            );
        }));
        if result.is_err() {
            // Unwinding across the C NativeActivity boundary is UB under dev panic=unwind.
            std::process::abort();
        }
    }
}
