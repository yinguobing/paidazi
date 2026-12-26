//! Optional HarmonyOS Game Service Kit "game scene perception" (gamePerformance)
//! reporting, called through the stable C API.
//!
//! The library is opened with `dlopen` so that devices/flavors without the
//! GameServiceKit native library simply skip reporting instead of failing to
//! load the game. All failures are logged and otherwise ignored.

use core::ffi::{c_char, c_int, c_void, CStr};
use std::sync::OnceLock;

type CreateFn = unsafe extern "C" fn(*mut *mut c_void) -> c_int;
type DestroyFn = unsafe extern "C" fn(*mut *mut c_void) -> c_int;
type SetStrFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
type SetIntFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type SetInt64Fn = unsafe extern "C" fn(*mut c_void, i64) -> c_int;
type SetBoolFn = unsafe extern "C" fn(*mut c_void, bool) -> c_int;
type UpdateFn = unsafe extern "C" fn(*mut c_void) -> c_int;
type QueryCpuFn = unsafe extern "C" fn(*mut *mut c_void) -> c_int;
type GetCpuIntFn = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;

unsafe extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

const RTLD_NOW: c_int = 2;
const BUNDLE: &CStr = c"com.yinguobing.paidazi";
const APP_VERSION: &CStr = c"0.16.2";
/// Roughly matches the default OHOS host (display resolution; render target is
/// upscaled from 960x640 by ArkUI).
const RESOLUTION: &CStr = c"2690x1136";

const ENGINE_OTHER: c_int = 200;
const GAME_OTHER: c_int = 200;
const PQL_SMOOTH: c_int = 1;
const PQL_BALANCED: c_int = 2;
const LEVEL_HIGH: c_int = 3;
const SCENE_IMPORTANCE: c_int = 4;

struct Api {
    create_init: CreateFn,
    destroy_init: DestroyFn,
    init_set_bundle: SetStrFn,
    init_set_version: SetStrFn,
    init: UpdateFn,
    create_package: CreateFn,
    destroy_package: DestroyFn,
    package_set_bundle: SetStrFn,
    package_set_version: SetStrFn,
    package_set_engine_type: SetIntFn,
    package_set_engine_version: SetStrFn,
    package_set_game_type: SetIntFn,
    package_set_vulkan: SetBoolFn,
    update_package: UpdateFn,
    create_config: CreateFn,
    destroy_config: DestroyFn,
    config_set_max_quality: SetIntFn,
    config_set_cur_quality: SetIntFn,
    config_set_max_fps: SetInt64Fn,
    config_set_cur_fps: SetInt64Fn,
    config_set_max_res: SetStrFn,
    config_set_cur_res: SetStrFn,
    config_set_aa: SetBoolFn,
    config_set_shadow: SetBoolFn,
    config_set_multithreading: SetBoolFn,
    config_set_particle: SetBoolFn,
    config_set_hd: SetBoolFn,
    update_config: UpdateFn,
    create_scene: CreateFn,
    destroy_scene: DestroyFn,
    scene_set_id: SetInt64Fn,
    scene_set_desc: SetStrFn,
    scene_set_importance: SetIntFn,
    scene_set_cpu: SetIntFn,
    scene_set_gpu: SetIntFn,
    scene_set_ddr: SetIntFn,
    scene_set_max_fps: SetInt64Fn,
    scene_set_cur_fps: SetInt64Fn,
    scene_set_key_thread: SetStrFn,
    update_scene: UpdateFn,
    query_cpu: QueryCpuFn,
    destroy_cpu: DestroyFn,
    cpu_get_load: GetCpuIntFn,
    cpu_get_single: GetCpuIntFn,
}

static API: OnceLock<Option<Api>> = OnceLock::new();

unsafe fn load_api() -> Option<Api> {
    let handle = unsafe {
        let mut h = dlopen(c"libgame_performance.z.so".as_ptr(), RTLD_NOW);
        if h.is_null() {
            h = dlopen(c"libgame_performance.so".as_ptr(), RTLD_NOW);
        }
        h
    };
    if handle.is_null() {
        log::warn!("GamePerformance: libgame_performance not available; skipping reporting");
        return None;
    }

    macro_rules! sym {
        ($name:literal, $ty:ty) => {{
            let p = unsafe {
                dlsym(
                    handle,
                    concat!("HMS_GamePerformance_", $name, "\0").as_ptr() as *const c_char,
                )
            };
            if p.is_null() {
                log::warn!("GamePerformance: missing symbol {}", $name);
                return None;
            }
            unsafe { core::mem::transmute::<*mut c_void, $ty>(p) }
        }};
    }

    Some(Api {
        create_init: sym!("CreateInitParameters", CreateFn),
        destroy_init: sym!("DestroyInitParameters", DestroyFn),
        init_set_bundle: sym!("InitParameters_SetBundleName", SetStrFn),
        init_set_version: sym!("InitParameters_SetAppVersion", SetStrFn),
        init: sym!("Init", UpdateFn),
        create_package: sym!("CreatePackageInfo", CreateFn),
        destroy_package: sym!("DestroyPackageInfo", DestroyFn),
        package_set_bundle: sym!("PackageInfo_SetBundleName", SetStrFn),
        package_set_version: sym!("PackageInfo_SetAppVersion", SetStrFn),
        package_set_engine_type: sym!("PackageInfo_SetEngineType", SetIntFn),
        package_set_engine_version: sym!("PackageInfo_SetEngineVersion", SetStrFn),
        package_set_game_type: sym!("PackageInfo_SetGameType", SetIntFn),
        package_set_vulkan: sym!("PackageInfo_SetVulkanSupported", SetBoolFn),
        update_package: sym!("UpdatePackageInfo", UpdateFn),
        create_config: sym!("CreateConfigInfo", CreateFn),
        destroy_config: sym!("DestroyConfigInfo", DestroyFn),
        config_set_max_quality: sym!("ConfigInfo_SetMaxPictureQualityLevel", SetIntFn),
        config_set_cur_quality: sym!("ConfigInfo_SetCurrentPictureQualityLevel", SetIntFn),
        config_set_max_fps: sym!("ConfigInfo_SetMaxFrameRate", SetInt64Fn),
        config_set_cur_fps: sym!("ConfigInfo_SetCurrentFrameRate", SetInt64Fn),
        config_set_max_res: sym!("ConfigInfo_SetMaxResolution", SetStrFn),
        config_set_cur_res: sym!("ConfigInfo_SetCurrentResolution", SetStrFn),
        config_set_aa: sym!("ConfigInfo_SetAntiAliasingEnabled", SetBoolFn),
        config_set_shadow: sym!("ConfigInfo_SetShadowEnabled", SetBoolFn),
        config_set_multithreading: sym!("ConfigInfo_SetMultithreadingEnabled", SetBoolFn),
        config_set_particle: sym!("ConfigInfo_SetParticleEnabled", SetBoolFn),
        config_set_hd: sym!("ConfigInfo_SetHdModeEnabled", SetBoolFn),
        update_config: sym!("UpdateConfigInfo", UpdateFn),
        create_scene: sym!("CreateSceneInfo", CreateFn),
        destroy_scene: sym!("DestroySceneInfo", DestroyFn),
        scene_set_id: sym!("SceneInfo_SetSceneID", SetInt64Fn),
        scene_set_desc: sym!("SceneInfo_SetDescription", SetStrFn),
        scene_set_importance: sym!("SceneInfo_SetImportanceLevel", SetIntFn),
        scene_set_cpu: sym!("SceneInfo_SetRecommendedCpuLevel", SetIntFn),
        scene_set_gpu: sym!("SceneInfo_SetRecommendedGpuLevel", SetIntFn),
        scene_set_ddr: sym!("SceneInfo_SetRecommendedDdrLevel", SetIntFn),
        scene_set_max_fps: sym!("SceneInfo_SetMaxFrameRate", SetInt64Fn),
        scene_set_cur_fps: sym!("SceneInfo_SetCurrentFrameRate", SetInt64Fn),
        scene_set_key_thread: sym!("SceneInfo_SetKeyThread", SetStrFn),
        update_scene: sym!("UpdateSceneInfo", UpdateFn),
        query_cpu: sym!("QueryCpuInfo", QueryCpuFn),
        destroy_cpu: sym!("DestroyCpuInfo", DestroyFn),
        cpu_get_load: sym!("CpuInfo_GetCpuLoadLevel", GetCpuIntFn),
        cpu_get_single: sym!("CpuInfo_GetSingleThreadLoadLevel", GetCpuIntFn),
    })
}

fn check(what: &str, rc: c_int) -> bool {
    if rc == 0 {
        true
    } else {
        log::warn!("GamePerformance: {what} failed rc={rc}");
        false
    }
}

/// Initializes the game scene perception service and reports package/config/
/// scene information for the tablet/phone gameplay scene. Safe to call once at
/// startup; failures only log.
pub fn start() {
    if std::env::var("MJ3D_NO_GAMEPERF").is_ok() {
        log::info!("GamePerformance: disabled by MJ3D_NO_GAMEPERF");
        return;
    }
    let api = match API.get_or_init(|| unsafe { load_api() }).as_ref() {
        Some(api) => api,
        None => return,
    };

    unsafe {
        let mut init_ptr: *mut c_void = std::ptr::null_mut();
        if !check("CreateInitParameters", (api.create_init)(&mut init_ptr)) {
            return;
        }
        if !check("InitParameters_SetBundleName", (api.init_set_bundle)(init_ptr, BUNDLE.as_ptr())) {
            (api.destroy_init)(&mut init_ptr);
            return;
        }
        if !check("InitParameters_SetAppVersion", (api.init_set_version)(init_ptr, APP_VERSION.as_ptr())) {
            (api.destroy_init)(&mut init_ptr);
            return;
        }
        let init_rc = (api.init)(init_ptr);
        (api.destroy_init)(&mut init_ptr);
        if !check("Init", init_rc) {
            return;
        }
        log::info!("GamePerformance: init ok");

        // Package info.
        let mut pkg: *mut c_void = std::ptr::null_mut();
        if check("CreatePackageInfo", (api.create_package)(&mut pkg)) {
            (api.package_set_bundle)(pkg, BUNDLE.as_ptr());
            (api.package_set_version)(pkg, APP_VERSION.as_ptr());
            (api.package_set_engine_type)(pkg, ENGINE_OTHER);
            (api.package_set_engine_version)(pkg, c"Bevy 0.20.1".as_ptr());
            (api.package_set_game_type)(pkg, GAME_OTHER);
            (api.package_set_vulkan)(pkg, true);
            check("UpdatePackageInfo", (api.update_package)(pkg));
            (api.destroy_package)(&mut pkg);
        }

        // Config info: report what the OHOS build actually runs.
        let mut cfg: *mut c_void = std::ptr::null_mut();
        if check("CreateConfigInfo", (api.create_config)(&mut cfg)) {
            (api.config_set_max_quality)(cfg, PQL_BALANCED);
            (api.config_set_cur_quality)(cfg, PQL_SMOOTH);
            (api.config_set_max_fps)(cfg, 60);
            (api.config_set_cur_fps)(cfg, 60);
            (api.config_set_max_res)(cfg, RESOLUTION.as_ptr());
            (api.config_set_cur_res)(cfg, RESOLUTION.as_ptr());
            (api.config_set_aa)(cfg, true);
            (api.config_set_shadow)(cfg, false);
            (api.config_set_multithreading)(cfg, true);
            (api.config_set_particle)(cfg, false);
            (api.config_set_hd)(cfg, false);
            check("UpdateConfigInfo", (api.update_config)(cfg));
            (api.destroy_config)(&mut cfg);
        }

        // Scene info: one gameplay scene asks for the high resource tier.
        let mut scene: *mut c_void = std::ptr::null_mut();
        if check("CreateSceneInfo", (api.create_scene)(&mut scene)) {
            (api.scene_set_id)(scene, 1);
            (api.scene_set_desc)(scene, c"牌局".as_ptr());
            (api.scene_set_importance)(scene, SCENE_IMPORTANCE);
            (api.scene_set_cpu)(scene, LEVEL_HIGH);
            (api.scene_set_gpu)(scene, LEVEL_HIGH);
            (api.scene_set_ddr)(scene, LEVEL_HIGH);
            (api.scene_set_max_fps)(scene, 60);
            (api.scene_set_cur_fps)(scene, 60);
            (api.scene_set_key_thread)(scene, c"paidazi-loop".as_ptr());
            let scene_rc = (api.update_scene)(scene);
            (api.destroy_scene)(&mut scene);
            if check("UpdateSceneInfo", scene_rc) {
                log::info!(
                    "GamePerformance: reported bundle={} version={} 60fps scene=1 (importance={}, cpu/gpu/ddr=high)",
                    "com.yinguobing.paidazi",
                    "0.16.2",
                    SCENE_IMPORTANCE
                );
            }
        }

        // One-shot diagnostics from the system.
        let mut cpu: *mut c_void = std::ptr::null_mut();
        if check("QueryCpuInfo", (api.query_cpu)(&mut cpu)) {
            let mut load = -1i32;
            let mut single = -1i32;
            (api.cpu_get_load)(cpu, &mut load);
            (api.cpu_get_single)(cpu, &mut single);
            log::info!("GamePerformance: cpu load level={load}, single-thread level={single}");
            (api.destroy_cpu)(&mut cpu);
        }
    }
}
