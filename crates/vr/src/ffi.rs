//! The few OpenVR functions the overlays need, declared by hand.
//!
//! Everything here follows `openvr.h` and `openvr_capi.h` of OpenVR 2.15.6, the
//! release `build.rs` fetches. The interfaces are reached through their C
//! function tables (`FnTable:<version>`), whose entries are read by index. An
//! index here must match the struct order in `openvr_capi.h` of that release.

use std::ffi::{CStr, c_char, c_void};
use std::path::Path;

use libloading::Library;

/// `VRApplication_Overlay`: the app only draws overlays and never renders a scene.
pub const APPLICATION_OVERLAY: i32 = 2;

/// `VRApplication_Background`: connects only to a SteamVR that is already running,
/// and fails otherwise instead of starting it.
pub const APPLICATION_BACKGROUND: i32 = 3;

/// `VRInitError_None` and `VROverlayError_None`.
pub const NO_ERROR: i32 = 0;

/// `VREvent_Quit`: SteamVR is closing and asks every app to let go.
pub const EVENT_QUIT: u32 = 700;

/// `VREvent_IpdChanged`: the headset's eye distance was adjusted.
pub const EVENT_IPD_CHANGED: u32 = 105;

/// `k_unTrackedDeviceIndex_Hmd`.
pub const HMD: u32 = 0;

/// `k_unMaxTrackedDeviceCount`.
pub const MAX_DEVICES: u32 = 64;

/// `TrackedDeviceClass_Controller`.
pub const CLASS_CONTROLLER: i32 = 2;

/// `ButtonMaskFromId(k_EButton_SteamVR_Trigger)`.
pub const TRIGGER_MASK: u64 = 1 << 33;

/// The SDK version this code was written against, reported to the runtime the
/// way `VR_Init` in `openvr.h` does.
pub const SDK_VERSION: [u32; 3] = [2, 15, 6];

/// The function tables of the two interfaces we use.
pub const SYSTEM_TABLE: &CStr = c"FnTable:IVRSystem_026";
pub const OVERLAY_TABLE: &CStr = c"FnTable:IVROverlay_028";

/// `HmdMatrix34_t`: a 3×4 row-major transform, rotation in the first three
/// columns and translation (meters) in the last.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Matrix34 {
    pub m: [[f32; 4]; 3],
}

/// `VREvent_t` as Windows lays it out: three 32-bit fields, then the 48-byte
/// `VREvent_Data_t` union aligned to 8. Only the type is read.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Event {
    pub event_type: u32,
    pub tracked_device_index: u32,
    pub event_age_seconds: f32,
    pub data: [u64; 6],
}

// PollNextEvent takes the size and rejects the call when it is wrong.
const _: () = assert!(size_of::<Event>() == 64);

/// `VRControllerState_t` as Windows lays it out, with the default packing.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ControllerState {
    pub packet_num: u32,
    pub buttons_pressed: u64,
    pub buttons_touched: u64,
    pub axes: [[f32; 2]; 5],
}

// GetControllerState takes the size, as PollNextEvent does.
const _: () = assert!(size_of::<ControllerState>() == 64);

type InitFn = unsafe extern "C" fn(*mut i32, i32, *const c_char) -> u32;
type ShutdownFn = unsafe extern "C" fn();
type GenericInterfaceFn = unsafe extern "C" fn(*const c_char, *mut i32) -> *const c_void;
type BoolFn = unsafe extern "C" fn() -> bool;
type InitErrorTextFn = unsafe extern "C" fn(i32) -> *const c_char;

/// The DLL's exported functions.
pub struct Api {
    pub init: InitFn,
    pub shutdown: ShutdownFn,
    pub generic_interface: GenericInterfaceFn,
    pub is_runtime_installed: BoolFn,
    pub is_hmd_present: BoolFn,
    pub init_error_text: InitErrorTextFn,

    /// Kept for the process's life: the runtime starts threads of its own, and
    /// unloading the DLL under them would crash.
    _library: Library,
}

impl Api {
    /// Loads `openvr_api.dll` from `dir`.
    pub fn load(dir: &Path) -> Result<Self, String> {
        let path = dir.join("openvr_api.dll");

        // SAFETY: this is Valve's DLL of the pinned release; loading it only sets
        // up its own state. It finds the installed SteamVR when `init` is called.
        let library = unsafe { Library::new(&path) }
            .map_err(|error| format!("{}: {error}", path.display()))?;

        // SAFETY: each symbol is declared in `openvr.h` with the type given here.
        unsafe {
            Ok(Self {
                init: symbol(&library, c"VR_InitInternal2")?,
                shutdown: symbol(&library, c"VR_ShutdownInternal")?,
                generic_interface: symbol(&library, c"VR_GetGenericInterface")?,
                is_runtime_installed: symbol(&library, c"VR_IsRuntimeInstalled")?,
                is_hmd_present: symbol(&library, c"VR_IsHmdPresent")?,
                init_error_text: symbol(&library, c"VR_GetVRInitErrorAsEnglishDescription")?,
                _library: library,
            })
        }
    }

    /// The English text of an init error.
    pub fn init_error_message(&self, error: i32) -> String {
        // SAFETY: returns a static string for any value, known or not.
        unsafe { text((self.init_error_text)(error)) }.unwrap_or_else(|| format!("error {error}"))
    }

    /// The function table of `version`, or the init error that kept it away.
    pub fn table(&self, version: &CStr) -> Result<*const *const c_void, i32> {
        let mut error = NO_ERROR;

        // SAFETY: a valid C string and a place for the error.
        let table = unsafe { (self.generic_interface)(version.as_ptr(), &mut error) };

        match (error, table.is_null()) {
            (NO_ERROR, false) => Ok(table.cast()),
            (NO_ERROR, true) => Err(105), // VRInitError_Init_InterfaceNotFound
            (error, _) => Err(error),
        }
    }
}

/// Reads one exported function.
///
/// # Safety
///
/// `T` must be the symbol's real function type.
unsafe fn symbol<T: Copy>(library: &Library, name: &CStr) -> Result<T, String> {
    // SAFETY: the caller vouches for the type.
    unsafe { library.get::<T>(name) }
        .map(|symbol| *symbol)
        .map_err(|error| format!("{}: {error}", name.to_string_lossy()))
}

/// Copies a C string the runtime returned; `None` for a null pointer.
///
/// # Safety
///
/// `pointer` must be null or point to a NUL-terminated string.
pub unsafe fn text(pointer: *const c_char) -> Option<String> {
    // SAFETY: as the caller vouches.
    (!pointer.is_null()).then(|| {
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned()
    })
}

/// Reads entry `index` of a function table as `T`.
///
/// # Safety
///
/// The table must have more than `index` entries, and `T` must be that entry's
/// function pointer type.
unsafe fn entry<T: Copy>(table: *const *const c_void, index: usize) -> Result<T, String> {
    // SAFETY: as the caller vouches.
    let pointer = unsafe { *table.add(index) };

    if pointer.is_null() {
        return Err(format!("function table entry {index} is empty"));
    }

    // SAFETY: a non-null function pointer of the type the caller named.
    Ok(unsafe { std::mem::transmute_copy::<*const c_void, T>(&pointer) })
}

/// `IVRSystem_026`, the entries we call.
pub struct System {
    /// 5: `HmdMatrix34_t GetEyeToHeadTransform(EVREye)`.
    pub eye_to_head: unsafe extern "system" fn(i32) -> Matrix34,

    /// 20: `ETrackedDeviceClass GetTrackedDeviceClass(TrackedDeviceIndex_t)`.
    pub device_class: unsafe extern "system" fn(u32) -> i32,

    /// 21: `bool IsTrackedDeviceConnected(TrackedDeviceIndex_t)`.
    pub is_connected: unsafe extern "system" fn(u32) -> bool,

    /// 30: `bool PollNextEvent(VREvent_t*, uint32_t size)`.
    pub poll_next_event: unsafe extern "system" fn(*mut Event, u32) -> bool,

    /// 37: `bool GetControllerState(TrackedDeviceIndex_t, VRControllerState_t*,
    /// uint32_t size)`. Deprecated for `IVRInput`, which needs an action manifest and a
    /// binding file per kind of controller; for one button this does without them.
    pub controller_state: unsafe extern "system" fn(u32, *mut ControllerState, u32) -> bool,

    /// 47: `void AcknowledgeQuit_Exiting()`.
    pub acknowledge_quit: unsafe extern "system" fn(),

    /// 50: `EVRInitError SetSDKVersion(uint32_t, uint32_t, uint32_t)`.
    pub set_sdk_version: unsafe extern "system" fn(u32, u32, u32) -> i32,
}

impl System {
    /// Reads the entries from the `IVRSystem_026` table, which has 51.
    ///
    /// # Safety
    ///
    /// `table` must be what [`Api::table`] returned for [`SYSTEM_TABLE`].
    pub unsafe fn new(table: *const *const c_void) -> Result<Self, String> {
        // SAFETY: indices and types from `VR_IVRSystem_FnTable` of the pinned release.
        unsafe {
            Ok(Self {
                eye_to_head: entry(table, 5)?,
                device_class: entry(table, 20)?,
                is_connected: entry(table, 21)?,
                poll_next_event: entry(table, 30)?,
                controller_state: entry(table, 37)?,
                acknowledge_quit: entry(table, 47)?,
                set_sdk_version: entry(table, 50)?,
            })
        }
    }
}

/// `IVROverlay_028`, the entries we call. Every one returns an `EVROverlayError`.
pub struct Overlay {
    /// 1: `CreateOverlay(char* key, char* name, VROverlayHandle_t*)`.
    pub create: unsafe extern "system" fn(*const c_char, *const c_char, *mut u64) -> i32,

    /// 3: `DestroyOverlay(VROverlayHandle_t)`.
    pub destroy: unsafe extern "system" fn(u64) -> i32,

    /// 8: `char* GetOverlayErrorNameFromEnum(EVROverlayError)`.
    pub error_name: unsafe extern "system" fn(i32) -> *const c_char,

    /// 16: `SetOverlayAlpha(VROverlayHandle_t, float)`.
    pub set_alpha: unsafe extern "system" fn(u64, f32) -> i32,

    /// 18: `SetOverlayTexelAspect(VROverlayHandle_t, float)`: texel width over height.
    pub set_texel_aspect: unsafe extern "system" fn(u64, f32) -> i32,

    /// 20: `SetOverlaySortOrder(VROverlayHandle_t, uint32_t)`.
    pub set_sort_order: unsafe extern "system" fn(u64, u32) -> i32,

    /// 22: `SetOverlayWidthInMeters(VROverlayHandle_t, float)`.
    pub set_width: unsafe extern "system" fn(u64, f32) -> i32,

    /// 35: `SetOverlayTransformTrackedDeviceRelative(VROverlayHandle_t,
    /// TrackedDeviceIndex_t, HmdMatrix34_t*)`.
    pub set_device_transform: unsafe extern "system" fn(u64, u32, *const Matrix34) -> i32,

    /// 43: `ShowOverlay(VROverlayHandle_t)`.
    pub show: unsafe extern "system" fn(u64) -> i32,

    /// 44: `HideOverlay(VROverlayHandle_t)`.
    pub hide: unsafe extern "system" fn(u64) -> i32,

    /// 62: `SetOverlayRaw(VROverlayHandle_t, void* rgba, uint32_t width,
    /// uint32_t height, uint32_t bytesPerPixel)`. A connection gets a fixed number
    /// of these ([`crate::UPLOADS_PER_CONNECTION`]), after which every one fails with
    /// `VROverlayError_RequestFailed`, so it is never for every frame.
    pub set_raw: unsafe extern "system" fn(u64, *const c_void, u32, u32, u32) -> i32,
}

impl Overlay {
    /// Reads the entries from the `IVROverlay_028` table, which has 82.
    ///
    /// # Safety
    ///
    /// `table` must be what [`Api::table`] returned for [`OVERLAY_TABLE`].
    pub unsafe fn new(table: *const *const c_void) -> Result<Self, String> {
        // SAFETY: indices and types from `VR_IVROverlay_FnTable` of the pinned release.
        unsafe {
            Ok(Self {
                create: entry(table, 1)?,
                destroy: entry(table, 3)?,
                error_name: entry(table, 8)?,
                set_alpha: entry(table, 16)?,
                set_texel_aspect: entry(table, 18)?,
                set_sort_order: entry(table, 20)?,
                set_width: entry(table, 22)?,
                set_device_transform: entry(table, 35)?,
                show: entry(table, 43)?,
                hide: entry(table, 44)?,
                set_raw: entry(table, 62)?,
            })
        }
    }
}
